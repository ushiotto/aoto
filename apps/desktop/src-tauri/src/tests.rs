//! 依頼 (`Request`) の処理が、ドキュメントと音声スレッドの両方に正しく届くこと。
//! ウィンドウも音声デバイスも使わない。
//!
//! 音声デバイスのスレッドで動くもの (`audio::Renderer::fill`、`audio::Faults::record`) は、アプリが実際に
//! コールバックに渡すものを `assert_no_alloc` の中で呼ぶ: 確保か解放が起きると、その場でプロセスが止まる
//! (解放でも止まることは `aoto-harness/tests/realtime_guard.rs`)。落ちたら、確保を `audio::Renderer::new` か
//! 制御側 (`audio_control::Controller`) へ移す。テスト用のデバイスの層 (`audio_devices::mock`) の `pump` も、
//! コールバックの中身を `assert_no_alloc` の中で呼ぶ。
//!
//! 音声の設定と立て直しの検査は `audio_tests.rs`。

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use aoto_core::{
    Bpm, Command, DeviceKind, Generation, Instrument, ParamId, Project, Runtime, Session,
};
use aoto_engine::plan::RenderPlan;
use aoto_engine::Engine;
use aoto_ipc::{Expected, FailureKind, Meter, Meters, Numbered, Protection, Request, View};
use assert_no_alloc::{assert_no_alloc, AllocDisabler};

use super::answers::{answer, give};
use super::audio_control::Controller;
use super::audio_devices::mock::{device, Mock};
use super::feeds::MeterFeed;
use super::preferences::Preferences;
use super::{audio, AppState};

/// CLI からの依頼。
pub(super) fn handle(state: &AppState, request: &Request) -> Result<View, aoto_app::Error> {
    numbered(state, request).map(Numbered::into_view)
}

/// [`handle`] の、画面に渡せる答え。
fn numbered(state: &AppState, request: &Request) -> Result<Numbered, aoto_app::Error> {
    super::answers::handle(state, request, super::jobs::From::Cli)
}

#[global_allocator]
static ALLOCATOR: AllocDisabler = AllocDisabler;

/// 起動直後と同じ状態 (`main` が作るもの) と、テスト用のデバイスの層。本物のデバイスは開かない。
/// 流れは、`devices` の先頭 (システムの既定の出力) で動いている。
pub(super) fn state_with(devices: Vec<aoto_ipc::AudioDevice>) -> (AppState, Mock) {
    let mock = Mock::with(devices);
    let audio = Controller::new(mock.clone(), Preferences::nowhere(), || 0);
    let state = AppState::starting_from(Session::demo(), audio, Err(NO_RECOVERY));
    state.launch_audio();
    (state, mock)
}

/// 48 kHz・2 チャンネルのデバイスで動いている状態。
pub(super) fn state() -> (AppState, Mock) {
    state_with(vec![device("mock:a")])
}

/// テストのアプリが、保存していない編集を書き留めない理由。
const NO_RECOVERY: &str = "this is a test";

// 記録のフォルダを決められなかった (`HOME` がない、など) アプリは、書き留めずに動く。そのことは、起動したときから、
// どの答えにも理由つきで出る (黙って、記録なしで動かない)。
#[test]
fn an_app_that_has_no_place_for_the_recovery_folder_says_so_in_every_answer() {
    use super::places::recovery_dir_from;
    let home = recovery_dir_from(None, Some("/Users/me".into())).expect("a folder");
    assert_eq!(
        home,
        PathBuf::from("/Users/me/Library/Application Support/dev.aoto.app/recovery")
    );
    let chosen = recovery_dir_from(Some("/tmp/r".into()), None).expect("a folder");
    assert_eq!(chosen, PathBuf::from("/tmp/r"));
    // 相対の場所は、起動した場所しだいで別のフォルダになるので、使わない。
    for (chosen, home) in [(Some("recovery"), Some("/Users/me")), (None, Some("me"))] {
        let reason = recovery_dir_from(chosen.map(Into::into), home.map(Into::into))
            .expect_err("not absolute");
        assert!(reason.contains("not an absolute path"), "{reason}");
    }

    let reason = recovery_dir_from(None, None).expect_err("no HOME");
    assert!(reason.contains("HOME is not set"), "{reason}");
    let audio = Controller::new(
        Mock::with(vec![device("mock:a")]),
        Preferences::nowhere(),
        || 0,
    );
    let state = AppState::starting_from(Session::demo(), audio, Err(&reason));
    let off = Protection::Off { reason };
    assert_eq!(
        handle(&state, &Request::Show).expect("show").protection,
        off
    );
    let edited = handle(&state, &dispatch(Command::TempoSet { bpm: 99.0 })).expect("edit");
    assert_eq!(edited.protection, off);
}

pub(super) fn dispatch(command: Command) -> Request {
    Request::Dispatch {
        command,
        expected: Expected::NOTHING,
        gesture: None,
    }
}

fn temp(name: &str) -> aoto_cases::Held {
    aoto_cases::Folder::new(&format!("desktop-{name}")).holding("song.aoto")
}

/// 音声スレッドが次のコールバックで鳴らす計画。
fn live(output: &mut Mock) -> RenderPlan {
    output.latest().expect("a plan")
}

/// `project` を `runtime` が鳴らしているもので鳴らす計画 (世代は `generation`)。
/// レートは、テスト用のデバイスの 48 kHz。
fn plan_of(generation: Generation, project: &Project, runtime: &Runtime) -> RenderPlan {
    RenderPlan::new(generation, project, runtime, 48_000)
}

/// 音声スレッドが鳴らす計画が、画面に返した `view` のものであること。返すのは、その計画の世代。
fn assert_sounds_like(output: &mut Mock, view: &View) -> Generation {
    let live = live(output);
    assert_eq!(
        live,
        plan_of(live.generation(), &view.project, &view.runtime)
    );
    live.generation()
}

#[test]
fn a_dispatched_command_reaches_the_view_and_the_audio_thread() {
    let (state, mut output) = state();
    let view = handle(&state, &dispatch(Command::SceneLaunch { scene: 3.into() })).expect("launch");
    assert_ne!(view.runtime.playing(), []);
    // 起動は文書を変えない。
    assert!(!view.dirty);
    assert_eq!(view.path, None);
    // 音声スレッドが鳴らす計画は、画面に返したプロジェクトと再生の状態のもの。
    assert_sounds_like(&mut output, &view);
    assert_ne!(live(&mut output).clips().count(), 0);
    assert_eq!(handle(&state, &Request::Show).expect("show"), view);
}

