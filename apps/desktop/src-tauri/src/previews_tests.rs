//! 試し聞きを、依頼から出力のコールバックまで通して確かめる。デバイスは開かない。音のファイルは、一時フォルダのもの。

use std::path::Path;
use std::sync::atomic::AtomicUsize;

use aoto_core::{Command, Session};
use aoto_ipc::{AudioDevice, Expected, FailureKind, Request, SlotRef, View};
use proptest::prelude::*;

use super::*;
use crate::audio_devices::mock::{device, Mock};
use crate::preferences::Preferences;
use crate::tests::handle;
use crate::AppState;

const RATE: u32 = 48_000;
const ANY: Expected = Expected::NOTHING;
/// 下げきる長さ (フレーム)。
const FALL: usize = 240;
/// コールバック 1 回のフレーム数。
const BLOCK: usize = 480;

/// 何も鳴っていない曲を開いているアプリ。読むスレッドの番は、テストが回す。
struct Rig {
    dir: PathBuf,
    state: AppState,
    mock: Mock,
    clock: Arc<AtomicU64>,
    errands: Receiver<Errand>,
}

impl Drop for Rig {
    fn drop(&mut self) {
        // アプリは、終わるまで持ち主を壊さないが、テストでは、入力のコールバックより先に壊れる。
        if self.mock.input().is_some() {
            self.mock.drop_the_listener();
        }
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

impl Rig {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("aoto-previews-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("dir");
        let mock = Mock::with(vec![device("mock:out")]);
        mock.plug_input("mock:mic", 2, RATE);
        let clock = Arc::new(AtomicU64::new(0));
        let preferences = Preferences::at(dir.join("preferences.json"));
        let audio = Controller::new(mock.clone(), preferences, {
            let clock = Arc::clone(&clock);
            move || clock.load(Ordering::SeqCst)
        });
        let recovery = dir.join("recovery");
        let state = AppState::starting_from(Session::default(), audio, Ok(&recovery));
        let errands = state.audio().previews().0.connect();
        state.launch_audio();
        let rig = Self {
            dir,
            state,
            mock,
            clock,
            errands,
        };
        rig.pump(BLOCK);
        rig
    }

    /// 32-bit float のステレオで、区間 (フレーム数と値) を順に並べた音。
    fn sound(&self, name: &str, rate: u32, parts: &[(usize, f32)]) -> PathBuf {
        let path = self.dir.join(name);
        std::fs::write(&path, wav(rate, parts)).expect("wav");
        path
    }

    fn try_run(&self, request: &Request) -> Result<View, Refusal> {
        handle(&self.state, request).map_err(|error| aoto_app::refusal(&error))
    }

    fn run(&self, request: &Request) -> View {
        self.try_run(request)
            .unwrap_or_else(|refusal| panic!("{request:?}: {refusal:?}"))
    }

    fn play(&self, path: &Path) -> View {
        self.run(&play(path))
    }

    /// 頼んで、読み終えるところまで。列 (2 秒) に入りきる音だけに使う。
    fn play_and_read(&self, path: &Path) {
        self.play(path);
        self.read();
    }

    /// 読むスレッドの番: 溜まっている頼みを、すべて済ませる。
    fn read(&self) {
        for errand in self.errands.try_iter() {
            preview_through(&self.state.audio, errand);
        }
    }

    /// 出力のコールバックを 1 度。左だけを返し、左右が同じことを確かめる。
    fn pump(&self, frames: usize) -> Vec<f32> {
        let out = self.mock.pump(frames).unwrap_or_default();
        let (pairs, _) = out.as_chunks::<2>();
        assert!(pairs.iter().all(|[left, right]| left == right));
        pairs.iter().map(|[left, _]| *left).collect()
    }

    /// `ms` ミリ秒進めて、刻みを 1 度。
    fn tick(&self, ms: u64) {
        self.clock.fetch_add(ms, Ordering::SeqCst);
        self.state.tick_audio();
    }

    fn preview(&self) -> Preview {
        self.state.audio().status().preview
    }

    fn sound_now(&self) -> PreviewSound {
        self.preview().sound.expect("a sound")
    }

    fn refused(&self, request: &Request) -> AudioRefusalReason {
        match handle(&self.state, request) {
            Err(aoto_app::Error::Audio(refusal)) => refusal.reason,
            other => panic!("{request:?}: {other:?}"),
        }
    }

    /// `until` になるまで、読むスレッドに時間を渡す。
    fn wait(&self, until: impl Fn(&Self) -> bool) {
        for _ in 0..2_000 {
            if until(self) {
                return;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("待っても来ない: {:?}", self.preview());
    }

    /// 本物の、読むスレッドを起こす。
    fn with_thread(&mut self) {
        let (_, none) = std::sync::mpsc::channel();
        let errands = std::mem::replace(&mut self.errands, none);
        keep_previewing(Arc::clone(&self.state.audio), errands);
    }
}

fn play(path: &Path) -> Request {
    Request::SoundPlay {
        path: path.to_owned(),
        seen: None,
        over: false,
    }
}

fn play_over(path: &Path) -> Request {
    Request::SoundPlay {
        path: path.to_owned(),
        seen: None,
        over: true,
    }
}

fn level_of(level_db: i32) -> Request {
    Request::SoundPlaySet {
        change: PreviewChange {
            level_db: Some(level_db),
            on_choosing: None,
        },
    }
}

fn wav(rate: u32, parts: &[(usize, f32)]) -> Vec<u8> {
    let frames: usize = parts.iter().map(|(frames, _)| frames).sum();
    let bytes = u32::try_from(frames * 8).expect("short");
    let mut out = b"RIFF".to_vec();
    out.extend((36 + bytes).to_le_bytes());
    out.extend(b"WAVEfmt \x10\0\0\0\x03\0\x02\0");
    out.extend(rate.to_le_bytes());
    out.extend((rate * 8).to_le_bytes());
    out.extend(b"\x08\0\x20\0data");
    out.extend(bytes.to_le_bytes());
    for (frames, value) in parts {
        out.extend(value.to_le_bytes().repeat(frames * 2));
    }
    out
}

fn near(value: f32, wanted: f64) -> bool {
    (f64::from(value) - wanted).abs() < 1e-5
}

fn at_level(value: f64, db: f64) -> f64 {
    value * 10_f64.powf(db / 20.0)
}

/// +6 dB の音も、はじめの大きさ (-12 dB) なら、何も変えずに鳴る。答えには、音が出ることと大きさが入り、文書は何も変わらない。
#[test]
fn a_file_at_plus_6_db_plays_unchanged_and_leaves_the_document_alone() {
    let rig = Rig::new();
    let before = rig.run(&Request::Show);
    let sound = rig.sound("loud.wav", RATE, &[(4_800, 2.0)]);
    let view = rig.play(&sound);
    let report = view.audio.expect("audio");
    assert_eq!(report.audible, Some(true));
    assert_eq!(report.status.preview.settings.level_db, -12);
    assert_eq!(rig.sound_now().state, PreviewState::Reading);
    rig.read();
    let out = rig.pump(4_800);
    rig.tick(50);
    let wanted = at_level(2.0, -12.0);
    // 上げきる 1 ms のあと。
    assert!(out[48..].iter().all(|value| near(*value, wanted)));
    let mut meters = rig.state.meters().expect("meters");
    // ちょうど鳴らし終えたところで、まだ終わりとは見えていないこともある。
    if let Some(meter) = meters.preview.take() {
        assert_eq!((meter.turn, meter.seconds), (1, 0.1));
    }
    assert_eq!(meters.master.peak_db, [None; 2], "マスターに入らない");
    assert!(rig.pump(BLOCK).iter().all(|value| *value == 0.0));
    rig.tick(50);
    let now = rig.sound_now();
    assert_eq!(now.state, PreviewState::Ended);
    assert!((now.peak_db.expect("a peak") - 6.0206).abs() < 1e-3);
    assert_eq!((now.turn, now.gaps, now.path), (1, 0, sound));
    let after = rig.run(&Request::Show);
    assert_eq!(after.project, before.project);
    assert_eq!(
        (after.revision, after.dirty, after.runtime),
        (before.revision, before.dirty, before.runtime)
    );
}

#[test]
fn a_file_of_another_rate_keeps_its_length() {
    let rig = Rig::new();
    let sound = rig.sound("cd.wav", 44_100, &[(4_410, 0.5)]);
    rig.play_and_read(&sound);
    let out = rig.pump(6_000);
    let wanted = at_level(0.5, -12.0);
    assert!(out[200..4_600].iter().all(|value| near(*value, wanted)));
    assert!(out[4_800..].iter().all(|value| *value == 0.0));
}

/// 0 dBFS を超えて出るところの手前で止め、ピークを言う。もう 1 度、そのつもりで頼めば、そのまま鳴る。
#[test]
fn a_sound_stops_before_full_scale_unless_it_is_asked_for() {
    let rig = Rig::new();
    let sound = rig.sound("hot.wav", RATE, &[(4_800, 0.5), (4_800, 100.0)]);
    rig.play_and_read(&sound);
    let out = rig.pump(9_600);
    assert!(near(out[1_000], at_level(0.5, -12.0)));
    assert!(out.iter().all(|value| value.abs() <= 0.5));
    // すぐ手前まで鳴り、そこへ向けて下げきっている。
    assert!(near(out[4_500], at_level(0.5, -12.0)));
    assert!(out[4_799].abs() < 0.005);
    assert!(out[4_800..].iter().all(|value| *value == 0.0));
    rig.tick(50);
    let now = rig.sound_now();
    assert_eq!(now.state, PreviewState::TooLoud);
    assert!((now.peak_db.expect("a peak") - 40.0).abs() < 1e-3);

    rig.run(&play_over(&sound));
    rig.read();
    let out = rig.pump(9_600);
    assert!(near(out[9_000] / 100.0, at_level(1.0, -12.0)));
    rig.tick(50);
    rig.pump(BLOCK);
    rig.tick(50);
    assert_eq!(rig.sound_now().state, PreviewState::Ended);
}

/// ちょうど 0 dBFS は、超えていない。
#[test]
fn full_scale_itself_is_not_too_loud() {
    let rig = Rig::new();
    rig.run(&level_of(0));
    rig.play_and_read(&rig.sound("full.wav", RATE, &[(4_800, -1.0)]));
    let out = rig.pump(4_800);
    assert!(out[48..].iter().all(|value| near(*value, -1.0)));
}

/// もう列に入れた音も、大きさを上げて 0 dBFS を超えることになれば、超える前に止まる。`over` なら、止まらない。
#[test]
fn raising_the_level_never_takes_a_playing_sound_over_full_scale() {
    for over in [false, true] {
        let rig = Rig::new();
        let sound = rig.sound("loud.wav", RATE, &[(24_000, 2.0)]);
        rig.run(&Request::SoundPlay {
            path: sound,
            seen: None,
            over,
        });
        rig.read();
        rig.pump(BLOCK);
        rig.run(&level_of(-7));
        let out = rig.pump(1_000);
        assert!(near(out[500], at_level(2.0, -7.0)));
        rig.run(&level_of(-5));
        let out = rig.pump(1_000);
        if over {
            assert!(near(out[500], at_level(2.0, -5.0)));
        } else {
            assert!(out.iter().all(|value| *value <= 1.0));
            assert!(out[FALL..].iter().all(|value| *value == 0.0));
            assert_eq!(rig.sound_now().state, PreviewState::TooLoud);
        }
    }
}

/// 止めるもの、1 つずつ。どれも、下げきる 5 ミリ秒のあとは無音で、読むのもやめる。
#[test]
fn everything_that_stops_a_preview_stops_it() {
    let armed_slot = || {
        let edits = [
            Command::AudioTrackAdd {
                name: "Voice".to_owned(),
            },
            Command::SceneAdd {
                name: "A".to_owned(),
            },
            Command::TrackSetArm {
                track: 1.into(),
                armed: true,
            },
        ];
        edits.map(Request::dispatch)
    };
    let record = Request::RecordStart {
        slot: SlotRef {
            track: 1.into(),
            scene: 1.into(),
        },
        expected: ANY,
    };
    let quit = Request::Quit {
        discard: true,
        expected: ANY,
    };
    let stop = Request::dispatch(Command::TransportStop);
    for by in [
        Request::SoundStop,
        stop,
        Request::New { expected: ANY },
        record,
        quit,
    ] {
        let mut rig = Rig::new();
        let (state, _scribings) = {
            let spare = crate::tests::state().0;
            std::mem::replace(&mut rig.state, spare).with_recorder()
        };
        rig.state = state;
        for edit in armed_slot() {
            rig.run(&edit);
        }
        let sound = rig.sound("long.wav", RATE, &[(48_000, 0.5)]);
        rig.play_and_read(&sound);
        rig.pump(BLOCK);
        rig.tick(50);
        assert_eq!(rig.sound_now().state, PreviewState::Playing, "{by:?}");
        // 曲を鳴らし始めても、止まらない。
        rig.run(&Request::dispatch(Command::TransportStart));
        assert_eq!(rig.sound_now().state, PreviewState::Playing);
        rig.run(&by);
        if matches!(by, Request::Quit { .. }) {
            // 終える途中の道は、どれも `App::leave` を通る。
            rig.state.app().leave();
        }
        assert_eq!(rig.sound_now().state, PreviewState::Ended, "{by:?}");
        let out = rig.pump(BLOCK);
        assert!(out[0] > 0.1, "{by:?}: 下げずに切れた");
        assert!(out[FALL..].iter().all(|value| *value == 0.0), "{by:?}");
        if matches!(by, Request::RecordStart { .. }) {
            assert_eq!(rig.refused(&play(&sound)), AudioRefusalReason::Recording);
        }
    }
}

/// デバイスがいなくなれば、そこで終わる (下げる時間はない)。開き直した流れでは、鳴らし直さない。
#[test]
fn a_lost_or_reopened_device_ends_the_preview() {
    for lost in [true, false] {
        let rig = Rig::new();
        rig.play_and_read(&rig.sound("long.wav", RATE, &[(48_000, 0.5)]));
        assert!(rig.pump(BLOCK)[400] > 0.1);
        if lost {
            rig.mock.fault(crate::audio::Fault::DeviceLost);
            rig.tick(50);
        } else {
            rig.run(&Request::audio_restart());
        }
        assert_eq!(rig.sound_now().state, PreviewState::Ended);
        for _ in 0..5 {
            assert!(rig.pump(BLOCK).iter().all(|value| *value == 0.0));
            rig.tick(50);
        }
        // 次の頼みは、新しい流れで鳴る。
        rig.play_and_read(&rig.sound("next.wav", RATE, &[(4_800, 0.25)]));
        assert!(near(rig.pump(BLOCK)[400], at_level(0.25, -12.0)));
    }
}

/// 止まっている流れでは断る。いつでも通る `sound_stop` は、鳴っていなくても通る。
#[test]
fn a_preview_never_opens_the_output() {
    let rig = Rig::new();
    let sound = rig.sound("a.wav", RATE, &[(4_800, 0.5)]);
    rig.run(&Request::SoundStop);
    rig.mock.unplug("mock:out");
    rig.mock.fault(crate::audio::Fault::DeviceLost);
    rig.tick(50);
    let opened = rig.mock.opened();
    assert_eq!(rig.refused(&play(&sound)), AudioRefusalReason::NotPlaying);
    assert_eq!(rig.preview().sound, None);
    assert!(rig.errands.try_recv().is_err(), "読みもしない");
    rig.run(&Request::SoundStop);
    assert_eq!(rig.mock.opened(), opened);
}

/// コールバックが 1 度も来ないうちに何度押しても、最後の 1 つが鳴る。
#[test]
fn the_last_of_many_presses_wins() {
    let mut rig = Rig::new();
    let sound = |n: usize| {
        let value = 0.1 * n as f32;
        rig.sound(&format!("{n}.wav"), RATE, &[(9_600, value)])
    };
    let sounds: Vec<_> = (1..=7).map(sound).collect();
    // 声に渡せるだけ渡しきる。
    for sound in &sounds[..LENT] {
        rig.play_and_read(sound);
    }
    rig.with_thread();
    for sound in &sounds[LENT..] {
        rig.play(sound);
    }
    std::thread::sleep(Duration::from_millis(30));
    let last = rig.sound_now();
    assert_eq!((last.turn, &last.state), (7, &PreviewState::Reading));
    rig.wait(|rig| {
        rig.pump(BLOCK);
        rig.tick(0);
        rig.sound_now().state == PreviewState::Playing
    });
    assert!(near(rig.pump(BLOCK)[400], at_level(0.7, -12.0)));
}

/// 前の音は、頼んだところで止まる: 読むスレッドを待たない。まだ読み始めていないうちに止めた音は、開かない。
#[test]
fn a_press_ends_the_sound_before_it_at_once() {
    let rig = Rig::new();
    let sound = rig.sound("a.wav", RATE, &[(9_600, 0.5)]);
    rig.play_and_read(&sound);
    assert!(rig.pump(BLOCK)[400] > 0.0);
    rig.play(&sound);
    let out = rig.pump(BLOCK);
    assert!(out[FALL..].iter().all(|value| *value == 0.0));

    rig.run(&Request::SoundStop);
    let turn = rig.errands.try_recv().expect("an errand").turn;
    let begun = rig.state.audio().begin_preview(turn);
    assert!(matches!(begun, Begin::Gone));
}

/// 列がいっぱいで待っている読むスレッドも、止めれば、鳴らすところが進まなくても、次へ移れる。
#[test]
fn a_reader_waiting_at_a_full_queue_is_let_go_by_a_stop() {
    let rig = Rig::new();
    rig.play(&rig.sound("a.wav", RATE, &[(9_600, 0.5)]));
    let turn = rig.errands.try_recv().expect("an errand").turn;
    let Begin::Go(mut pourer) = rig.state.audio().begin_preview(turn) else {
        panic!("not begun")
    };
    pourer.start(RATE);
    // 列は 2 秒ぶん。
    assert!(pourer.hear(&vec![[0.5; 2]; 96_000]));
    assert!(pourer.feeder.room() < 1_024);
    let waiting = std::thread::spawn(move || pourer.hear(&[[0.5; 2]; 1_024]));
    rig.run(&Request::SoundStop);
    rig.wait(|_| waiting.is_finished());
    assert!(!waiting.join().expect("the reader"));
}

/// 開き直した流れでも、大きさは設定のまま。
#[test]
fn a_new_stream_keeps_the_level() {
    let rig = Rig::new();
    rig.run(&level_of(-24));
    rig.run(&Request::audio_restart());
    rig.pump(BLOCK);
    rig.play_and_read(&rig.sound("a.wav", RATE, &[(9_600, 0.5)]));
    assert!(near(rig.pump(BLOCK)[400], at_level(0.5, -24.0)));
}

/// 読むスレッドがディスクから返らなくても、止めれば止まる。答えないと分かったら、待たせずに断り、返ってきたら、また鳴る。
#[test]
fn a_disk_that_does_not_answer_holds_up_nobody() {
    let rig = Rig::new();
    let sound = rig.sound("a.wav", RATE, &[(9_600, 0.5)]);
    rig.play(&sound);
    // 半分だけ渡して、返らない。
    let turn = rig.errands.try_recv().expect("an errand").turn;
    let begun = rig.state.audio().begin_preview(turn);
    let Begin::Go(mut pourer) = begun else {
        panic!("not begun")
    };
    pourer.start(RATE);
    assert!(pourer.hear(&vec![[0.5; 2]; 24_000]));
    rig.pump(BLOCK);
    rig.tick(50);
    rig.run(&Request::SoundStop);
    let out = rig.pump(BLOCK);
    assert!(out[FALL..].iter().all(|value| *value == 0.0));

    // まだ、答えないとは分かっていない: 次の頼みは待つ。
    rig.play(&sound);
    for _ in 0..98 {
        rig.tick(50);
    }
    assert_eq!(rig.sound_now().state, PreviewState::Reading);
    rig.tick(50);
    rig.tick(50);
    let PreviewState::Failed { refusal } = rig.sound_now().state else {
        panic!("{:?}", rig.sound_now());
    };
    assert_eq!(refusal.kind, FailureKind::NotAnswering);
    assert_eq!(
        rig.refused(&play(&sound)),
        AudioRefusalReason::SoundNotAnswering
    );
    rig.run(&Request::SoundStop);

    let outcome = pourer.conclude(Ok(false));
    rig.state.audio().preview_read(turn, outcome);
    drop(pourer);
    rig.pump(BLOCK);
    rig.play_and_read(&sound);
    rig.pump(BLOCK);
    assert!(near(rig.pump(BLOCK)[400], at_level(0.5, -12.0)));
}

/// 列がいっぱいで休んでいるのは、ディスクが答えないのとは違う。そのあいだにファイルが書き換えられたら、途中で終わり、そう言う。
#[test]
fn a_full_queue_is_not_a_silent_disk_and_a_changed_file_is_not_played_on() {
    let mut rig = Rig::new();
    let sound = rig.sound("long.wav", RATE, &[(48_000 * 6, 0.5)]);
    rig.with_thread();
    rig.play(&sound);
    rig.wait(|rig| rig.preview().sound.and_then(|it| it.peak_db).is_some());
    for _ in 0..300 {
        rig.tick(50);
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(rig.sound_now().state, PreviewState::Reading);
    std::fs::write(&sound, wav(RATE, &[(48_000 * 6, 0.25)])).expect("rewrite");
    rig.wait(|rig| {
        rig.pump(4_800);
        rig.tick(0);
        matches!(rig.sound_now().state, PreviewState::Failed { .. })
    });
    let PreviewState::Failed { refusal } = rig.sound_now().state else {
        panic!("not failed")
    };
    assert_eq!(refusal.kind, FailureKind::SoundChanged);
}

/// 読めない音は、わけを言う。鳴っていた音は、頼まれたところで止まっている。
#[test]
fn a_sound_that_cannot_be_read_says_why() {
    let rig = Rig::new();
    let broken = rig.dir.join("broken.wav");
    std::fs::write(&broken, "RIFF").expect("write");
    let sound = rig.sound("a.wav", RATE, &[(4_800, 0.5)]);
    let unseen = Request::SoundPlay {
        path: sound,
        seen: Some("0".to_owned().into()),
        over: false,
    };
    let missing = play(&rig.dir.join("none.wav"));
    for request in [play(&broken), unseen, missing] {
        rig.run(&request);
        rig.read();
        assert!(rig.pump(BLOCK).iter().all(|value| *value == 0.0));
        rig.tick(50);
        let state = rig.sound_now().state;
        assert!(matches!(state, PreviewState::Failed { .. }), "{request:?}");
    }
}

/// 設定は、アプリの設定ファイルに残る。範囲の外と、変えるもののない依頼は、何も変えない。
#[test]
fn the_settings_are_kept_and_bad_ones_are_refused() {
    let rig = Rig::new();
    let wanted = PreviewSettings {
        level_db: -20,
        on_choosing: true,
    };
    let change = PreviewChange {
        level_db: Some(-20),
        on_choosing: Some(true),
    };
    let report = rig.run(&Request::SoundPlaySet { change }).audio;
    assert_eq!(report.expect("audio").status.preview.settings, wanted);
    let kept = || Preferences::at(rig.dir.join("preferences.json")).load();
    assert_eq!(kept().settings.preview, wanted);
    for level in [1, -71] {
        assert_eq!(rig.refused(&level_of(level)), AudioRefusalReason::BadLevel);
    }
    let nothing = Request::SoundPlaySet {
        change: PreviewChange::default(),
    };
    assert_eq!(rig.refused(&nothing), AudioRefusalReason::EmptyChange);
    assert_eq!(rig.preview().settings, wanted);
    assert_eq!(kept().settings.preview, wanted);
    // 次の音は、その大きさで鳴る。
    rig.play_and_read(&rig.sound("a.wav", RATE, &[(4_800, 0.5)]));
    assert!(near(rig.pump(BLOCK)[400], at_level(0.5, -20.0)));
}

#[derive(Debug, Clone, Copy)]
enum Step {
    Play(usize),
    Stop,
    Song,
    Read,
    Pump(usize),
    Restart,
    Lost,
}

fn step() -> impl Strategy<Value = Step> {
    prop_oneof![
        4 => (1usize..5).prop_map(Step::Play),
        2 => Just(Step::Stop),
        1 => Just(Step::Song),
        4 => Just(Step::Read),
        4 => (1usize..1_500).prop_map(Step::Pump),
        1 => Just(Step::Restart),
        1 => Just(Step::Lost),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 64, ..ProptestConfig::default() })]

    /// 何が、どの順で起きても: 下げきる長さを過ぎて聞こえるのは、最後に頼んだ、止めていない音だけ。
    #[test]
    fn only_the_last_sound_that_was_not_stopped_is_heard(
        steps in prop::collection::vec(step(), 1..40),
    ) {
        let rig = Rig::new();
        let sound = |n: usize| {
            rig.sound(&format!("{n}.wav"), RATE, &[(6_000, 0.1 * n as f32)])
        };
        let sounds: Vec<_> = (0..5).map(sound).collect();
        let mut wanted = None;
        // 前の音を止めてから、まだ下げきっていないフレーム数。
        let mut fading = 0;
        for step in steps {
            match step {
                Step::Play(n) => {
                    rig.play(&sounds[n]);
                    wanted = Some(n);
                    fading = FALL;
                }
                Step::Stop => {
                    rig.run(&Request::SoundStop);
                    wanted = None;
                    fading = FALL;
                }
                Step::Song => {
                    rig.run(&Request::New { expected: ANY });
                    wanted = None;
                    fading = FALL;
                }
                // 渡せる場所がなければ、読むスレッドは待つ。ここでは、先にコールバックを回す。
                Step::Read => {
                    fading = FALL.saturating_sub(rig.pump(FALL).len());
                    rig.read();
                }
                Step::Pump(frames) => {
                    let out = rig.pump(frames);
                    let level = wanted.map_or(0.0, |n| at_level(0.1 * n as f64, -12.0));
                    for value in out.iter().skip(fading) {
                        // 上げ下げのあいだは、その音の大きさまで。
                        prop_assert!((0.0..=level + 1e-5).contains(&f64::from(*value)));
                    }
                    fading = fading.saturating_sub(frames);
                }
                Step::Restart => {
                    rig.run(&Request::audio_restart());
                    wanted = None;
                    fading = 0;
                }
                Step::Lost => {
                    rig.mock.fault(crate::audio::Fault::DeviceLost);
                    rig.tick(50);
                    // 続けていなくなると、開き直すまで間があく。
                    rig.run(&Request::audio_restart());
                    wanted = None;
                    fading = 0;
                }
            }
            rig.tick(50);
        }
        // 最後の頼みは、必ず鳴る。
        rig.play_and_read(&sounds[4]);
        rig.pump(FALL);
        let out = rig.pump(BLOCK);
        prop_assert!(near(out[400], at_level(f64::from(0.4_f32), -12.0)));
    }
}

/// 使うデバイスが増えても、試し聞きは、いま開いている流れで鳴る。
#[test]
fn the_rate_of_the_stream_is_the_rate_of_the_preview() {
    let rig = Rig::new();
    rig.mock.plug(AudioDevice {
        sample_rate: 44_100,
        ..device("mock:cd")
    });
    let to = aoto_ipc::AudioChange {
        device: Some("mock:cd".parse().expect("an id")),
        ..aoto_ipc::AudioChange::default()
    };
    rig.run(&Request::audio_set(to));
    rig.play_and_read(&rig.sound("a.wav", 44_100, &[(4_410, 0.5)]));
    let out = rig.pump(5_000);
    assert!(near(out[4_300], at_level(0.5, -12.0)));
    assert!(out[4_410..].iter().all(|value| *value == 0.0));
}
