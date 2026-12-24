//! 依頼 (`Request`) の処理が、ドキュメントと音声スレッドの両方に正しく届くこと。
//! ウィンドウも音声デバイスも使わない。

use std::path::PathBuf;

use aoto_core::{Bpm, Command, Generation, Project, Runtime, Session};
use aoto_engine::plan::RenderPlan;
use aoto_ipc::{Request, View};

use super::{audio, handle, AppState};

/// 起動直後と同じ状態 (`main` が作るもの) と、音声スレッドが計画を受け取る口。デバイスは開かない。
fn state() -> (AppState, audio::Output) {
    let (feed, output) = audio::feed();
    (AppState::starting_from(Session::demo(), feed), output)
}

fn dispatch(command: Command) -> Request {
    Request::Dispatch {
        command,
        expected_revision: None,
        gesture: None,
    }
}

fn temp(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!("aoto-desktop-{name}-{}.aoto", std::process::id()))
}

/// 音声スレッドが次のコールバックで鳴らす計画。
fn live(output: &mut audio::Output) -> RenderPlan {
    output.latest().expect("a plan").clone()
}

/// `project` を `runtime` が鳴らしているもので鳴らす計画 (世代は `generation`)。
/// デバイスを開いていないので、レートは仮の 48 kHz。
fn plan_of(generation: Generation, project: &Project, runtime: &Runtime) -> RenderPlan {
    RenderPlan::new(generation, project, runtime, 48_000)
}

/// 音声スレッドが鳴らす計画が、画面に返した `view` のものであること。返すのは、その計画の世代。
fn assert_sounds_like(output: &mut audio::Output, view: &View) -> Generation {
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
    assert_eq!(live(&mut output).bpm(), Bpm::clamped(99.0));
    let view = handle(&state, &dispatch(Command::Undo)).expect("undo");
    assert_eq!(view.project, Project::demo());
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
            path: Some(path.clone()),
        },
    )
    .expect("save");
    assert_eq!((saved.path.as_deref(), saved.dirty), (path.to_str(), false));
    // 保存しても、鳴っている音は止まらない (同じ文書のまま)。
    assert_ne!(launched.runtime.playing(), []);
    let first = assert_sounds_like(&mut output, &launched);
    assert_eq!(first, state.app().document().generation());

    let empty = handle(&state, &Request::New).expect("new");
    assert_eq!((&empty.project, &empty.path), (&Project::default(), &None));
    // 別のプロジェクトに替わったことが、音声スレッドにも届く (エンジンがトラックごとの状態を捨てる)。
    let emptied = assert_sounds_like(&mut output, &empty);
    assert_ne!(emptied, first);

    let opened = handle(&state, &Request::Open { path: path.clone() }).expect("open");
    let _ = std::fs::remove_file(&path);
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
    let error = handle(&state, &Request::Open { path: missing })
        .expect_err("no such file")
        .to_string();
    assert!(error.contains("aoto-desktop-missing"), "{error}");
    let error = handle(&state, &Request::Save { path: None })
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
    // コールバックと、片づけの刻み (アプリでは音声用スレッドが 50 ms ごとに呼ぶ) がもう 1 度ずつ来れば、最後の状態になる。
    output.latest();
    output.reclaim();
    assert_sounds_like(&mut output, &last);
}

/// 画面からアプリへの入口は 1 つ。`src/api.ts` が呼ぶ名前と引数は、`main` が登録した `execute` と同じ。
#[test]
fn the_frontend_has_one_door_and_it_is_the_registered_command() {
    const FIX: &str = "画面からの依頼は、apps/desktop/src/api.ts の execute (invoke<View>(\"execute\", { request })) だけを通します。\
        Tauri のコマンドを足さずに、aoto_ipc::Request に variant を足してください (docs/development.md「操作を足す」)。";
    let api = include_str!("../../src/api.ts");
    let invoked: Vec<&str> = api
        .split("invoke<")
        .skip(1)
        .filter_map(|rest| rest.split('"').nth(1))
        .collect();
    assert_eq!(invoked, ["execute"], "{FIX}");
    assert!(
        api.contains(r#"invoke<View>("execute", { request })"#),
        "{FIX}"
    );
    assert!(
        include_str!("main.rs").contains("tauri::generate_handler![execute]"),
        "{FIX}"
    );
}