/// 画面が読んだクリップの中身は、変わったときだけ、変わった番号と一緒に、答えにも知らせにも付く。
#[test]
fn the_window_is_given_the_content_of_the_clip_it_has_open_when_it_changed() {
    let (state, _output) = state();
    let told = |request: &Request| {
        serde_json::to_value(give(&state, request, None).expect("told")).expect("json")
    };
    let detail = Request::ClipDetail {
        track: 1.into(),
        scene: 1.into(),
    };
    let number =
        |view: &serde_json::Value| view["project"]["tracks"][0]["clips"][0]["changed_at"].clone();
    // CLI が読んでも、画面が開いたことにはならない。
    let clip = handle(&state, &detail).expect("read").clip_detail;
    let clip = serde_json::to_value(clip).expect("json");
    let before = told(&Request::Show);
    assert!(before["project"].get("open").is_none());
    // 読んだ答えは、読んだのと同じ状態の表示。
    let mut reading = told(&detail);
    assert_eq!(reading["project"]["open"], clip);
    reading["project"]
        .as_object_mut()
        .expect("project")
        .remove("open");
    assert_eq!(reading, before);
    // 関係のない編集では、番号も変わらず、中身も付かない。
    let tempo = told(&dispatch(Command::TempoSet { bpm: 99.0 }));
    assert_eq!(number(&tempo), number(&before));
    assert!(tempo["project"].get("open").is_none());
    let edited = told(&dispatch(Command::NotesClear {
        track: 1.into(),
        scene: 1.into(),
    }));
    assert_eq!(number(&edited), edited["revision"]);
    assert_eq!(edited["project"]["open"]["notes"], serde_json::json!([]));
    // CLI の編集の知らせにも付く。
    let undone = numbered(&state, &dispatch(Command::Undo)).expect("undo");
    let undone = serde_json::to_value(state.for_window(undone)).expect("json");
    assert_eq!(undone["project"]["open"], clip);
    // 別の文書では、同じ ID のクリップを開いていたことにしない。
    let expected = aoto_ipc::Expected {
        document: Some(state.app().view().document),
        ..aoto_ipc::Expected::NOTHING
    };
    let new = told(&Request::New { expected });
    assert!(new["project"].get("open").is_none());
}

/// CLI の答えに曲が入っていても、画面に渡したことにはならない。画面が読み直せば、いつもすべてが付く。
#[test]
fn the_window_is_given_a_song_once_and_the_command_line_does_not_count() {
    let (state, _output) = state();
    let sent = |view: serde_json::Value| view["project"]["tracks"][0]["song"].clone();
    let told = |request: &Request| {
        sent(serde_json::to_value(give(&state, request, None).expect("told")).expect("json"))
    };
    let tempo = dispatch(Command::TempoSet { bpm: 99.0 });
    let add = dispatch(Command::ArrangeAdd {
        track: 1.into(),
        scene: 1.into(),
        start: aoto_core::SongPosition::Beats(0.0),
        length: None,
    });
    let (_reply, view) = super::answers::reply_to_cli(&state, &add, |_| {});
    assert!(view.is_some());
    let (_reply, _view) = super::answers::reply_to_cli(&state, &Request::Show, |_| {});
    let first = told(&tempo);
    assert_eq!(first["placements"].as_array().map(Vec::len), Some(1));
    let next = told(&tempo);
    assert_eq!(next, serde_json::json!({ "at": first["at"] }));
    assert_eq!(told(&Request::Show), first);
}

/// 遅れて画面へ向かう知らせがあっても、同じ状態から作ったものは、どれも同じ番号を付ける。
#[test]
fn a_notice_that_is_late_does_not_turn_the_numbers_back() {
    let (state, _output) = state();
    let late =
        numbered(&state, &dispatch(Command::SceneLaunch { scene: 1.into() })).expect("launch");
    let clear = dispatch(Command::NotesClear {
        track: 1.into(),
        scene: 1.into(),
    });
    for request in [clear, dispatch(Command::TempoSet { bpm: 99.0 })] {
        let view = numbered(&state, &request).expect("edit");
        drop(state.for_window(view));
    }
    let number =
        |view: &serde_json::Value| view["project"]["tracks"][0]["clips"][0]["changed_at"].clone();
    let told = |request: &Request| {
        serde_json::to_value(give(&state, request, None).expect("told")).expect("json")
    };
    let before = number(&told(&Request::Show));
    drop(state.for_window(late));
    assert_eq!(number(&told(&Request::Show)), before);
}

/// いくつものところから同時に変え、読み、画面へ渡しても、同じ状態のものには同じ番号が付き、番号が同じなら中身も同じ。
#[test]
fn whatever_runs_at_once_a_number_means_one_content() {
    let (state, _output) = state();
    let clear = |row: usize| {
        dispatch(Command::NotesClear {
            track: 1.into(),
            scene: row.into(),
        })
    };
    let requests = |worker: usize| {
        (0..40_usize).map(move |step| match (step + worker) % 5 {
            0 => dispatch(Command::ClipSetLength {
                track: 1.into(),
                scene: (worker % 2 + 1).into(),
                beats: f64::from(u32::try_from(step % 7 + 1).expect("small")),
            }),
            1 => clear(worker % 2 + 1),
            2 => dispatch(Command::Undo),
            3 => dispatch(Command::TempoSet { bpm: 100.0 }),
            _ => Request::ClipDetail {
                track: 1.into(),
                scene: 2.into(),
            },
        })
    };
    let views: Vec<Numbered> = std::thread::scope(|scope| {
        let workers: Vec<_> = (0..4)
            .map(|worker| {
                let state = &state;
                scope.spawn(move || {
                    // 答えをいくつかためて、逆の順に渡す: 画面へ向かう順は、実行した順とは限らない。
                    let requests: Vec<_> = requests(worker).collect();
                    let answers = requests.chunks(4).flat_map(|some| {
                        let answered = some
                            .iter()
                            .filter_map(|request| numbered(state, request).ok());
                        let late: Vec<Numbered> = answered.collect();
                        late.into_iter().rev().inspect(|view| {
                            drop(state.for_window(view.clone()));
                        })
                    });
                    answers.collect::<Vec<_>>()
                })
            })
            .collect();
        workers
            .into_iter()
            .flat_map(|worker| worker.join().expect("worker"))
            .collect()
    });
    let (mut contents, mut numbers) = (
        std::collections::HashMap::new(),
        std::collections::HashMap::new(),
    );
    let mut again = 0;
    for view in &views {
        for clip in view
            .project
            .tracks
            .iter()
            .flat_map(|track| track.clips.iter().flatten())
        {
            let number = view.changed_at(clip.id);
            assert_eq!(*contents.entry((clip.id, number)).or_insert(clip), clip);
            let known = numbers.insert((clip.id, view.revision), number);
            assert!(
                known.is_none_or(|known| known == number),
                "{:?}",
                view.revision
            );
            again += usize::from(number != view.revision);
        }
    }
    assert!(views.len() > 100 && again > 100);
}

#[test]
fn a_refused_command_changes_neither_the_document_nor_the_sound() {
    let (state, mut output) = state();
    let before = handle(&state, &Request::Show).expect("show");
    let error =
        handle(&state, &dispatch(Command::TrackRemove { track: 99.into() })).expect_err("refused");
    assert_eq!(error.to_string(), "track 99 does not exist");
    assert_eq!(handle(&state, &Request::Show).expect("show"), before);
    assert_sounds_like(&mut output, &before);
}

