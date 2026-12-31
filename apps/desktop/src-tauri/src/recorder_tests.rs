//! 録音を、アプリ本体のつなぎ方のまま、端から端まで。デバイスはテスト用の層で、時間はテストが 10 ミリ秒ずつ進める
//! ([`Studio::roll`])。本物のデバイスは開かず、OS に許可も求めない。

use std::path::{Path, PathBuf};
use std::sync::mpsc::Receiver;
use std::sync::Arc;
use std::time::Duration;

use aoto_app::{Scribing, Search, SoundHome, Work};
use aoto_core::{Command, LaunchQuantize, Session, TakeEnd};
use aoto_ipc::{
    AudioChange, AudioRefusalReason, AudioReport, Expected, InputChange, RateChoice, RecordState,
    Request, SlotRef, StoredTakeState, TakeFate, TakeResult, View,
};
use aoto_recording::{Microphone, Speaker};

use super::audio::Fault;
use super::audio_control::Controller;
use super::audio_devices::mock::{device, Mock};
use super::feeds::tell_recording;
use super::jobs::{Feed, Told};
use super::preferences::Preferences;
use super::tests::handle;
use super::{closing, AppState};

/// 演奏を曲に録るテスト。
#[path = "performing_tests.rs"]
mod performing;

/// 入力を聞くテスト。
#[path = "listen_tests.rs"]
mod listen;

/// 聞いてよいのは、頼まれているあいだだけ。
#[path = "consent_tests.rs"]
mod consent;

/// 試し聞きをしているところから、カウントインつきで録るテスト。
#[path = "count_in_tests.rs"]
mod count_in;

const ANY: Expected = Expected::NOTHING;
const RATE: u64 = 48_000;
/// 10 ミリ秒のフレーム数。
const BLOCK: usize = 480;
const MS: u64 = 1_000_000;
/// コールバックの時刻から、スピーカーを出るまでと、マイクに届いてからコールバックまで。
const OUT: u64 = 23 * MS;
const IN: u64 = 9 * MS;

struct Studio {
    dir: PathBuf,
    state: AppState,
    mock: Mock,
    works: Receiver<Work>,
    scribings: Receiver<Scribing>,
    searches: Receiver<Search>,
    pen: Option<Scribing>,
    /// ホストの時計 (ナノ秒)。
    now: u64,
    blocks: u64,
}