#[test]
fn undo_goes_through_the_same_door_and_restores_the_sound() {
    let (state, mut output) = state();
    handle(&state, &dispatch(Command::TempoSet { bpm: 99.0 })).expect("tempo");
    assert_eq!(
        live(&mut output).time().tempo().at(aoto_core::Beats::ZERO),
        Bpm::clamped(99.0)
    );
    let view = handle(&state, &dispatch(Command::Undo)).expect("undo");
    assert_eq!(*view.project, Project::demo());
    assert_sounds_like(&mut output, &view);
}

#[test]
fn saving_keeps_playing_and_opening_starts_silent() {
    let path = temp("save-open");
    let (state, mut output) = state();
    let launched =
        handle(&state, &dispatch(Command::SceneLaunch { scene: 3.into() })).expect("launch");

    let saved = handle(
        &state,
        &Request::Save {
            path: Some(path.to_path_buf()),
            overwrite: None,
            expected: Expected::NOTHING,
        },
    )
    .expect("save");
    assert_eq!((saved.path.as_deref(), saved.dirty), (path.to_str(), false));
    // 保存しても、鳴っている音は止まらない (同じ文書のまま)。
    assert_ne!(launched.runtime.playing(), []);
    let first = assert_sounds_like(&mut output, &launched);
    assert_eq!(first, state.app().document().generation());

    let empty = handle(
        &state,
        &Request::New {
            expected: Expected::NOTHING,
        },
    )
    .expect("new");
    assert_eq!((&*empty.project, &empty.path), (&Project::default(), &None));
    // 別のプロジェクトに替わったことが、音声スレッドにも届く (エンジンがトラックごとの状態を捨てる)。
    let emptied = assert_sounds_like(&mut output, &empty);
    assert_ne!(emptied, first);

    let opened = handle(
        &state,
        &Request::Open {
            path: path.to_path_buf(),
            expected: Expected::NOTHING,
        },
    )
    .expect("open");
    assert_eq!(opened.path.as_deref(), path.to_str());
    assert!(!opened.dirty);
    // 開いた直後は鳴り出さない。音声スレッドにも止まった状態が届く。
    assert_eq!(opened.project, launched.project);
    assert_eq!(opened.runtime, Runtime::default());
    let reopened = assert_sounds_like(&mut output, &opened);
    assert_eq!(live(&mut output).clips().count(), 0);
    assert!(reopened != emptied && reopened != first);
}

#[test]
fn a_failed_open_or_save_reports_the_file_and_changes_nothing() {
    let (state, mut output) = state();
    let before =
        handle(&state, &dispatch(Command::SceneLaunch { scene: 3.into() })).expect("launch");

    let missing = temp("missing");
    let error = handle(
        &state,
        &Request::Open {
            path: missing.to_path_buf(),
            expected: Expected::NOTHING,
        },
    )
    .expect_err("no such file")
    .to_string();
    assert!(error.contains("aoto-desktop-missing"), "{error}");
    let error = handle(
        &state,
        &Request::Save {
            path: None,
            overwrite: None,
            expected: Expected::NOTHING,
        },
    )
    .expect_err("no file yet")
    .to_string();
    assert!(error.contains("give a path"), "{error}");

    assert_eq!(handle(&state, &Request::Show).expect("show"), before);
    assert_sounds_like(&mut output, &before);
}

/// 依頼を速く続けても、音声スレッドが次に鳴らすのは最後の状態で、古い計画は制御側に戻って片づく。
#[test]
fn a_burst_of_requests_leaves_the_audio_thread_on_the_last_state() {
    let (state, mut output) = state();
    let mut last =
        handle(&state, &dispatch(Command::SceneLaunch { scene: 3.into() })).expect("launch");
    for step in 0..200u32 {
        let command = Command::TempoSet {
            bpm: 100.0 + f64::from(step),
        };
        last = handle(&state, &dispatch(command)).expect("tempo");
        if step % 7 == 0 {
            // ときどき、コールバックが来る。
            output.latest();
        }
    }
    // コールバックと、片づけの刻み (アプリでは 50 ms ごとに呼ぶ) がもう 1 度ずつ来れば、最後の状態になる。
    output.latest();
    state.tick_audio();
    assert_sounds_like(&mut output, &last);
}

/// `frames` フレームを、同じ計画で、エンジンに 1 度に書かせたもの (ステレオ)。`from` フレームめから。
fn stereo_of(plan: &RenderPlan, from: usize, frames: usize) -> Vec<f32> {
    let mut engine = Engine::new(plan.sample_rate().hz());
    let mut out = vec![0.0f32; (from + frames) * 2];
    // 1 つの計画を、いくつものエンジンで鳴らす: 写しを渡す (エフェクトの置き場は、1 つのエンジンしか受け取れない)。
    engine.render(&plan.clone(), &mut out);
    out.split_off(from * 2)
}

/// ステレオを、デバイスの `channels` チャンネルに割り当てたもの (`audio::Renderer::fill` の決まり)。
fn laid_out(stereo: &[f32], channels: usize) -> Vec<u32> {
    stereo
        .as_chunks::<2>()
        .0
        .iter()
        .flat_map(|frame| {
            (0..channels).map(move |channel| match (channels, channel) {
                (1, _) => f32::midpoint(frame[0], frame[1]),
                (_, 0 | 1) => frame[channel],
                _ => 0.0,
            })
        })
        .map(f32::to_bits)
        .collect()
}

/// 同時に鳴らせる数を超えるノートが来て横取りが続くときも、コールバックの中身は確保も解放もしない
/// (`Mock::pump` が確かめる)。鳴らせなかったノートは、コールバックでは数えるだけで、制御側の刻みが 1 度だけ読んで、
/// 標準エラーに 1 行書く。
#[test]
fn the_device_callback_body_steals_voices_without_allocating_and_reports_refused_notes() {
    let (state, mock) = state();
    let send = |command: Command| handle(&state, &dispatch(command)).expect("edit");
    let track = send(Command::TrackAdd {
        name: "Crowd".to_owned(),
    })
    .project
    .tracks
    .len();
    send(Command::ClipSet {
        track: track.into(),
        scene: 3.into(),
        name: "Crowd".to_owned(),
    });
    send(Command::tune(track, ParamId::Instrument, Instrument::Kick));
    // 32 個が鳴っているところへ、2 フレームあとから 1 フレームに 1 つずつ、40 個が発音する (120 BPM、48 kHz)。
    // 1 ms (48 フレーム) のうちに横取りが 32 回を超えるので、33 個めからは鳴らせない。
    let starts =
        std::iter::repeat_n(0.0, 32).chain((0..40).map(|late| f64::from(late + 2) / 24_000.0));
    for start in starts {
        send(Command::NoteAdd {
            track: track.into(),
            scene: 3.into(),
            pitch: 36,
            start,
            length: 1.0,
            velocity: 100,
        });
    }
    send(Command::SceneLaunch { scene: 3.into() });
    // 依頼が、手もとに置ける計画の数より多かった。コールバックが届いているものを受け取ったあと (0 フレーム: 位置は
    // 進まない)、制御側の刻みが、待っていた最後の計画を送る。
    mock.pump(0).expect("a running stream");
    state.tick_audio();

    let link = mock.link().expect("a running stream");
    let buffer = mock.pump(480).expect("a running stream");
    assert!(buffer.iter().any(|sample| *sample != 0.0));
    let refused = link.faults.take().refused;
    assert_eq!(refused, 8);
    assert_eq!(
        crate::audio_control::refused_notes(refused).as_deref(),
        Some("audio: 8 notes were not played (more than 32 sounding voices of one track were replaced within 1 ms)")
    );
    // 読んだものは、2 度読まない。そのあと鳴らせなかったノートがなければ、何も知らせない。
    mock.pump(480).expect("a running stream");
    assert_eq!(link.faults.take().refused, 0);
    assert_eq!(crate::audio_control::refused_notes(0), None);
}

/// エンジンが消した、有限でない値は、1 度だけ知らせる。なければ、何も知らせない。
#[test]
fn broken_frames_are_reported_once() {
    let faults = audio::Faults::default();
    faults.mend(3);
    faults.mend(4);
    let line = crate::audio_control::broken_frames(faults.take().broken);
    assert!(line.is_some_and(|line| line.contains("in 7 frames")));
    assert_eq!(
        crate::audio_control::broken_frames(faults.take().broken),
        None
    );
}

/// アプリがデバイスのコールバックに渡す中身そのもの (`Renderer::fill`) は、確保も解放もしない:
/// 最初の呼び出し (計画を受け取る)、4096 フレームを超えるバッファ (分けて書く)、計画が替わった直後の呼び出しでも、
/// 1・2・6 チャンネルのどれでも。書かれる音は、エンジンに 1 度に書かせたものを、チャンネルに割り当てたもの。
/// (`Mock::pump` が、コールバックの中身を `assert_no_alloc` の中で呼ぶ。)
#[test]
fn the_device_callback_body_never_allocates_or_frees_for_any_channel_layout() {
    for channels in [1u16, 2, 6] {
        let (state, mock) = state_with(vec![aoto_ipc::AudioDevice {
            channels,
            ..device("mock:a")
        }]);
        handle(&state, &dispatch(Command::SceneLaunch { scene: 3.into() })).expect("launch");
        let channels = usize::from(channels);
        let first_plan = {
            // App の Mutex は 1 度だけ取る (同じ文で 2 度取ると、自分を待って止まる)。
            let app = state.app();
            let document = app.document();
            plan_of(
                document.generation(),
                document.session().project(),
                document.session().runtime(),
            )
        };

        // 最初の呼び出し (届いている計画を受け取る)。小さいバッファ、ちょうど 4096、4096 を超えるもの。
        let sizes = [
            480,
            audio::MAX_BLOCK_FRAMES,
            audio::MAX_BLOCK_FRAMES + 1,
            10_000,
        ];
        let mut from = 0;
        for frames in sizes {
            let buffer = mock.pump(frames).expect("a running stream");
            let heard: Vec<u32> = buffer.iter().map(|sample| sample.to_bits()).collect();
            assert_eq!(
                heard,
                laid_out(&stereo_of(&first_plan, from, frames), channels),
                "{channels} チャンネル、{from} フレームめから {frames} フレーム"
            );
            assert!(buffer.iter().any(|sample| *sample != 0.0));
            from += frames;
        }

        // 計画が替わる (制御側: 確保してよい) → 次の呼び出しが切り替える (音声スレッド: 確保も解放もしない)。
        for round in 0..20u8 {
            let command = if round % 2 == 0 {
                Command::tune(1, ParamId::GainDb, -f32::from(round))
            } else {
                Command::TempoSet {
                    bpm: 100.0 + f64::from(round),
                }
            };
            let view = handle(&state, &dispatch(command)).expect("edit");
            let buffer = mock.pump(5_000).expect("a running stream");
            // 古い計画を片づけるのは、制御側。
            state.tick_audio();
            assert!(buffer.iter().any(|sample| *sample != 0.0));
            if round == 19 {
                // 最後の計画 (テンポ 119) で鳴っている。
                assert_eq!(view.project.tempo_at_start(), 119.0);
            }
        }
    }
}

/// EQ とサチュレーターを挿す・値を動かす・バイパスする・抜くあいだも、アプリがデバイスのコールバックに渡す中身そのものは、
/// 確保も解放もしない (`Mock::pump` が `assert_no_alloc` の中で呼ぶ)。置き場を解放するのは、制御側の刻み。
#[test]
fn the_device_callback_body_never_allocates_while_equalizers_and_saturators_come_and_go() {
    let (state, mock) = state();
    let send = |command: Command| handle(&state, &dispatch(command)).expect("edit");
    send(Command::SceneLaunch { scene: 3.into() });
    let (track, device) = (1.into(), aoto_core::DeviceRef::from(2));
    for (kind, param) in [
        (DeviceKind::Eq, ParamId::EqBell1Db),
        (DeviceKind::Saturator, ParamId::SatDriveDb),
    ] {
        for round in 0..4u8 {
            for command in [
                Command::DeviceInsert {
                    track,
                    position: 2,
                    kind,
                    chain: None,
                },
                Command::DeviceSetParam {
                    track,
                    device: device.into(),
                    param,
                    value: (6.0 + f32::from(round)).into(),
                },
                Command::DeviceSetBypass {
                    track,
                    device,
                    bypassed: true,
                },
                Command::DeviceRemove { track, device },
            ] {
                send(command);
                // 値が着く (480 フレーム) 前に、次の編集が来る。
                let buffer = mock.pump(100).expect("a running stream");
                assert!(buffer.iter().any(|sample| *sample != 0.0));
                state.tick_audio();
            }
        }
    }
}

/// 計画がまだ 1 つも届いていない (か、レートが合わない) あいだ、コールバックは無音を書く。確保も解放もしない。
#[test]
fn the_device_callback_body_writes_silence_without_a_plan() {
    use aoto_engine::exchange::{exchange, Capacity};

    let silence = |renderer: &mut audio::Renderer| {
        let mut buffer = vec![1.0f32; 9_000 * 2];
        assert_no_alloc(|| renderer.fill(&mut buffer, None, None));
        assert!(buffer.iter().all(|sample| sample.to_bits() == 0));
    };
    // まだ 1 つも届いていない。
    let (_sender, receiver) = exchange::<RenderPlan>(Capacity::MIN);
    let link = std::sync::Arc::new(audio::Link::from(None, aoto_ipc::ChannelPair::FIRST));
    let (mut renderer, _returned) = audio::Renderer::new(
        receiver,
        super::live::Hub::default().attach(),
        44_100,
        2,
        std::sync::Arc::clone(&link),
        crate::consent::Watch::default(),
    );
    silence(&mut renderer);
    assert_eq!(
        link.progress(),
        None,
        "計画を当てていなければ、進み具合もない"
    );

    // 48 kHz のための計画は、44.1 kHz のエンジンでは鳴らさない。
    let (mut sender, receiver) = exchange(Capacity::MIN);
    let session = Session::demo();
    let playing = Runtime::launching(session.project(), &[aoto_core::Launch::Scene(3.into())])
        .expect("launch");
    sender.send(plan_of(Generation::FIRST, session.project(), &playing));
    let (mut renderer, _returned) = audio::Renderer::new(
        receiver,
        super::live::Hub::default().attach(),
        44_100,
        2,
        link,
        crate::consent::Watch::default(),
    );
    silence(&mut renderer);
}