impl Drop for Studio {
    fn drop(&mut self) {
        self.leave_the_input();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// 時刻 `at` にマイクのところで鳴っている音。時刻ごとに違うので、録った音から、いつの音かが分かる。
fn sound_at(at: u64) -> f32 {
    let frame = (at + 10_000) * RATE / 1_000_000_000;
    (frame % 65_536 + 1) as f32 / 131_072.0
}

impl Studio {
    /// トラック 1 が録音待ちのオーディオトラック、シーンが 2 つの、保存してある曲。120 BPM。
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("aoto-studio-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("dir");
        let mock = Mock::with(vec![device("mock:out")]);
        mock.plug_input("mock:mic", 2, 48_000);
        let audio = Controller::new(mock.clone(), Preferences::nowhere(), || 0);
        let state = AppState::starting_from(Session::default(), audio, Ok(&dir.join("recovery")));
        let (state, works) = state.with_jobs();
        let (state, scribings) = state.with_recorder();
        let (state, _) = state.with_sounds(Ok(SoundHome::at(&dir.join("sounds"))));
        let (state, searches) = state.with_searches();
        state.launch_audio();
        let mut studio = Self {
            dir,
            state,
            mock,
            works,
            scribings,
            searches,
            pen: None,
            now: 1_000 * MS,
            blocks: 0,
        };
        studio.edit(Command::AudioTrackAdd {
            name: "Voice".to_owned(),
        });
        for name in ["A", "B"] {
            studio.edit(Command::SceneAdd {
                name: name.to_owned(),
            });
        }
        studio.edit(Command::TempoSet { bpm: 120.0 });
        studio.edit(Command::TrackSetArm {
            track: 1.into(),
            armed: true,
        });
        let path = studio.dir.join("song.aoto");
        studio.run(&Request::Save {
            path: Some(path),
            overwrite: None,
            expected: ANY,
        });
        studio.roll(20);
        studio
    }

    fn run(&self, request: &Request) -> View {
        handle(&self.state, request).unwrap_or_else(|error| panic!("{request:?}: {error}"))
    }

    /// CLI の接続から頼む。
    fn run_live(&mut self, request: &Request) -> aoto_ipc::Answer {
        let spare = super::tests::state().0;
        let state = Arc::new(std::mem::replace(&mut self.state, spare));
        let path = self.dir.join("s");
        let server = aoto_ipc::serve(&path, {
            let state = Arc::clone(&state);
            move |request: Request| super::answers::reply_to_cli(&state, &request, |_| {}).0
        })
        .expect("serve");
        let response = aoto_ipc::call(&path, request).expect("an answer");
        server.shutdown().expect("shutdown");
        self.state = Arc::into_inner(state).expect("the server is gone");
        match response {
            aoto_ipc::Response::Ok(answer) => *answer,
            aoto_ipc::Response::Error(failure) => panic!("{request:?}: {failure}"),
        }
    }

    fn refused(&self, request: &Request) -> AudioRefusalReason {
        match handle(&self.state, request) {
            Err(aoto_app::Error::Audio(refusal)) => refusal.reason,
            Err(other) => panic!("{other}"),
            Ok(_) => panic!("{request:?} went through"),
        }
    }

    fn edit(&self, command: Command) -> View {
        self.run(&Request::Dispatch {
            command,
            expected: ANY,
            gesture: None,
        })
    }

    fn record(scene: usize) -> Request {
        Request::RecordStart {
            slot: SlotRef {
                track: 1.into(),
                scene: scene.into(),
            },
            expected: ANY,
        }
    }

    fn start(&mut self) {
        self.run(&Self::record(1));
        self.pen = Some(self.scribings.try_recv().expect("a recording"));
    }

    fn stop(&self) {
        self.run(&Request::RecordStop {
            take: None,
            expected: ANY,
        });
    }

    fn state(&self) -> Option<RecordState> {
        self.run(&Request::Show).recording.map(|now| now.state)
    }

    /// 流れのブロックを 1 つ (10 ミリ秒) 進める。
    fn block(&mut self) {
        self.pump(BLOCK);
        self.blocks += 1;
    }

    /// 両方のコールバックを、`frames` フレームで 1 度ずつ。スピーカーに出たものを返す。
    fn pump(&mut self, frames: usize) -> Option<Vec<f32>> {
        let speaker = Speaker::leaves_at(self.now + OUT);
        let out = self.mock.pump_out(frames, speaker);
        let heard = self.now - IN;
        let data: Vec<f32> = (0..frames as u64)
            .flat_map(|frame| [sound_at(heard + frame * 1_000_000_000 / RATE), -0.5])
            .collect();
        self.mock.hear(&data, Microphone::reached_at(heard));
        self.now += frames as u64 * 1_000_000_000 / RATE;
        out
    }

    /// `blocks` ブロック進める。50 ミリ秒ごとに、アプリの刻み。
    fn roll(&mut self, blocks: usize) {
        for _ in 0..blocks {
            self.block();
            if self.blocks.is_multiple_of(5) {
                self.state.tick_audio();
            }
            self.write();
        }
    }

    /// 書く側を 1 歩。終わったら渡す。
    fn write(&mut self) {
        if let Some(scribing) = &mut self.pen {
            if scribing.step(Duration::from_nanos(self.now)) {
                let recorded = self.pen.take().expect("scribing").finish();
                self.state.app().execute(recorded).expect("recorded");
            }
        }
    }

    /// 録音が終わるまで (長くても 10 秒) 進めて、結果を返す。クリップにする仕事も終わらせる。
    fn finish(&mut self) -> TakeResult {
        for _ in 0..1_000 {
            if self.pen.is_none() {
                break;
            }
            self.roll(1);
        }
        assert!(self.pen.is_none(), "録音が終わらない: {:?}", self.state());
        if let Ok(work) = self.works.try_recv() {
            self.state.work_through(work);
        }
        let view = self.run(&Request::Show);
        assert_eq!(view.recording, None);
        *view.take.expect("a result")
    }

    /// 入力も、返ってきたものも、すべて片づいている。前の入力が残ったまま次を開いたことはない。
    fn assert_put_away(&mut self) {
        self.roll(10);
        assert!(self.state.audio().input_is_idle());
        assert_eq!(self.mock.input(), None);
        assert_eq!(self.mock.inputs_opened().1, 0);
    }

    /// 取り込んだ音 (32 bit 浮動小数の WAV) のサンプル。
    fn sound(&self) -> Vec<f32> {
        fn find(dir: &Path) -> Option<PathBuf> {
            let paths = std::fs::read_dir(dir).expect("dir");
            let mut paths = paths.map(|entry| entry.expect("entry").path());
            paths.find_map(|path| {
                if path.is_dir() {
                    find(&path)
                } else {
                    path.extension()
                        .is_some_and(|it| it == "wav")
                        .then_some(path)
                }
            })
        }
        let songs = std::fs::read_dir(&self.dir).expect("dir");
        let folder = songs
            .map(|entry| entry.expect("entry").path())
            .find(|path| path.is_dir() && !path.ends_with("recovery"))
            .expect("the asset folder");
        let bytes = std::fs::read(find(&folder).expect("a sound")).expect("read");
        let data = bytes.windows(4).position(|it| it == b"data").expect("data");
        let samples = bytes[data + 8..].as_chunks::<4>().0.iter();
        samples.map(|it| f32::from_le_bytes(*it)).collect()
    }

    fn takes(&self) -> Vec<aoto_ipc::StoredTake> {
        let job = self.run(&Request::TakeList).started.expect("a job");
        self.state
            .work_through(self.works.try_recv().expect("the list"));
        let view = self.run(&Request::JobStatus { job });
        view.takes.expect("takes").takes
    }

    fn clip_length(&self) -> Option<f64> {
        let view = self.run(&Request::Show);
        let clip = view.project.tracks[0].clips[0].as_ref()?;
        Some(clip.length_beats)
    }

    fn set_input(&self, input: InputChange) -> AudioReport {
        let change = AudioChange {
            input,
            ..AudioChange::default()
        };
        self.run(&Request::audio_set(change)).audio.expect("audio")
    }

    /// 曲と一緒に録り始めて、1 秒録ったところ。
    fn recording(name: &str) -> Self {
        let mut studio = Self::new(name);
        studio.start();
        studio.roll(10);
        studio.edit(Command::TransportStart);
        studio.roll(100);
        assert_eq!(studio.state(), Some(RecordState::Recording));
        studio
    }
}

fn end_of(result: &TakeResult) -> TakeEnd {
    result.summary.as_ref().expect("summary").end
}

fn reason(result: &TakeResult) -> Option<AudioRefusalReason> {
    result.refusal.as_ref().map(|refusal| refusal.reason)
}

/// 曲と一緒に録り始めて、小節の頭で終わる。録った音の頭は、曲の頭が**スピーカーから出た**ときに、マイクに届いた音。
#[test]
fn a_take_starts_with_the_song_where_it_was_heard_and_ends_on_the_bar() {
    let mut studio = Studio::new("song");
    studio.start();
    assert_eq!(studio.state(), Some(RecordState::Opening));
    studio.roll(3);
    assert_eq!(studio.state(), Some(RecordState::Waiting));
    // 刻みを待たずに再生しても、頼みは計画より先に届く。
    studio.edit(Command::TransportStart);
    let head = studio.now + OUT;
    studio.roll(110);
    studio.stop();
    studio.roll(80);
    assert_eq!(studio.state(), Some(RecordState::Recording), "小節の頭まで");
    let result = studio.finish();
    assert!(matches!(result.fate, TakeFate::Placed { .. }), "{result:?}");
    assert_eq!(end_of(&result), TakeEnd::Asked);
    assert_eq!(result.frames, 2 * RATE, "120 BPM の 1 小節");
    assert_eq!((result.gaps.len(), reason(&result)), (0, None));
    assert_eq!(result.trouble, None);
    assert_eq!(studio.clip_length(), Some(4.0));
    let sound = studio.sound();
    assert_eq!(sound.len(), 2 * 48_000, "モノラル");
    for (frame, sample) in sound.iter().enumerate().step_by(4_801) {
        let wanted = sound_at(head + frame as u64 * 1_000_000_000 / RATE);
        assert!(
            (sample - wanted).abs() < 3.0 / 131_072.0,
            "frame {frame}: {sample} {wanted}"
        );
    }
    studio.assert_put_away();
}

/// 動いている曲では、次の起動の境界から。
#[test]
fn a_take_that_is_asked_for_while_the_song_rolls_begins_on_the_next_boundary() {
    let mut studio = Studio::new("rolling");
    studio.edit(Command::TransportStart);
    let head = studio.now + OUT;
    studio.roll(30);
    studio.start();
    studio.roll(100);
    assert_eq!(studio.state(), Some(RecordState::Waiting));
    studio.roll(100);
    assert_eq!(studio.state(), Some(RecordState::Recording));
    studio.stop();
    let result = studio.finish();
    assert_eq!(result.frames, 2 * RATE);
    let first = studio.sound()[0];
    let wanted = sound_at(head + 2_000 * MS);
    assert!((first - wanted).abs() < 3.0 / 131_072.0, "{first} {wanted}");
}

/// 録っているあいだに入力の設定を変えても、出力も、録っている入力も、そのまま。効くのは次の録音から。
#[test]
fn changing_the_input_touches_neither_the_output_nor_the_running_take() {
    let mut studio = Studio::recording("input-change");
    let (opened, before) = (studio.mock.opened(), studio.mock.input());
    studio.mock.plug_input("mock:line", 4, 44_100);
    let report = studio.set_input(InputChange {
        device: Some("mock:line".parse().expect("device")),
        channels: Some("3/4".parse().expect("channels")),
        offset_frames: Some(480),
    });
    assert_eq!(report.status.settings.input.offset_frames, 480);
    assert_eq!(studio.mock.opened(), opened, "出力は開き直さない");
    assert_eq!(studio.mock.input(), before, "録っている入力も、そのまま");
    studio.stop();
    let result = studio.finish();
    assert_eq!((result.sample_rate, result.frames), (48_000, 2 * RATE));
    assert!(matches!(result.fate, TakeFate::Placed { .. }), "{result:?}");
    studio.edit(Command::Undo);
    studio.assert_put_away();
    studio.start();
    let recording = studio.run(&Request::Show).recording.expect("recording");
    assert_eq!((recording.channels, recording.sample_rate), (2, 44_100));
    assert_eq!(studio.mock.input().expect("input").device, "mock:line");
    assert_eq!(studio.mock.inputs_opened(), (2, 0));
}

/// 正のずらしは、録った音をそのぶん前に出す。チャンネルは、選んだものだけが入る。
#[test]
fn the_offset_moves_the_take_and_only_the_chosen_channels_are_kept() {
    let mut studio = Studio::new("offset");
    studio.set_input(InputChange {
        channels: Some("1/2".parse().expect("channels")),
        offset_frames: Some(480),
        ..InputChange::default()
    });
    studio.start();
    studio.roll(10);
    studio.edit(Command::TransportStart);
    let head = studio.now + OUT + 10 * MS;
    studio.roll(20);
    studio.stop();
    studio.finish();
    let sound = studio.sound();
    assert_eq!(sound.len() as u64, 2 * 2 * RATE, "ステレオ");
    let wanted = sound_at(head);
    assert!((sound[0] - wanted).abs() < 3.0 / 131_072.0);
    assert!(sound.iter().skip(1).step_by(2).all(|it| *it == -0.5));

    let mut studio = Studio::new("second-channel");
    studio.set_input(InputChange {
        channels: Some("2".parse().expect("channels")),
        ..InputChange::default()
    });
    studio.start();
    studio.roll(10);
    studio.edit(Command::TransportStart);
    studio.roll(20);
    studio.stop();
    studio.finish();
    let sound = studio.sound();
    assert_eq!(sound.len() as u64, 2 * RATE, "モノラル");
    assert!(sound.iter().all(|it| *it == -0.5));
}

/// 受け付けない入力の設定は、何も変えずに断る。つながっていない入力では、始められない。
#[test]
fn inputs_that_are_not_there_are_refused_and_nothing_opens() {
    let studio = Studio::new("refused");
    let before = studio.state.audio().status();
    let change = |input| {
        Request::audio_set(AudioChange {
            input,
            ..AudioChange::default()
        })
    };
    let device = |id: &str| Some(id.parse().expect("device"));
    let channels = |text: &str| Some(text.parse().expect("channels"));
    let cases = [
        (
            InputChange {
                device: device("mock:gone"),
                ..InputChange::default()
            },
            AudioRefusalReason::UnknownDevice,
        ),
        (
            InputChange {
                channels: channels("2/3"),
                ..InputChange::default()
            },
            AudioRefusalReason::UnsupportedInput,
        ),
        (
            InputChange {
                offset_frames: Some(48_001),
                ..InputChange::default()
            },
            AudioRefusalReason::BadOffset,
        ),
        (
            InputChange {
                offset_frames: Some(i32::MIN),
                ..InputChange::default()
            },
            AudioRefusalReason::BadOffset,
        ),
    ];
    for (input, reason) in cases {
        assert_eq!(studio.refused(&change(input)), reason);
    }
    assert_eq!(studio.state.audio().status(), before);
    studio.mock.unplug_input("mock:mic");
    let refused = studio.refused(&Studio::record(1));
    assert_eq!(refused, AudioRefusalReason::NoDevice);
    assert_eq!(studio.state(), None);
    assert_eq!(studio.mock.inputs_opened(), (0, 0));
    let report = studio.run(&Request::AudioDevices).audio.expect("audio");
    assert_eq!(report.inputs, Some(Vec::new()));
}

/// 出力が鳴っていなければ、録音する位置が決まらない。
#[test]
fn recording_needs_a_running_output() {
    let studio = Studio::new("silent-output");
    studio.mock.unplug("mock:out");
    studio.state.tick_audio();
    assert_eq!(
        studio.refused(&Studio::record(1)),
        AudioRefusalReason::NotPlaying
    );
    assert_eq!(studio.mock.inputs_opened(), (0, 0));
}

/// 許可を待っているあいだに、やめられる。答えが出るまで入力は閉じきらないので、次は断る。2 つ同時には開かない。
#[test]
fn stopping_while_macos_asks_ends_at_once_and_the_next_take_waits_for_the_answer() {
    let mut studio = Studio::new("asking");
    studio.mock.ask_for_permission();
    studio.start();
    studio.roll(400);
    assert_eq!(studio.state(), Some(RecordState::Opening), "いくらでも待つ");
    let second = handle(&studio.state, &Studio::record(2));
    assert!(matches!(
        second,
        Err(aoto_app::Error::AlreadyRecording { .. })
    ));
    studio.stop();
    studio.roll(1);
    let result = studio.finish();
    assert_eq!((&result.fate, reason(&result)), (&TakeFate::Nothing, None));
    assert_eq!(
        studio.refused(&Studio::record(1)),
        AudioRefusalReason::InputBusy
    );
    studio.mock.answer(true);
    studio.start();
    studio.roll(10);
    assert_eq!(studio.state(), Some(RecordState::Waiting));
    assert_eq!(studio.mock.inputs_opened(), (2, 0));
    studio.stop();
    studio.finish();
    studio.assert_put_away();
}

#[test]
fn a_denied_microphone_is_a_typed_answer_that_says_what_to_do() {
    let mut studio = Studio::new("denied");
    studio.mock.ask_for_permission();
    studio.start();
    studio.roll(10);
    studio.mock.answer(false);
    let result = studio.finish();
    assert_eq!(result.fate, TakeFate::Nothing);
    let refusal = result.refusal.expect("refusal");
    assert_eq!(refusal.reason, AudioRefusalReason::PermissionDenied);
    assert!(refusal.message.contains("System Settings"));
    studio.assert_put_away();
    // 許可したあとは、そのまま録れる。
    studio.start();
    studio.roll(10);
    assert_eq!(studio.state(), Some(RecordState::Waiting));
}

/// 開くのに失敗すると、コールバックが先に壊れ、理由はあとから決まる。どんなに間があいても、理由のない終わりにはならない。
#[test]
fn a_recording_never_ends_before_the_reason_is_known() {
    let mut studio = Studio::new("denied-late");
    studio.mock.ask_for_permission();
    studio.start();
    studio.roll(3);
    studio.mock.drop_the_listener();
    studio.roll(500);
    assert_eq!(studio.state(), Some(RecordState::Opening));
    studio.mock.answer(false);
    let result = studio.finish();
    assert_eq!(result.fate, TakeFate::Nothing);
    assert_eq!(reason(&result), Some(AudioRefusalReason::PermissionDenied));
    studio.assert_put_away();
}

/// 何も届かないまま間違いだけが届いたら、許可を待っているのではない: いつまでも待たない。届き始めれば、そのまま録れる。
#[test]
fn an_input_that_only_reports_an_error_is_given_up_after_a_while() {
    let mut studio = Studio::new("ailing");
    studio.mock.ask_for_permission();
    studio.start();
    studio.roll(5);
    studio.mock.input_fault(Fault::Other);
    studio.roll(200);
    assert_eq!(
        studio.state(),
        Some(RecordState::Opening),
        "すぐにはやめない"
    );
    studio.roll(150);
    assert!(studio.pen.is_none());
    let result = studio.finish();
    assert_eq!(result.fate, TakeFate::Nothing);
    assert_eq!(reason(&result), Some(AudioRefusalReason::OpenFailed));

    let mut studio = Studio::new("ailing-then-well");
    studio.mock.ask_for_permission();
    studio.start();
    studio.mock.input_fault(Fault::Other);
    studio.roll(100);
    studio.mock.answer(true);
    studio.roll(400);
    assert_eq!(studio.state(), Some(RecordState::Waiting));
    studio.edit(Command::TransportStart);
    studio.roll(20);
    studio.stop();
    let result = studio.finish();
    assert_eq!((result.frames, reason(&result)), (2 * RATE, None));
}

/// 取りこぼしは、長さが分からない。回数だけを、結果に載せる。
#[test]
fn the_input_s_own_reports_of_dropouts_are_counted() {
    let mut studio = Studio::recording("xruns");
    studio.mock.input_fault(Fault::Xrun);
    studio.roll(10);
    studio.mock.input_fault(Fault::Xrun);
    studio.mock.input_fault(Fault::Xrun);
    studio.stop();
    let result = studio.finish();
    assert_eq!((result.xruns, reason(&result)), (3, None));
    assert!(matches!(result.fate, TakeFate::Placed { .. }), "{result:?}");
}

/// 入力が止まって終わった録音の頼みを、エンジンが持ち続けない。
#[test]
fn the_engine_forgets_a_recording_that_ended_without_it() {
    let mut studio = Studio::recording("forgotten");
    assert!(studio.mock.is_recording());
    studio.mock.unplug_input("mock:mic");
    studio.finish();
    studio.roll(1);
    assert!(!studio.mock.is_recording());
}

/// 尋ねずに終わる道では、ほかの仕事を待っていたテイクを、入れはじめない。
#[test]
fn leaving_without_asking_starts_nothing_new() {
    let mut studio = Studio::recording("leaving-waiting");
    studio.run(&Request::AssetVerify);
    studio.stop();
    for _ in 0..1_000 {
        if studio.pen.is_some() {
            studio.roll(1);
        }
    }
    assert_eq!(studio.state(), Some(RecordState::Publishing));
    closing::leave(&studio.state);
    let work = studio.works.try_recv().expect("the check");
    studio.state.work_through(work);
    assert!(studio.works.try_recv().is_err(), "何も始まらない");
    let view = studio.run(&Request::Show);
    assert!(view.recording.is_none());
    let result = view.take.expect("a result");
    assert!(matches!(result.fate, TakeFate::Kept { .. }), "{result:?}");
}

/// 許可がなくても、macOS は無音を渡すことがある。録れたように見せない。
#[test]
fn a_take_of_nothing_but_zeros_says_so() {
    let mut studio = Studio::new("zeros");
    studio.start();
    for _ in 0..150 {
        studio
            .mock
            .pump_out(BLOCK, Speaker::leaves_at(studio.now + OUT));
        let at = Microphone::reached_at(studio.now - IN);
        studio.mock.hear(&[0.0; BLOCK * 2], at);
        studio.now += 10 * MS;
        if studio.now == 1_300 * MS {
            studio.edit(Command::TransportStart);
        }
        studio.state.tick_audio();
        studio.write();
    }
    assert_eq!(studio.state(), Some(RecordState::Recording));
    studio.edit(Command::TransportStop);
    for _ in 0..400 {
        studio
            .mock
            .pump_out(BLOCK, Speaker::leaves_at(studio.now + OUT));
        let at = Microphone::reached_at(studio.now - IN);
        studio.mock.hear(&[0.0; BLOCK * 2], at);
        studio.now += 10 * MS;
        studio.write();
    }
    let result = studio.finish();
    assert_eq!(end_of(&result), TakeEnd::TransportStopped);
    assert!(result.summary.expect("summary").silent);
    // 書けなかった理由とは分けて言う (画面は、`silent` を自分の言葉で書き、`trouble` はそのまま出す)。
    assert_eq!(result.trouble, None);
    assert!(result.silence.expect("a word").contains("System Settings"));
}

/// 入力がいなくなる・形が変わると、届いたところまでの録音になる。出力は、鳴り続ける。
#[test]
fn losing_the_input_ends_the_take_with_what_arrived_and_the_song_goes_on() {
    type Act = fn(&Mock);
    let lost: Act = |mock| mock.unplug_input("mock:mic");
    let changed: Act = |mock| mock.input_fault(Fault::ConfigChanged);
    for (name, act) in [("lost", lost), ("changed", changed)] {
        let mut studio = Studio::recording(name);
        let opened = studio.mock.opened();
        act(&studio.mock);
        let result = studio.finish();
        assert_eq!(end_of(&result), TakeEnd::InputLost, "{name}");
        assert_eq!(reason(&result), Some(AudioRefusalReason::InputLost));
        assert!(
            matches!(result.fate, TakeFate::Placed { .. }),
            "{name}: {result:?}"
        );
        assert!((RATE * 9 / 10..RATE * 12 / 10).contains(&result.frames));
        assert_eq!(studio.mock.opened(), opened, "{name}");
        studio.assert_put_away();
    }
}

/// 出力を開き直すと、時計が途切れる。録っていたら、そこまで。まだ始まっていなければ、何も録らずに、そう言う。
#[test]
fn reopening_the_output_ends_the_take_and_the_next_one_works() {
    let restart = Request::audio_restart();
    let rate = Request::audio_set(AudioChange {
        sample_rate: Some(RateChoice::Hz(96_000)),
        ..AudioChange::default()
    });
    for (name, request) in [("restart", restart), ("rate", rate)] {
        let mut studio = Studio::recording(name);
        studio.run(&request);
        let result = studio.finish();
        assert_eq!(end_of(&result), TakeEnd::OutputLost, "{name}");
        assert!(
            matches!(result.fate, TakeFate::Placed { .. }),
            "{name}: {result:?}"
        );
        assert!(result.frames >= RATE * 9 / 10, "{name}: {}", result.frames);
        studio.assert_put_away();
    }
    let mut studio = Studio::new("reopened-early");
    studio.mock.ask_for_permission();
    studio.start();
    studio.roll(5);
    studio.run(&Request::audio_restart());
    let result = studio.finish();
    assert_eq!(result.fate, TakeFate::Nothing);
    assert_eq!(reason(&result), Some(AudioRefusalReason::NotPlaying));
    studio.mock.answer(true);
    studio.start();
    studio.roll(10);
    assert_eq!(studio.state(), Some(RecordState::Waiting));
    // エンジンに頼んだあと、曲が動き出す前でも、同じように理由を言う。
    studio.run(&Request::audio_restart());
    let result = studio.finish();
    assert_eq!(result.fate, TakeFate::Nothing);
    assert_eq!(reason(&result), Some(AudioRefusalReason::NotPlaying));
}

/// 止めた出力を、デバイスの層がまだ壊していなくても、録音は片づき、次も録れる。
#[test]
fn an_output_that_lingers_does_not_hold_the_recording() {
    let mut studio = Studio::recording("lingering");
    studio.mock.linger(true);
    {
        let mut audio = studio.state.audio();
        audio.wait_for_stop(Duration::ZERO);
    }
    studio.run(&Request::audio_restart());
    studio.mock.pump_all(BLOCK);
    let result = studio.finish();
    assert_eq!(end_of(&result), TakeEnd::OutputLost);
    studio.mock.release();
    studio.assert_put_away();
}

/// 別の文書を開くと、録音はそこで終わり、テイクは残る。
#[test]
fn opening_another_document_ends_the_take_and_keeps_it() {
    let mut studio = Studio::recording("replaced");
    studio.run(&Request::New { expected: ANY });
    let result = studio.finish();
    assert_eq!(end_of(&result), TakeEnd::DocumentReplaced);
    assert!(matches!(result.fate, TakeFate::Kept { .. }), "{result:?}");
    let takes = studio.takes();
    assert_eq!(takes.len(), 1);
    assert_eq!(takes[0].state, StoredTakeState::Finished);
    studio.assert_put_away();
}

/// 音の索引を探している途中でも、残ったテイクをクリップにできる。検索は、そのまま続く。画面からも、CLI の接続からも。
#[test]
fn a_take_is_recovered_in_the_middle_of_a_search() {
    recovered_in_the_middle_of_a_search("searching", |studio, request| {
        studio.run(request);
    });
    recovered_in_the_middle_of_a_search("searching-live", |studio, request| {
        studio.run_live(request);
    });
}

fn recovered_in_the_middle_of_a_search(name: &str, ask: fn(&mut Studio, &Request)) {
    let mut studio = Studio::recording(name);
    studio.run(&Request::New { expected: ANY });
    studio.finish();
    let take = studio.takes().remove(0).take;
    studio.edit(Command::AudioTrackAdd {
        name: "Voice".to_owned(),
    });
    studio.edit(Command::SceneAdd {
        name: "A".to_owned(),
    });
    let search = Request::SoundSearch {
        query: aoto_ipc::SoundQuery::default(),
        limit: None,
        after: None,
    };
    ask(&mut studio, &search);
    let held = studio.searches.try_recv().expect("the search");
    let recover = Request::TakeRecover {
        take,
        slot: SlotRef {
            track: 1.into(),
            scene: 1.into(),
        },
        expected: ANY,
    };
    ask(&mut studio, &recover);
    let work = studio.works.try_recv().expect("the job of the take");
    studio.state.work_through(work);
    let view = studio.run(&Request::Show);
    assert!(view.project.tracks[0].clips[0].is_some());
    let searching = held.job();
    studio.state.search_through(held);
    let found = studio.run(&Request::JobStatus { job: searching });
    assert!(found.sounds.is_some());
}

/// 曲を止めると、録音もそのフレームで終わる。
#[test]
fn stopping_or_seeking_the_song_ends_the_take_on_that_frame() {
    let mut studio = Studio::recording("stopped");
    studio.edit(Command::TransportStop);
    let result = studio.finish();
    assert_eq!(end_of(&result), TakeEnd::TransportStopped);
    assert_eq!(result.frames, RATE);
}

/// 起動の境界がなければ、頼んだところで始まり、頼んだところで終わる。
#[test]
fn without_quantize_the_take_ends_at_once() {
    let mut studio = Studio::new("free");
    studio.edit(Command::LaunchSetQuantize {
        quantize: LaunchQuantize::None,
    });
    studio.edit(Command::TransportStart);
    studio.roll(33);
    studio.start();
    studio.roll(50);
    studio.stop();
    let result = studio.finish();
    assert_eq!(end_of(&result), TakeEnd::Asked);
    assert!(result.frames < RATE * 6 / 10, "{}", result.frames);
}

/// 録り終えたテイクを入れる仕事は、誰も待っていない。外からの変更として、画面に知らせる。
#[test]
fn the_window_is_told_when_a_take_becomes_a_clip() {
    let mut studio = Studio::recording("told");
    studio.stop();
    for _ in 0..1_000 {
        if studio.pen.is_some() {
            studio.roll(1);
        }
    }
    let work = studio.works.try_recv().expect("the job of the take");
    match studio.state.work_through(work) {
        Told::External(view, request) => {
            assert!(matches!(request, Request::TakeRecover { .. }));
            assert!(view.project.tracks[0].clips[0].is_some());
        }
        told => panic!("{told:?}"),
    }
}

/// 尋ねずに終わる道 (Dock の「終了」) でも、届いたところまでを書き終えてから終わる。
#[test]
fn leaving_without_asking_closes_the_take_first() {
    let mut studio = Studio::recording("leaving");
    let scribing = studio.pen.take().expect("scribing");
    let works = std::mem::replace(&mut studio.works, std::sync::mpsc::channel().1);
    let done = std::sync::atomic::AtomicBool::new(false);
    let works = std::thread::scope(|scope| {
        let (state, done) = (&studio.state, &done);
        scope.spawn(|| state.record_through(scribing));
        let worker = scope.spawn(move || {
            // 仕事のスレッドの代わり。
            while !done.load(std::sync::atomic::Ordering::Relaxed) {
                if let Ok(work) = works.try_recv() {
                    state.work_through(work);
                }
                std::thread::sleep(Duration::from_millis(1));
            }
            works
        });
        let (mock, mut now) = (&studio.mock, studio.now);
        scope.spawn(move || {
            while !done.load(std::sync::atomic::Ordering::Relaxed) {
                mock.pump_out(BLOCK, Speaker::leaves_at(now + OUT));
                mock.hear(&[0.5; BLOCK * 2], Microphone::reached_at(now - IN));
                now += 10 * MS;
                // 時計は、本物の時間より速く進めない: 書くスレッドに少し番が回ってこないだけで、ためる場所 (4 秒) があふれる。
                std::thread::sleep(Duration::from_millis(10));
            }
        });
        closing::leave(state);
        assert!(!state.app().is_recording());
        done.store(true, std::sync::atomic::Ordering::Relaxed);
        worker.join().expect("worker")
    });
    studio.works = works;
    studio.state.app().resume();
    let takes = studio.takes();
    assert_eq!(takes.len(), 1);
    let end = takes[0].summary.as_ref().expect("summary").end;
    assert_eq!(end, TakeEnd::Quit);
    assert!(takes[0].frames >= RATE * 9 / 10);
}

/// macOS は、使い道の文がバンドルにないアプリがマイクを開くと、そのアプリを終わらせる。
#[test]
fn the_bundle_says_what_the_microphone_is_for() {
    let plist = include_str!("../Info.plist");
    let (_, rest) = plist
        .split_once("<key>NSMicrophoneUsageDescription</key>")
        .expect("the key");
    let (_, text) = rest.split_once("<string>").expect("a string");
    let (text, _) = text.split_once("</string>").expect("a string");
    assert!(text.contains("録音"), "{text}");
}

/// 小節の途中で止めた曲を、そこから動かす: 録るのは、次の小節からではなく、動き出したところから。
#[test]
fn a_song_that_starts_in_the_middle_of_a_bar_is_recorded_from_there() {
    let mut studio = Studio::new("mid-bar");
    studio.edit(Command::TransportSeek {
        position: aoto_core::SongPosition::Beats(1.0),
    });
    studio.start();
    studio.roll(10);
    studio.edit(Command::TransportStart);
    let head = studio.now + OUT;
    studio.roll(20);
    assert_eq!(studio.state(), Some(RecordState::Recording));
    studio.stop();
    let result = studio.finish();
    assert_eq!(result.frames, RATE * 3 / 2, "1 小節の、残りの 3 拍");
    let (first, wanted) = (studio.sound()[0], sound_at(head));
    assert!((first - wanted).abs() < 3.0 / 131_072.0, "{first} {wanted}");
}

/// パンチを入れていれば、その窓だけを録る。
#[test]
fn only_the_punch_window_is_recorded() {
    let mut studio = Studio::new("punch");
    studio.edit(Command::PunchSet {
        start: aoto_core::SongPosition::Beats(1.0),
        end: aoto_core::SongPosition::Beats(3.0),
    });
    studio.edit(Command::PunchSetEnabled { enabled: true });
    studio.start();
    studio.roll(10);
    studio.edit(Command::TransportStart);
    studio.roll(40);
    assert_eq!(studio.state(), Some(RecordState::Waiting));
    let result = studio.finish();
    assert_eq!(end_of(&result), TakeEnd::PunchedOut);
    assert_eq!(result.frames, RATE);
}

/// 流れが止まったことは、コールバックが壊れるのを待たずに伝わる: 壊れるのが遅れても、録音はすぐ終わる。
#[test]
fn a_stream_that_stopped_ends_the_take_without_waiting_for_its_callback_to_go() {
    let mut studio = Studio::recording("told-at-once");
    studio.mock.linger(true);
    studio.state.audio().wait_for_stop(Duration::ZERO);
    studio.run(&Request::audio_restart());
    let before = studio.now;
    let result = studio.finish();
    assert_eq!(end_of(&result), TakeEnd::OutputLost);
    assert!(studio.now - before < 1_000 * MS, "{}", studio.now - before);
    studio.mock.release();

    let mut studio = Studio::new("input-told-at-once");
    studio.mock.ask_for_permission();
    studio.start();
    studio.roll(5);
    studio.mock.input_fault(Fault::DeviceLost);
    let before = studio.now;
    let result = studio.finish();
    assert_eq!(reason(&result), Some(AudioRefusalReason::InputLost));
    assert!(studio.now - before < 1_000 * MS, "{}", studio.now - before);
}

/// 入力のメーターは、入力が届いているあいだだけあり、録るチャンネルだけを測る。読んでも、文書も通し番号も変わらない。
#[test]
fn the_input_meter_measures_the_chosen_channel_and_only_while_the_input_is_open() {
    let mut studio = Studio::new("meter");
    let input = |studio: &Studio| studio.state.meters().expect("meters").input;
    assert_eq!(input(&studio), None, "録音を頼むまで、入力は開かない");
    studio.set_input(InputChange {
        channels: Some("2".parse().expect("channels")),
        ..InputChange::default()
    });
    studio.start();
    assert_eq!(input(&studio), None, "まだ何も届いていない");
    studio.roll(1);
    let before = studio.run(&Request::Show);
    let meter = input(&studio).expect("a level");
    let half = 20.0 * 0.5f32.log10();
    let near = |db: Option<f32>| (db.expect("a level") - half).abs() < 0.001;
    assert!(near(meter.peak_db[0]) && near(meter.rms_db[0]), "{meter:?}");
    assert_eq!(
        (meter.peak_db[1], meter.rms_db[1]),
        (None, None),
        "モノラル"
    );
    let report = studio.run(&Request::Meters).audio.expect("audio");
    assert_eq!(
        report.meters.expect("meters").input,
        Some(meter),
        "CLI にも"
    );
    assert_eq!(studio.run(&Request::Show), before);

    // 開き直した入力は、前の入力の値を引き継がない。
    studio.stop();
    studio.finish();
    assert_eq!(input(&studio), None, "閉じた");
    studio.assert_put_away();
    studio.set_input(InputChange {
        channels: Some("1/2".parse().expect("channels")),
        ..InputChange::default()
    });
    studio.start();
    assert_eq!(input(&studio), None);
    studio.roll(1);
    let meter = input(&studio).expect("a level");
    assert!(near(meter.peak_db[1]), "ステレオ: {meter:?}");
    assert!(!near(meter.peak_db[0]), "{meter:?}");
    studio.mock.input_fault(Fault::DeviceLost);
    studio.state.tick_audio();
    assert_eq!(input(&studio), None, "いなくなった");
}

/// 録音の進みと結果は、起きたら 1 度ずつ画面に届く。ほかの編集では届かない。
#[test]
fn the_window_is_told_of_every_step_of_a_recording_and_of_nothing_else() {
    let mut studio = Studio::new("each-step");
    let mut feed = Feed::default();
    let mut told = Vec::new();
    let mut look = |studio: &Studio| {
        let now = studio.state.app().recording();
        tell_recording(&mut feed, now, |change| {
            told.push(change);
            Ok::<_, ()>(())
        })
    };
    let mut step = |studio: &mut Studio| {
        studio.roll(1);
        look(studio).expect("told");
    };
    step(&mut studio);
    studio.edit(Command::TempoSet { bpm: 121.0 });
    studio.edit(Command::TempoSet { bpm: 120.0 });
    step(&mut studio);
    studio.start();
    for _ in 0..5 {
        step(&mut studio);
    }
    studio.edit(Command::TransportStart);
    for _ in 0..30 {
        step(&mut studio);
    }
    studio.stop();
    while studio.pen.is_some() {
        step(&mut studio);
    }
    studio.finish();
    step(&mut studio);
    studio.edit(Command::TempoSet { bpm: 121.0 });
    step(&mut studio);

    let mut states: Vec<_> = told
        .iter()
        .map(|change| change.recording.as_ref().map(|now| now.state))
        .collect();
    states.dedup();
    let wanted = [
        Some(RecordState::Waiting),
        Some(RecordState::Recording),
        Some(RecordState::Finishing),
        Some(RecordState::Publishing),
        None,
    ];
    assert_eq!(states, wanted, "{told:?}");
    let last = told.last().expect("told");
    assert!(matches!(
        last.take.as_ref().expect("a result").fate,
        TakeFate::Placed { .. }
    ));
    assert_eq!(
        told.iter()
            .filter(|change| change.recording.is_none())
            .count(),
        1
    );
    // 通し番号は、答えと同じもの: 画面は、どちらが新しいかを決められる。
    assert!(told.is_sorted_by_key(|change| change.sequence));
    // 長さは、書き終えたあとも戻らない。
    let lengths = told.iter().filter_map(|change| change.recording.as_ref());
    assert!(lengths.map(|now| now.frames).is_sorted(), "{told:?}");
}

/// 録っている途中で OS が許可を取り消したら、届いたところまでの録音になり、理由は許可のこと。
#[test]
fn losing_the_permission_while_recording_ends_the_take_and_says_what_to_do() {
    let mut studio = Studio::recording("revoked");
    studio.mock.input_fault(Fault::PermissionDenied);
    let result = studio.finish();
    assert_eq!(end_of(&result), TakeEnd::InputLost);
    assert!(matches!(result.fate, TakeFate::Placed { .. }), "{result:?}");
    let refusal = result.refusal.expect("refusal");
    assert_eq!(refusal.reason, AudioRefusalReason::PermissionDenied);
    assert!(refusal.message.contains("System Settings"));
    studio.assert_put_away();
}

/// 録っている入力がいなくなったことも、コールバックが壊れるのを待たずに伝わる (黙った時間から推し量るより、ずっと早い)。
#[test]
fn an_input_that_was_lost_ends_the_take_even_if_its_callback_lingers() {
    let mut studio = Studio::recording("input-lingers");
    studio.mock.linger(true);
    studio.mock.input_fault(Fault::DeviceLost);
    let before = studio.now;
    let result = studio.finish();
    assert_eq!(end_of(&result), TakeEnd::InputLost);
    assert!(studio.now - before < 200 * MS, "{}", studio.now - before);
    // まだ壊れていないうちは、次を開かない。
    assert_eq!(
        studio.refused(&Studio::record(2)),
        AudioRefusalReason::InputBusy
    );
    studio.mock.release();
    studio.mock.linger(false);
    studio.assert_put_away();
}

/// デバイスのバッファが、エンジンの 1 ブロックより長くても、録った音の位置は同じ。分けて鳴らす 2 つめからの頭にも、
/// それぞれの時刻が付く。
#[test]
fn a_buffer_longer_than_a_block_does_not_move_the_take() {
    let mut studio = Studio::new("long-buffers");
    studio.start();
    studio.roll(5);
    studio.edit(Command::TransportStart);
    let head = studio.now + OUT;
    // 200 ミリ秒 (エンジンの 1 ブロックは 4096 フレームまで)。
    let long = |studio: &mut Studio, count: usize| {
        for _ in 0..count {
            studio.pump(9_600);
            studio.state.tick_audio();
            studio.write();
        }
    };
    long(&mut studio, 6);
    studio.stop();
    long(&mut studio, 20);
    let result = studio.finish();
    assert_eq!((result.frames, result.gaps.len()), (2 * RATE, 0));
    let sound = studio.sound();
    for (frame, sample) in sound.iter().enumerate().step_by(4_801) {
        let wanted = sound_at(head + frame as u64 * 1_000_000_000 / RATE);
        assert!(
            (sample - wanted).abs() < 3.0 / 131_072.0,
            "frame {frame}: {sample} {wanted}"
        );
    }
}

/// 録音の側のものを、コールバックは捨てずに返す: 置き場をほかに誰も持っていなくても、解放するのは制御側。
#[test]
fn the_callback_hands_its_side_of_a_recording_back_instead_of_dropping_it() {
    use aoto_engine::exchange::{exchange, Capacity};
    let (_sender, receiver) = exchange::<aoto_engine::plan::RenderPlan>(Capacity::MIN);
    let link = std::sync::Arc::new(super::audio::Link::from(None, aoto_ipc::ChannelPair::FIRST));
    let (mut renderer, mut returned) = super::audio::Renderer::new(
        receiver,
        super::live::Hub::default().attach(),
        48_000,
        2,
        link,
        crate::consent::Watch::default(),
    );
    let mut buffer = vec![0.0f32; BLOCK * 2];
    let mut call = || assert_no_alloc::assert_no_alloc(|| renderer.fill(&mut buffer, None, None));
    let order = aoto_engine::record::RecordOrder {
        document: aoto_core::Generation::FIRST,
        starts: 0,
        seeks: 0,
        stops: 0,
        start: aoto_core::Grid::None,
        stop: aoto_core::Grid::None,
        punch: None,
    };
    let (input, side, reel) = aoto_recording::record(aoto_recording::Format {
        channels: 1,
        pick: aoto_recording::Pick { first: 0, count: 1 },
        input_rate: 48_000,
        output_rate: 48_000,
        offset: 0,
    });
    // 列の置き場の、最後の持ち主が、コールバックになる。
    drop((input, reel));
    let desk = returned.desk().expect("desk");
    assert!(desk.begin(order, side).is_ok());
    call();
    desk.release();
    call();
    desk.reclaim();
}

/// 録って、保存して、書き出したもの: 録った音、曲のファイル、書き出した音。`with` なら、そのあいだ、試し聞きを鳴らす。
fn recorded_saved_and_rendered(with: bool) -> (Vec<u32>, String, Vec<u32>) {
    let mut studio = Studio::new(if with { "heard" } else { "unheard" });
    let spare = super::tests::state().0;
    let (state, loads) = std::mem::replace(&mut studio.state, spare).with_loads();
    studio.state = state;
    let _rung = studio.state.audio().previews().0.connect();
    let heard = studio.dir.join("heard.wav");
    let sound = super::preview_tests::wav(48_000, &[(48_000, 0.5)]);
    std::fs::write(&heard, sound).expect("wav");
    let hear = |studio: &mut Studio| {
        if !with {
            studio.roll(5);
            return;
        }
        studio.run(&Request::SoundPlay {
            path: heard.clone(),
            seen: None,
            over: false,
        });
        let errand = studio.state.audio().previews().0.next();
        crate::previews::preview_through(&studio.state.audio, errand.expect("an errand"));
        studio.roll(4);
        assert!(studio.pump(BLOCK).expect("out").iter().any(|it| *it > 0.1));
        studio.blocks += 1;
        studio.state.tick_audio();
    };
    hear(&mut studio);
    // 録音が始まると、下げて終わる。
    studio.start();
    studio.roll(3);
    studio.edit(Command::TransportStart);
    studio.roll(110);
    studio.stop();
    let result = studio.finish();
    assert!(matches!(result.fate, TakeFate::Placed { .. }), "{result:?}");
    let take = result.take;
    studio.edit(Command::TransportStop);
    let sound = studio.sound();
    let load = loads.try_recv().expect("the take is read");
    studio.state.load_through(load).expect("loaded");
    hear(&mut studio);
    let path = studio.dir.join("song.aoto");
    let view = studio.run(&Request::Save {
        path: Some(path.clone()),
        overwrite: None,
        expected: ANY,
    });
    let launch = [aoto_core::Launch::Scene(1.into())];
    let playing = aoto_core::Runtime::launching(&view.project, &launch).expect("launch");
    let mut rendered = Vec::new();
    aoto_engine::render_blocks(
        &view.project,
        &playing,
        48_000,
        96_000,
        aoto_engine::Export {
            click: false,
            samples: studio.state.app().document().samples(),
            ..aoto_engine::Export::PLAIN
        },
        |block| {
            rendered.extend(block.iter().map(|it| it.to_bits()));
            Ok::<_, std::convert::Infallible>(())
        },
    )
    .expect("rendered");
    assert!(rendered.iter().any(|it| *it != 0), "録った音が鳴る");
    let song = std::fs::read_to_string(path).expect("the song");
    let sound = sound.into_iter().map(f32::to_bits).collect();
    // テイクの名前は、録った時刻から決まる。
    (sound, song.replace(&take, "TAKE"), rendered)
}

/// 試し聞きは、録ったテイクにも、曲のファイルにも、書き出しにも、1 バイトも入らない。
#[test]
fn a_preview_changes_no_byte_of_a_take_a_song_or_a_render() {
    let [(take, song, rendered), heard] = [false, true].map(recorded_saved_and_rendered);
    assert!(take == heard.0, "録った音");
    assert_eq!(song, heard.1);
    assert!(rendered == heard.2, "書き出した音");
}