/// エラーのコールバックの中身 (cpal のエラーの種類を取り出して `Faults::record`) は、数えるだけ: 確保も解放も、
/// 書式化も I/O もしない。読むのは制御側の刻みで、読んだものは、2 度読まない。
#[test]
fn stream_errors_are_counted_on_the_audio_thread_and_read_once_by_the_control_side() {
    use super::audio_devices::fault_of;
    use cpal::ErrorKind;

    let faults = audio::Faults::default();
    assert_eq!(faults.take(), audio::Signals::default());

    // 音声デバイスのスレッドから来るエラー (処理が間に合わなかった) は、文を持たない。アプリがコールバックに渡す
    // 閉包と同じこと (種類を取り出して数え、エラーを捨てる) を、確保も解放もせずにできる。
    assert_no_alloc(|| {
        for _ in 0..3 {
            let error = cpal::Error::new(ErrorKind::Xrun);
            faults.record(fault_of(error.kind()));
            drop(error);
        }
        faults.record(fault_of(ErrorKind::DeviceNotAvailable));
    });
    assert_eq!(
        faults.take(),
        audio::Signals {
            xruns: 3,
            lost: 1,
            ..audio::Signals::default()
        }
    );
    assert_eq!(
        faults.take(),
        audio::Signals::default(),
        "同じ知らせを 2 度読まない"
    );

    // cpal の種類と、知らせの種類の対応。
    assert_no_alloc(|| {
        faults.record(fault_of(ErrorKind::StreamInvalidated));
        faults.record(fault_of(ErrorKind::DeviceChanged));
        faults.record(fault_of(ErrorKind::DeviceBusy));
        faults.record(fault_of(ErrorKind::BackendError));
    });
    assert_eq!(
        faults.take(),
        audio::Signals {
            xruns: 0,
            lost: 0,
            config_changed: 1,
            default_changed: 1,
            permission_denied: 0,
            other: 2,
            refused: 0,
            broken: 0,
        }
    );
}

/// 計画は、開いたデバイスのレートで作られる: 44.1 kHz のデバイスでも、最初のコールバックから鳴る
/// (前は、仮の 48 kHz で作った計画を、レートが分かってから送り直していた)。
#[test]
fn the_plan_is_made_at_the_rate_of_the_device_that_was_opened() {
    let (state, mut mock) = state_with(vec![aoto_ipc::AudioDevice {
        sample_rate: 44_100,
        ..device("mock:a")
    }]);
    assert_eq!(live(&mut mock).sample_rate().hz(), 44_100);
    let view = handle(&state, &dispatch(Command::SceneLaunch { scene: 3.into() })).expect("launch");
    let plan = live(&mut mock);
    assert_eq!(
        plan,
        RenderPlan::new(plan.generation(), &view.project, &view.runtime, 44_100)
    );
    let buffer = mock.pump(2_048).expect("a running stream");
    assert!(buffer.iter().any(|sample| *sample != 0.0));
}

/// 画面に返す断りは、種類つき。前提 (見ていた文書と revision) が違った依頼は `stale` で、何も変えない。
/// 画面は文面を読まずに、この種類で読み直すかどうかを決める (`apps/desktop/src/logic/refusal.ts`)。
#[test]
fn the_window_is_told_the_kind_of_a_refusal_and_a_stale_request_changes_nothing() {
    let (state, mut output) = self::state();
    let seen = answer(&state, &Request::Show, None).expect("show");
    let edit = |expected: Expected| Request::Dispatch {
        command: Command::TempoSet { bpm: 99.0 },
        expected,
        gesture: None,
    };
    // CLI が先に編集した (revision が進んだ)。画面は、まだ前の revision を見ている。
    let after = handle(&state, &dispatch(Command::TempoSet { bpm: 140.0 })).expect("edit");
    let plan = live(&mut output);

    let stale_revision = Expected::seen(seen.document, seen.revision);
    let stale_document = Expected::seen(seen.document.next(), after.revision);
    for expected in [stale_revision, stale_document] {
        let refusal = answer(&state, &edit(expected), None).expect_err("stale");
        assert_eq!(refusal.kind, FailureKind::Stale, "{refusal:?}");
        let json = serde_json::to_value(&refusal).expect("json");
        assert_eq!(json["kind"], "stale");
        assert_eq!(json["message"], refusal.message);
        // 何も変わっていない: 表示は通し番号まで同じで、鳴らすものも同じ。
        assert_eq!(
            answer(&state, &Request::Show, None)
                .expect("show")
                .into_view(),
            after
        );
        assert_eq!(live(&mut output), plan);
    }

    // 前提は合っているが通らない依頼は `rejected`。
    let current = Expected::seen(after.document, after.revision);
    let refusal = answer(
        &state,
        &Request::Dispatch {
            command: Command::TempoSet { bpm: 1.0 },
            expected: current,
            gesture: None,
        },
        None,
    )
    .expect_err("rejected");
    assert_eq!(refusal.kind, FailureKind::Rejected, "{refusal:?}");

    // 見ていたとおりの文書と revision を添えた依頼は通り、通し番号が 1 進む。画面に渡す通し番号は 10 進の文字列。
    let view = answer(&state, &edit(current), None).expect("edit");
    assert_eq!(view.sequence, after.sequence + 1);
    let json = serde_json::to_value(state.for_window(view.clone())).expect("json");
    assert_eq!(json["sequence"], view.sequence.to_string());
}

/// 画面からアプリへの入口は 1 つ。`src/api.ts` が呼ぶ名前と引数は、`main` が登録した `execute` と同じ。
#[test]
fn the_frontend_has_one_door_and_it_is_the_registered_command() {
    const FIX: &str = "画面からの依頼は、apps/desktop/src/api.ts の execute と read (どちらも invoke(\"execute\", { request, turn: turn(request) })) だけを通します。\
        Tauri のコマンドを足さずに、aoto_ipc::Request に variant を足してください (docs/development.md「操作を足す」)。";
    let api = include_str!("../../src/api.ts");
    let invoked: Vec<&str> = api
        .split("invoke<")
        .skip(1)
        .filter_map(|rest| rest.split('"').nth(1))
        .collect();
    assert_eq!(invoked, ["execute", "execute"], "{FIX}");
    for answer in ["SentView", "ReadAnswer"] {
        assert!(
            api.contains(&format!(
                r#"invoke<{answer}>("execute", {{ request, turn: turn(request) }})"#
            )),
            "{FIX}"
        );
    }
    assert!(
        include_str!("main.rs").contains("tauri::generate_handler![execute]"),
        "{FIX}"
    );
}

/// トランスポートの切り替わり (頭出し、鳴らし直し、ループの折り返し、カウントイン、メトロノーム、停止) を、
/// アプリがデバイスのコールバックに渡す中身そのもので通す: 確保も解放もしない (`Mock::pump` が `assert_no_alloc` の中で呼ぶ)。
/// 再生位置は、コールバックが数で書き、制御側が待たずに読む。
#[test]
fn the_device_callback_body_never_allocates_through_transport_changes() {
    let (state, mock) = state();
    let run = |command: Command| handle(&state, &dispatch(command)).expect("command");
    for command in [
        Command::SceneLaunch { scene: 3.into() },
        Command::TempoSet { bpm: 300.0 },
        Command::LoopSet {
            start: 1.0.into(),
            end: 1.25.into(),
        },
        Command::LoopSetEnabled { enabled: true },
        Command::MetronomeSetEnabled { enabled: true },
        Command::CountInSet { bars: 1 },
    ] {
        run(command);
    }
    let (mut rolled, mut counted, mut held) = (false, false, false);
    for command in [
        Command::TransportSeek {
            position: 1.0.into(),
        },
        Command::TransportStart,
        Command::TransportStop,
        Command::TransportStart,
        Command::ClipLaunch {
            track: 1.into(),
            scene: 3.into(),
        },
        Command::LoopSetEnabled { enabled: false },
        Command::MetronomeSetEnabled { enabled: false },
        Command::TransportStop,
        Command::TransportStop,
    ] {
        run(command);
        // 1 つの依頼のあと 0.4 秒: 1/4 拍のループ (2400 フレーム) を何度も折り返し、カウントイン (0.8 秒) の途中で次が届く。
        for _ in 0..40 {
            mock.pump(480).expect("a running stream");
            let playhead = handle(&state, &Request::Show).expect("show").playhead;
            assert_eq!(playhead.at_ms, Some(0), "音声スレッドが書いた位置");
            rolled |= playhead.rolling;
            counted |= playhead.count_in_left.is_some();
            held |= !playhead.rolling && playhead.count_in_left.is_none();
            // ループの中を回っているあいだ、位置は範囲を出ない。
            let looping = handle(&state, &Request::Show)
                .expect("show")
                .project
                .transport;
            if playhead.rolling && looping.loop_range.enabled {
                assert!((1.0..1.25).contains(&playhead.beats), "{playhead:?}");
            }
        }
        state.tick_audio();
    }
    assert!(rolled && counted && held);
    // 止まっているときの停止で、頭に戻っている。
    let playhead = handle(&state, &Request::Show).expect("show").playhead;
    assert_eq!((playhead.beats, playhead.rolling), (0.0, false));
    assert_eq!(playhead.position.to_string(), "1:1:0");
}

/// 実際のコールバックの中身を通した、メーターの道。ミキサーを動かし続けながら (値は傾斜の途中)、
/// `aoto --live meters` の依頼を挟んでも、挟まなくても、書かれる音は 1 ビットも違わない。読んでも、文書・通し番号・設定は
/// 変わらない。(`Mock::pump` が、コールバックの中身を `assert_no_alloc` の中で呼ぶ。)
#[test]
fn meters_go_through_the_real_callback_without_changing_the_sound_or_the_document() {
    use aoto_core::MixParam;
    let play = |read: bool| {
        let (state, mock) = state();
        handle(&state, &dispatch(Command::SceneLaunch { scene: 3.into() })).expect("launch");
        let mut heard = Vec::new();
        for round in 0..12u8 {
            let track = (usize::from(round) % 6 + 1).into();
            let command = match round % 4 {
                0 => Command::TrackSetMix {
                    track,
                    param: MixParam::Pan,
                    value: -0.5,
                },
                1 => Command::TrackSetMute { track, muted: true },
                2 => Command::TrackSetSolo {
                    track,
                    soloed: true,
                },
                _ => Command::MasterSetVolume { volume_db: 6.0 },
            };
            let view = handle(&state, &dispatch(command)).expect("mix");
            let samples = mock.pump(700).expect("a running stream");
            heard.extend(samples.into_iter().map(f32::to_bits));
            if read {
                let before = handle(&state, &Request::Show).expect("show");
                let answer = handle(&state, &Request::Meters).expect("meters");
                let meters = answer.audio.clone().and_then(|audio| audio.meters);
                let meters = meters.expect("meters in the answer");
                assert!(meters.master.peak_db[0].is_some(), "{meters:?}");
                assert_eq!(
                    Some(&meters),
                    state.meters().as_ref(),
                    "画面に届くのも、同じ値"
                );
                assert_eq!(meters.tracks.len(), view.project.tracks.len());
                assert_eq!(
                    (answer.sequence, answer.revision),
                    (view.sequence, view.revision)
                );
                assert_eq!(handle(&state, &Request::Show).expect("show"), before);
            }
        }
        heard
    };
    assert_eq!(play(false), play(true));
}

/// 音の出ていないあいだと、別の文書に替わったあと (前の文書の音の大きさを、新しい文書のものとして見せない) は、無音。
#[test]
fn meters_are_silent_without_a_stream_and_never_show_the_previous_document() {
    let (state, mock) = state();
    let quiet = |meters: &Option<Meters>| {
        let meters = meters.as_ref().expect("meters");
        let mut all = meters.tracks.iter().map(|track| track.meter);
        meters.master == Meter::default() && all.all(|meter| meter == Meter::default())
    };
    assert!(quiet(&state.meters()), "まだ 1 度も鳴っていない");
    handle(&state, &dispatch(Command::SceneLaunch { scene: 3.into() })).expect("launch");
    mock.pump(4_000).expect("a running stream");
    assert!(!quiet(&state.meters()));

    let new = Request::New {
        expected: Expected::NOTHING,
    };
    handle(&state, &new).expect("new");
    assert!(quiet(&state.meters()), "コールバックが新しい文書に替わる前");
    mock.pump(4_000).expect("a running stream");
    assert!(quiet(&state.meters()));

    mock.unplug("mock:a");
    state.tick_audio();
    assert!(quiet(&state.meters()), "デバイスがいなくなった");
}

/// 画面へは、窓が見えていて、値が変わったときだけ送る。見えないあいだは読みもせず、見えるようになったら 1 度送る。
#[test]
fn meters_are_sent_to_the_window_only_while_visible_and_only_when_they_change() {
    let level = |peak: f32| {
        Some(Meters {
            tracks: Vec::new(),
            master: Meter::from_amplitude([peak; 2], [peak; 2], 0, 0),
            loudness: None,
            reductions: Vec::new(),
            input: None,
            preview: None,
        })
    };
    let mut feed = MeterFeed::default();
    assert_eq!(feed.next(true, || level(0.5)), level(0.5));
    assert_eq!(feed.next(true, || level(0.5)), None);
    assert_eq!(feed.next(true, || level(0.25)), level(0.25));
    // 読めなかったら、送らない (無音も送らない)。次に読めた値が同じなら、それも送らない。
    assert_eq!(feed.next(true, || None), None);
    assert_eq!(feed.next(true, || level(0.25)), None);
    assert_eq!(feed.next(false, || panic!("見えないのに読んだ")), None);
    assert_eq!(feed.next(true, || None), None);
    assert_eq!(feed.next(true, || level(0.25)), level(0.25));
}

/// 線が動かしている値も、窓が見えているあいだだけ。見えないあいだは、アプリの錠も取らない。画面が頼めば、変わっていなくても、並びごと。
#[test]
fn values_that_lines_move_are_read_only_while_the_window_is_visible() {
    let (state, mock) = state();
    let line = Command::EnvelopeSet {
        track: 1.into(),
        scene: aoto_core::LineHome::Song,
        target: "track_mix/pan".parse().expect("a target"),
        points: vec!["0:0.25".parse().expect("a point")],
    };
    handle(&state, &dispatch(line)).expect("a line");
    let mut feed = aoto_app::MovingFeed::default();
    let silent = state.moving(&mut feed, true).expect("the empty list");
    assert_eq!(silent.values, [], "まだ 1 度も鳴っていない");
    mock.pump(700).expect("a running stream");
    let state = Arc::new(state);
    {
        // 錠を取れば、答えは来ない。
        let _held = state.app();
        let (tell, told) = std::sync::mpsc::channel();
        let (state, mut feed) = (Arc::clone(&state), aoto_app::MovingFeed::default());
        std::thread::spawn(move || tell.send(state.moving(&mut feed, false)));
        let told = told.recv_timeout(Duration::from_secs(10));
        assert_eq!(told.expect("錠を待っている"), None);
    }
    let whole = state.moving(&mut feed, true).expect("the whole");
    assert_eq!(whole.values, [Some(0.25.into())]);
    assert_eq!(whole.targets.as_ref().map(Vec::len), Some(1));
    assert_eq!(state.moving(&mut feed, true), None);
    state.want_moving();
    assert_eq!(state.moving(&mut feed, true).as_ref(), Some(&whole));
    assert_eq!(state.moving(&mut feed, true), None);
    assert_eq!(state.moving(&mut feed, false), None);
    assert_eq!(state.moving(&mut feed, true), Some(whole));

    mock.unplug("mock:a");
    state.tick_audio();
    // 流れがなくなっても、曲は、止まったところに立っている: 曲の線の値は、そこのもの (止めたときと同じ)。
    assert_eq!(state.moving(&mut feed, true), None);
}

// ---- 窓を閉じる・アプリを終える ----

fn quit(discard: bool) -> Request {
    Request::Quit {
        discard,
        expected: Expected::NOTHING,
    }
}

/// 窓を閉じる操作 (赤いボタン・⌘W・⌘Q) も `aoto --live quit` も、同じ依頼。終えるのは、それが通ったときだけ。
#[test]
fn the_app_ends_only_after_a_quit_request_that_went_through() {
    let (state, mut output) = state();
    // 終える依頼ではないものは、通っても終えない。
    let shown = answer(&state, &Request::Show, None);
    assert!(!super::answers::ends_the_app(&Request::Show, &shown));

    handle(&state, &dispatch(Command::TempoSet { bpm: 99.0 })).expect("edit");
    let dirty = handle(&state, &Request::Show).expect("show");
    assert!(dirty.dirty);

    // 保存していない変更があれば、捨てると書いていない依頼は断られる。種類つきで、何も変えない。終えない。
    let refused = answer(&state, &quit(false), None);
    let refusal = refused.as_ref().expect_err("unsaved");
    assert_eq!(refusal.kind, FailureKind::Unsaved, "{refusal:?}");
    assert!(!super::answers::ends_the_app(&quit(false), &refused));
    assert_eq!(handle(&state, &Request::Show).expect("show"), dirty);
    assert_sounds_like(&mut output, &dirty);

    // 見ていた文書と違えば、捨てると書いてあっても断る。
    let outdated = answer(
        &state,
        &Request::Quit {
            discard: true,
            expected: Expected::revision(0.into()),
        },
        None,
    );
    assert_eq!(
        outdated.as_ref().expect_err("stale").kind,
        FailureKind::Stale
    );
    assert!(!super::answers::ends_the_app(&quit(true), &outdated));

    // 捨てると書けば通る。文書は、そのまま (終えるのは、このあとの `AppHandle::exit`)。
    let discarded = answer(&state, &quit(true), None);
    assert!(super::answers::ends_the_app(&quit(true), &discarded));
    assert_eq!(
        discarded.expect("discard").project,
        dirty.project,
        "通った依頼も、文書を変えない"
    );
}

/// 保存していない編集を `recovery` に書き留めるアプリ。
fn journalling(recovery: &std::path::Path) -> AppState {
    let audio = Controller::new(
        Mock::with(vec![device("mock:a")]),
        Preferences::nowhere(),
        || 0,
    );
    AppState::starting_from(Session::demo(), audio, Ok(recovery))
}

/// `recovery` を使って次に起動したアプリに並ぶ、前の起動の作業の数。
fn left_behind(recovery: &std::path::Path) -> usize {
    let next = journalling(recovery);
    let shown = handle(&next, &Request::Show).expect("show");
    shown.recovery.len()
}

/// レビュー (#93): 終える依頼が通ったあと、応答を待つあいだに届いた編集が通り、失われた。窓からも CLI からも断る。
/// 終えるのを始めるのは、通った依頼 1 つにつき 1 度だけで、応答を書き終えたあと。
#[test]
fn after_a_granted_quit_both_doors_refuse_changes_and_the_exit_starts_exactly_once() {
    let state = std::sync::Arc::new(state().0);
    let (end, ended) = std::sync::mpsc::channel();
    let folder = aoto_cases::Folder::new("quit-door");
    let path = folder.join("app.sock");
    let server = aoto_ipc::serve(&path, {
        let state = std::sync::Arc::clone(&state);
        move |request: Request| {
            let end = end.clone();
            super::answers::reply_to_cli(&state, &request, move |complete| {
                end.send(complete).expect("end");
            })
            .0
        }
    })
    .expect("serve");
    let ask = |request: Request| aoto_ipc::call(&path, &request).expect("an answer");
    let refused = |response: aoto_ipc::Response| match response {
        aoto_ipc::Response::Error(failure) => failure.class(),
        aoto_ipc::Response::Ok(_) => panic!("通ってしまいました"),
    };

    ask(dispatch(Command::TempoSet { bpm: 99.0 }));
    assert_eq!(refused(ask(quit(false))), FailureKind::Unsaved);
    assert!(ended.try_recv().is_err(), "断られた依頼では、終えない");

    assert!(matches!(ask(quit(true)), aoto_ipc::Response::Ok(_)));
    let limit = std::time::Duration::from_secs(5);
    assert_eq!(ended.recv_timeout(limit), Ok(true), "応答を書き終えてから");

    for late in [
        dispatch(Command::TempoSet { bpm: 137.0 }),
        quit(false),
        quit(true),
    ] {
        assert_eq!(refused(ask(late.clone())), FailureKind::Quitting, "CLI");
        let window = answer(&state, &late, None);
        assert_eq!(
            window.as_ref().expect_err("the window").kind,
            FailureKind::Quitting
        );
        assert!(!super::answers::ends_the_app(&late, &window));
    }
    assert!(matches!(ask(Request::Show), aoto_ipc::Response::Ok(_)));
    server.shutdown().expect("shutdown");
    assert!(ended.try_recv().is_err(), "終えるのを始めるのは 1 度だけ");
}

/// プロセスを終えられなかったら、また依頼を受け、捨てるはずだった変更も、また書き留められている。
#[test]
fn an_exit_that_does_not_happen_leaves_the_app_usable_and_journalled() {
    let folder = aoto_cases::Folder::new("no-exit");
    let recovery = folder.join("recovery");
    let state = journalling(&recovery);
    handle(&state, &dispatch(Command::TempoSet { bpm: 99.0 })).expect("edit");
    handle(&state, &quit(true)).expect("discard");
    let mut tried = 0;
    super::closing::exit_or_resume(&state, || tried += 1, std::time::Duration::ZERO);
    assert_eq!(tried, 1);
    let view = handle(&state, &dispatch(Command::TempoSet { bpm: 137.0 })).expect("usable");
    assert_eq!(view.protection, Protection::Protected);
    drop(state);
    assert_eq!(left_behind(&recovery), 1);
    std::fs::remove_dir_all(&recovery).expect("clean up");
}

/// Dock の「終了」・ログアウト・「それでも終了」は、終える依頼を通らない。そのとき、保存していない作業の記録は残る。
/// 終える依頼が通ったあとの終了では、捨てた作業は残らない。
#[test]
fn leaving_without_a_quit_request_keeps_the_journal_and_after_one_there_is_none() {
    let folder = aoto_cases::Folder::new("leave");
    let recovery = folder.join("recovery");
    for (asked, left) in [(false, 1), (true, 0)] {
        let state = journalling(&recovery);
        handle(&state, &dispatch(Command::TempoSet { bpm: 99.0 })).expect("edit");
        if asked {
            handle(&state, &quit(true)).expect("discard");
        }
        super::closing::leave(&state);
        drop(state);
        assert_eq!(left_behind(&recovery), left, "quit: {asked}");
        std::fs::remove_dir_all(&recovery).expect("clean up");
    }
}

/// 終わる途中で、ほかのスレッドが文書をつかんだままでも、待ち続けない (ログアウトを止めない)。
#[test]
fn leaving_does_not_wait_forever_for_a_stuck_request() {
    let (state, _output) = state();
    let held = state.app();
    std::thread::scope(|scope| {
        let left = scope.spawn(|| super::closing::leave(&state));
        let started = std::time::Instant::now();
        left.join().expect("leave");
        assert!(started.elapsed() < std::time::Duration::from_secs(5));
    });
    drop(held);
}

/// 画面が受け取ったと言わなければ、ネイティブのダイアログを 1 つだけ出す。受け取ったら出さない。勝手には終えない。
#[test]
fn a_window_that_does_not_acknowledge_the_close_request_gets_one_native_question() {
    let mut watch = super::closing::Watch::default();
    // 受け取った。期限が来ても、尋ねない。
    let asked = watch.ask().expect("ask");
    watch.acknowledge();
    assert!(!watch.overdue(asked));

    // 受け取らない。何度押されても、出すのは 1 つ。出ているあいだは、画面にも尋ねない。
    let first = watch.ask().expect("ask");
    let second = watch.ask().expect("ask");
    assert!(watch.overdue(first));
    assert!(!watch.overdue(second));
    assert_eq!(watch.ask(), None);
    // 選んだら、前に押したぶんの期限が来ても、もう出さない。次に押せば、また尋ねる。
    watch.answered();
    assert!(!watch.overdue(second));
    let third = watch.ask().expect("ask again");
    assert!(watch.overdue(third));
}

/// 終えるのは、「それでも終了」を選んだときだけ。ダイアログを閉じた・知らない答えは、キャンセル。
#[test]
fn only_the_explicit_button_quits_an_unresponsive_window_and_the_question_says_what_is_unknown() {
    use super::closing::{choice_of, question, Choice, CANCEL, QUIT_ANYWAY, RETRY};
    use tauri_plugin_dialog::MessageDialogResult as Pressed;
    for (pressed, choice) in [
        (Pressed::Custom(RETRY.to_owned()), Choice::Retry),
        (Pressed::Custom(QUIT_ANYWAY.to_owned()), Choice::QuitAnyway),
        (Pressed::Custom(CANCEL.to_owned()), Choice::Cancel),
        (Pressed::Custom("?".to_owned()), Choice::Cancel),
        (Pressed::Cancel, Choice::Cancel),
        (Pressed::Ok, Choice::Cancel),
        (Pressed::Yes, Choice::Cancel),
        (Pressed::No, Choice::Cancel),
    ] {
        assert_eq!(choice_of(&pressed), choice, "{pressed:?}");
    }
    let off = Protection::Off {
        reason: "no folder".to_owned(),
    };
    let known = [
        Some((false, Protection::Protected)),
        Some((true, Protection::Protected)),
        Some((true, off)),
        None,
    ];
    let texts = known.map(|state| question(state.as_ref()));
    for text in &texts {
        assert!(text.contains("まだ送っていない操作"), "{text}");
    }
    let [clean, journalled, unprotected, unknown] = texts;
    assert!(!clean.contains("保存していない変更"), "{clean}");
    assert!(
        journalled.contains("次の起動で取り戻せます"),
        "{journalled}"
    );
    assert!(unprotected.contains("失われます") && unprotected.contains("no folder"));
    assert!(unknown.contains("分かりません"), "{unknown}");
}

/// イベントの名前は、画面とアプリで同じ。
#[test]
fn the_window_and_the_app_use_the_same_event_names() {
    let api = include_str!("../../src/api.ts");
    for name in [
        super::closing::CLOSE_REQUESTED,
        super::closing::CLOSE_ACKNOWLEDGED,
        super::performing::PERFORMANCE_CHANGED,
        super::performing::PERFORMANCE_WANTED,
    ] {
        assert!(
            api.contains(&format!("\"{name}\"")),
            "src/api.ts に {name} がありません"
        );
    }
}
