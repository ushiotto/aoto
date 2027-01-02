//! 割り当てたつまみ・パッドが、機器のコールバックから、文書と音に届くまで。機器も音声デバイスも、テスト用のもの。

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use aoto_core::{
    Command, Instrument, LaunchQuantize, MapTargetRef, MixParam, ParamId, ParamValue, Project,
    ResumeScope, Session,
};
use aoto_ipc::{Expected, MidiStatus, Request};

use super::audio_control::Controller;
use super::audio_devices::mock::{device, Mock as Devices};
use super::live::Moment;
use super::midi::{mock::Mock, Backend};
use super::preferences::Preferences;
use super::{deck, jobs, AppState};

struct Rig {
    state: AppState,
    devices: Devices,
    midi: Mock,
}

/// ノコギリ波のトラック 1 本 (録音の対象) に、4 拍鳴り続けるクリップ。120 BPM、4 分音符にそろえる。
/// CC 7 が音量、CC 10 がパン、ノート 36 がクリップの起動。
fn session() -> Session {
    let mut session = Session::default();
    let map = |source: &str, target: &str| Command::MappingAdd {
        source: source.parse().expect("source"),
        target: target.parse().expect("target"),
    };
    for command in [
        Command::TempoSet { bpm: 120.0 },
        Command::LaunchSetQuantize {
            quantize: LaunchQuantize::Quarter,
        },
        Command::SceneAdd {
            name: "A".to_owned(),
        },
        Command::TrackAdd {
            name: "Lead".to_owned(),
        },
        Command::tune(1, ParamId::Instrument, Instrument::Saw),
        Command::ClipSet {
            track: 1.into(),
            scene: 1.into(),
            name: "clip".to_owned(),
        },
        Command::NoteAdd {
            track: 1.into(),
            scene: 1.into(),
            pitch: 57,
            start: 0.0,
            length: 4.0,
            velocity: 100,
        },
        Command::TrackSetArm {
            track: 1.into(),
            armed: true,
        },
        map("1/cc/7", "track_mix/1/volume_db"),
        map("1/cc/10", "track_mix/1/pan"),
        map("1/note/36", "clip_launch/1/1"),
    ] {
        session.dispatch(&command).expect("command");
    }
    session
}

impl Rig {
    fn new() -> Self {
        let devices = Devices::with(vec![device("mock:a")]);
        let audio = Controller::new(devices.clone(), Preferences::nowhere(), || 0);
        let state = AppState::starting_from(session(), audio, Err("no journal in this test"));
        state.launch_audio();
        let midi = Mock::with(&["pads"]);
        state
            .midi()
            .connect(Ok(Box::new(midi.clone()) as Box<dyn Backend>));
        Self {
            state,
            devices,
            midi,
        }
    }

    fn ask(&self, request: &Request) -> aoto_ipc::View {
        super::answers::handle(&self.state, request, jobs::From::Cli)
            .expect("request")
            .into_view()
    }

    fn edit(&self, command: Command) {
        self.ask(&Request::dispatch(command));
    }

    fn status(&self) -> MidiStatus {
        self.state.midi().status()
    }

    fn project<T>(&self, read: impl FnOnce(&Project) -> T) -> T {
        read(self.state.app().document().session().project())
    }

    fn sounds(&self) -> bool {
        let heard = self.devices.pump(512).expect("a stream");
        heard.iter().any(|x| *x != 0.0)
    }
}

const PAD: &[u8] = &[0x90, 36, 100];

fn cc(controller: u8, value: u8) -> [u8; 3] {
    [0xB0, controller, value]
}

/// 割り当てたパッドは、弾いた音にはならない。割り当てていない鍵は鳴る。
#[test]
fn a_mapped_pad_acts_and_does_not_also_play() {
    let rig = Rig::new();
    rig.edit(Command::ClipClear {
        track: 1.into(),
        scene: 1.into(),
    });
    rig.midi.play("pads", 1, PAD);
    assert!(!rig.sounds() && !rig.sounds());
    rig.midi.play("pads", 2, &[0x90, 37, 100]);
    assert!(rig.sounds() || rig.sounds());
}

/// 境界の前に押したパッドは、当たるのが境界のあとでも、次のバッファの頭から鳴る。時刻のない依頼 (画面・CLI・`midi-send`) は、
/// 次の境界まで鳴らない。
#[test]
fn a_pad_pressed_before_a_boundary_sounds_at_once_and_a_click_waits() {
    const FRAMES: usize = 4_800;
    let at = |ms: u64| ms * 1_000_000;
    // バッファは 100 ms、出力は 5 ms あと。曲は 1,005 ms に始まり、境界は 500 ms ごと。
    let pump = |rig: &Rig, now: u64| {
        let moment = Moment {
            output: at(now + 5),
            now: at(now),
        };
        rig.devices.pump_at(FRAMES, moment).expect("audio")
    };
    for (pressed, sounds) in [(Some(1_495), true), (Some(1_550), true), (None, false)] {
        let rig = Rig::new();
        rig.edit(Command::TransportStart);
        for now in (1_000..1_600).step_by(100) {
            assert!(pump(&rig, now).iter().all(|x| *x == 0.0));
        }
        match pressed {
            Some(ms) => rig.midi.play("pads", at(ms), PAD),
            None => {
                rig.ask(&Request::midi_send(PAD.to_vec()));
            }
        }
        rig.state.play_deck();
        // 1,605 ms から。境界 (1,505 ms) を 100 ms 過ぎている。
        let next = pump(&rig, 1_600);
        let first = next.iter().position(|x| *x != 0.0);
        assert_eq!(first.is_some_and(|index| index < 8), sounds, "{pressed:?}");
        // 待ったものは、次の境界 (2,005 ms) ちょうどから。
        if !sounds {
            for now in (1_700..2_000).step_by(100) {
                assert!(pump(&rig, now).iter().all(|x| *x == 0.0));
            }
            let first = pump(&rig, 2_000).iter().position(|x| *x != 0.0);
            assert!(first.is_some_and(|index| index < 8));
        }
    }
}

/// `App` が塞がっていても、機器のコールバックは待たず、空いたあとに、最新の値だけが当たる。
#[test]
fn the_callback_never_waits_for_the_app_and_only_the_newest_value_is_applied() {
    let rig = Rig::new();
    let revision = rig.state.app().document().session().revision();
    let app = rig.state.app();
    std::thread::scope(|scope| {
        let flood = scope.spawn(|| {
            for n in 0..20_000u64 {
                let value = u8::try_from(n % 128).expect("7 bit");
                rig.midi.play("pads", n, &cc(7, value));
            }
            rig.midi.play("pads", 20_000, &cc(7, 33));
        });
        flood.join().expect("flood");
    });
    drop(app);
    let done = deck::next(&rig.state, &mut Instant::now());
    assert_eq!(done.len(), 1);
    let session = rig.state.app().document().session().clone();
    assert_eq!(session.revision().get(), revision.get() + 1);
    let mapping = &session.project().mappings[0];
    assert_eq!(mapping.current(session.project()), mapping.value_at(33));
}

/// 覚える。機器がなくても `midi-send` で覚えられ、続けて `show` すれば、もう割り当てがある。画面には、依頼として届く。
#[test]
fn learning_from_the_command_line_adds_a_mapping_before_it_answers() {
    let rig = Rig::new();
    let target: MapTargetRef = "master_volume".parse().expect("target");
    let view = rig.ask(&Request::midi_learn(Some(target)));
    let learning = view.audio.and_then(|audio| audio.midi?.learning);
    assert_eq!(learning, Some(aoto_core::MappedTo::MasterVolume));
    rig.ask(&Request::midi_send(cc(74, 1).to_vec()));
    assert_eq!(rig.status().learning, None);
    let last = rig.project(|project| project.mappings.last().map(|own| own.source.to_string()));
    assert_eq!(last.as_deref(), Some("1/cc/74"));
    let done = rig.state.deck.take_done(&rig.state.seeing);
    assert!(matches!(
        done.as_slice(),
        [(
            _,
            Request::Dispatch {
                command: Command::MappingAdd { .. },
                ..
            }
        )]
    ));

    // 機器から覚えたものは、その入力だけ。やめたら、覚えない。
    rig.ask(&Request::midi_learn(Some(target)));
    rig.midi.play("pads", 1, &cc(75, 1));
    rig.state.play_deck();
    let last = rig.project(|project| project.mappings.last().map(|own| own.source.to_string()));
    assert_eq!(last.as_deref(), Some("1/cc/75/pads"));
    rig.ask(&Request::midi_learn(Some(target)));
    rig.ask(&Request::midi_learn(None));
    rig.midi.play("pads", 1, &cc(76, 1));
    rig.state.play_deck();
    assert_eq!(rig.project(|project| project.mappings.len()), 5);
}

/// 画面が待ち始めたあとに CLI が別の先を待ち始めたら、画面が (自分の番号で) やめても、CLI の待ちは続く。
#[test]
fn stopping_ones_own_learning_never_stops_what_another_client_started() {
    let rig = Rig::new();
    let learn = |target: Option<&str>, only| {
        rig.ask(&Request::MidiLearn {
            target: target.map(|target| target.parse().expect("target")),
            only,
            expected: aoto_ipc::Expected::NOTHING,
        });
        rig.status()
    };
    let screen = learn(Some("track_mix/1/pan"), None).learns;
    let other = learn(Some("master_volume"), None);
    assert_ne!(screen, other.learns);
    let after = learn(None, Some(screen));
    assert_eq!(after.learning, Some(aoto_core::MappedTo::MasterVolume));
    // 差し替えるのも、自分のものだけ。
    let after = learn(Some("play_stop"), Some(screen));
    assert_eq!(after.learning, Some(aoto_core::MappedTo::MasterVolume));
    assert_eq!(learn(None, Some(other.learns)).learning, None);
    // もう終わった待ちの番号では、何も始まらない。
    assert_eq!(learn(Some("play_stop"), Some(other.learns)).learning, None);
}

/// 番号 `index` (1 始まり) のトラックを足して、それぞれに `target` を割り当てる。どれも、同じパッド (ノート 50)。
fn pad_with(rig: &Rig, targets: usize, target: impl Fn(usize) -> String) {
    for index in 1..=targets {
        if index > 1 {
            rig.edit(Command::TrackAdd {
                name: format!("T{index}"),
            });
        }
        rig.edit(Command::MappingAdd {
            source: "1/note/50".parse().expect("source"),
            target: target(index).parse().expect("target"),
        });
    }
}

/// 1 度押して動く編集がいくつもあれば、依頼も、Undo も、画面への知らせも 1 つ。
#[test]
fn one_press_on_many_switches_is_one_request_and_one_undo_step() {
    let rig = Rig::new();
    pad_with(&rig, 16, |track| format!("track_mute/{track}"));
    let before = rig.state.app().document().session().undo_depth();
    rig.midi.play("pads", 1, &[0x90, 50, 100]);
    rig.state.play_deck();
    assert_eq!(rig.state.deck.take_done(&rig.state.seeing).len(), 1);
    assert!(rig.project(|project| project.tracks.iter().all(|track| track.strip.muted)));
    assert_eq!(
        rig.state.app().document().session().undo_depth(),
        before + 1
    );
    rig.edit(Command::Undo);
    assert!(rig.project(|project| project.tracks.iter().all(|track| !track.strip.muted)));
}

/// どれだけ押しても、画面への知らせは決まった数までしかたまらず、知らせたら続きが当たる。1 つも失われない。
#[test]
fn waiting_notices_are_bounded_and_nothing_is_lost() {
    let rig = Rig::new();
    pad_with(&rig, 16, |track| format!("track_stop/{track}"));
    for at in 0..40 {
        rig.midi.play("pads", at, &[0x90, 50, 100]);
    }
    let (mut last, mut applied, mut rounds) = (Instant::now(), 0, 0);
    while applied < 40 * 16 {
        let done = deck::next(&rig.state, &mut last);
        assert!(done.len() < deck::MAX_NOTICES + deck::STEPS_AT_ONCE);
        applied += done.len();
        rounds += 1;
        assert!(rounds < 1_000);
    }
    assert_eq!(applied, 40 * 16);
    assert_eq!(rig.status().missed, 0);
}

/// 列がいっぱいのあいだの、ほかの依頼の待ち時間: 256 回押し、1 回に 16 の先。計測の値は PR に載せる (`--release --nocapture`)。
#[test]
fn requests_get_in_between_the_portions_of_a_full_queue() {
    for (name, target) in [("mute", "track_mute"), ("stop", "track_stop")] {
        let rig = Rig::new();
        pad_with(&rig, 16, |track| format!("{target}/{track}"));
        let (over, mut waits) = (AtomicBool::new(false), Vec::new());
        let started = Instant::now();
        // 錠を持っているあいだにためてから、当て始める。
        let app = rig.state.app();
        for at in 0..256 {
            rig.midi.play("pads", at, &[0x90, 50, 100]);
        }
        drop(app);
        let expected = if name == "mute" { 256 } else { 256 * 16 };
        std::thread::scope(|scope| {
            let hands = scope.spawn(|| {
                let (mut last, mut applied) = (Instant::now(), 0);
                while applied < expected {
                    applied += deck::next(&rig.state, &mut last).len();
                }
                over.store(true, Ordering::Relaxed);
            });
            while !over.load(Ordering::Relaxed) {
                let asked = Instant::now();
                drop(rig.state.app());
                waits.push(asked.elapsed());
                std::thread::sleep(Duration::from_micros(300));
            }
            hands.join().expect("hands");
        });
        waits.sort();
        println!(
            "{name}: {expected} requests in {:?}; {} waits for the app: median {:?}, worst {:?}",
            started.elapsed(),
            waits.len(),
            waits[waits.len() / 2],
            waits[waits.len() - 1]
        );
        // 1 度に持つのは、当てる数で決まる: 全部が終わるまで待たされることはない。
        assert!(waits.len() > 20, "{}", waits.len());
        assert_eq!(rig.status().missed, 0);
    }
}

/// 同じバッファのあいだに 2 度たたいても、2 度とも当たる。止まっている曲でも、そろえない設定でも。
#[test]
fn a_double_hit_within_one_buffer_acts_twice_even_when_stopped_or_unquantized() {
    for quantize in [LaunchQuantize::Quarter, LaunchQuantize::None] {
        let rig = Rig::new();
        rig.edit(Command::LaunchSetQuantize { quantize });
        rig.edit(Command::MappingAdd {
            source: "1/note/51".parse().expect("source"),
            target: "track_stop/1".parse().expect("target"),
        });
        // 止まっている曲で、起動と停止を続けて: 最後の停止が残る。
        rig.midi.play("pads", 1, PAD);
        rig.midi.play("pads", 2, &[0x90, 51, 100]);
        rig.state.play_deck();
        assert_eq!(rig.state.deck.take_done(&rig.state.seeing).len(), 2);
        assert!(!rig.sounds() && !rig.sounds());
        // 起動を 2 度: すぐに鳴る。
        rig.midi.play("pads", 3, PAD);
        rig.midi.play("pads", 4, PAD);
        rig.state.play_deck();
        assert_eq!(rig.state.deck.take_done(&rig.state.seeing).len(), 2);
        // 曲は動いている: そろえるなら、次の 4 分音符 (24,000 フレーム) まで待つ。
        assert!((0..50).any(|_| rig.sounds()), "{quantize:?}");
    }
}

/// 拾い上げを待っていることは、状態に出て、番号が進む。
#[test]
fn a_knob_that_waits_to_be_caught_is_shown() {
    let rig = Rig::new();
    let before = rig.status();
    rig.midi.play("pads", 1, &cc(10, 127));
    rig.state.play_deck();
    let after = rig.status();
    let pan = rig.project(|project| project.mappings[1].id);
    assert_eq!((before.waiting, after.waiting), (vec![], vec![pan]));
    assert!(after.serial > before.serial);
}

/// CC があふれるように届いているあいだの、ほかの依頼の待ち時間。計測の値は PR に載せる (`--nocapture`)。
#[test]
fn requests_are_answered_during_a_flood_of_control_changes() {
    let rig = Rig::new();
    let over = AtomicBool::new(false);
    let mut waits = Vec::new();
    let (mut messages, mut applied, mut took) = (0u64, 0, Duration::ZERO);
    std::thread::scope(|scope| {
        let flood = scope.spawn(|| {
            let mut sent = 0u64;
            while !over.load(Ordering::Relaxed) {
                let value = u8::try_from(sent / 2 % 128).expect("7 bit");
                let controller = if sent.is_multiple_of(2) { 7 } else { 10 };
                rig.midi.play("pads", sent, &cc(controller, value));
                sent += 1;
            }
            // 待っている当てる側を、最後にもう 1 度起こす。
            rig.midi.play("pads", sent, &cc(7, 1));
            sent
        });
        let hands = scope.spawn(|| {
            let (mut last, mut applied) = (Instant::now(), 0);
            while !over.load(Ordering::Relaxed) {
                applied += deck::next(&rig.state, &mut last).len();
            }
            applied
        });
        let started = Instant::now();
        while started.elapsed() < Duration::from_millis(1_500) {
            let asked = Instant::now();
            let volume_db = if waits.len() % 2 == 0 { -3.0 } else { -6.0 };
            rig.edit(Command::MasterSetVolume { volume_db });
            waits.push(asked.elapsed());
            std::thread::sleep(Duration::from_millis(5));
        }
        over.store(true, Ordering::Relaxed);
        messages = flood.join().expect("flood");
        applied = hands.join().expect("hands");
        took = started.elapsed();
    });
    waits.sort();
    let (middle, worst) = (waits[waits.len() / 2], waits[waits.len() - 1]);
    println!(
        "{messages} messages, {applied} requests applied, {} edits: median {middle:?}, worst {worst:?}",
        waits.len()
    );
    // 当てたのは、1 コマに 1 度まで。遅い機械では 1.5 秒で終わらないので、かかった時間から数える。
    let most = took.as_millis() / 16 + 3;
    assert!(applied > 10 && applied as u128 <= most, "{applied} {most}");
    assert!(middle < Duration::from_millis(50), "{middle:?}");
    assert_eq!(rig.status().missed, 0);
}

/// 線が無音にしている音量を、割り当てたつまみで取る。つかむのは、しまってある値ではなく、線の値 (鳴っている値) のところ: 取るところで音は
/// 跳ばず、そこから上げれば、つまみの値で鳴る。線に戻せば、また線のとおりで、つまみは、線の値をもう 1 度通るまで離れている。上書きは、答えの
/// `playhead` に出て、文書には残らず、別の文書には持ち越さない。
#[test]
fn a_mapped_knob_overrides_the_envelope_that_drives_it() {
    let rig = Rig::new();
    let peak = |blocks: usize| {
        let heard = (0..blocks).flat_map(|_| rig.devices.pump(512).expect("a stream"));
        heard.fold(0.0f32, |peak, x| peak.max(x.abs()))
    };
    let show = || rig.ask(&Request::Show);
    rig.edit(Command::EnvelopeSet {
        track: 1.into(),
        scene: 1.into(),
        target: "track_mix/volume_db".parse().expect("target"),
        points: vec!["0:-70".parse().expect("point")],
    });
    rig.edit(Command::ClipLaunch {
        track: 1.into(),
        scene: 1.into(),
    });
    peak(4);
    assert!(peak(4) < 1e-3);
    assert_eq!(show().playhead.overrides, []);

    let turn = |at: u64, value: u8| {
        rig.midi.play("pads", at, &cc(7, value));
        rig.state.play_deck();
        show().playhead.overrides.len()
    };
    // しまってある値を通っても、線の値まで下りていなければ、取らない。
    assert_eq!([turn(1, 127), turn(2, 100), turn(3, 40)], [0, 0, 0]);
    peak(4);
    assert!(peak(4) < 1e-3);
    // 線の値 (つまみの端) に届いたら、取る。音は、まだ変わらない。
    assert_eq!(turn(4, 0), 1);
    peak(4);
    assert!(peak(4) < 1e-3);
    assert_eq!(turn(5, 100), 1);
    let overridden = show();
    peak(4);
    assert!(peak(4) > 0.01);

    let revision = overridden.revision;
    let resumed = rig.ask(&Request::dispatch(Command::EnvelopeResume {
        scope: ResumeScope::All,
    }));
    assert_eq!(resumed.playhead.overrides, []);
    assert_eq!(resumed.revision, revision);
    peak(4);
    assert!(peak(4) < 1e-3);

    assert_eq!([turn(6, 90), turn(7, 0)], [0, 1]);
    let expected = aoto_ipc::Expected::NOTHING;
    let fresh = rig.ask(&Request::New { expected });
    assert_eq!(fresh.playhead.overrides, []);
}

/// もう書いてある値をそのまま書いても、手: 値は変わらないが、計画は届いて、つまみの値で鳴る。戻すだけの依頼も、すぐに届く。
/// どちらの答えの `playhead` にも、そのときの上書きが出る (画面にも CLI にも、同じ表示が届く)。
#[test]
fn a_hand_that_writes_the_stored_value_is_heard_and_so_is_the_way_back() {
    let rig = Rig::new();
    let peak = || {
        let heard = (0..8).flat_map(|_| rig.devices.pump(512).expect("a stream"));
        let last = heard.skip(4 * 512);
        last.fold(0.0f32, |peak, x| peak.max(x.abs()))
    };
    rig.edit(Command::EnvelopeSet {
        track: 1.into(),
        scene: 1.into(),
        target: "track_mix/volume_db".parse().expect("target"),
        points: vec!["0:-70".parse().expect("point")],
    });
    rig.edit(Command::ClipLaunch {
        track: 1.into(),
        scene: 1.into(),
    });
    assert!(peak() < 1e-3);
    let before = rig.ask(&Request::Show);
    let same = rig.ask(&Request::dispatch(Command::TrackSetMix {
        track: 1.into(),
        param: MixParam::VolumeDb,
        value: before.project.tracks[0].strip.volume_db,
    }));
    assert_eq!(same.project, before.project);
    assert_eq!(same.playhead.overrides.len(), 1);
    assert!(peak() > 0.01);
    let back = rig.ask(&Request::dispatch(Command::EnvelopeResume {
        scope: ResumeScope::All,
    }));
    assert_eq!(back.playhead.overrides, []);
    assert!(peak() < 1e-3);
}

/// 画面に届いた JSON の、はじめのクリップの番号。
fn number_in(told: &impl serde::Serialize) -> serde_json::Value {
    let told = serde_json::to_value(told).expect("json");
    let number = told["project"]["tracks"][0]["clips"]["list"][0]["changed_at"].clone();
    assert!(number.is_number(), "{told}");
    number
}

/// 画面が、はじめのクリップを開く。
fn open_first(rig: &Rig) -> super::answers::Given {
    let request = Request::ClipDetail {
        track: 1.into(),
        scene: 1.into(),
    };
    super::answers::give(&rig.state, &request, None).expect("read")
}

/// 割り当てたつまみの知らせの番号も、続けて読む表示と同じ。つまみは、クリップを変えない。
#[test]
fn the_notice_of_a_mapped_dial_numbers_the_clips_like_the_answer_to_a_read() {
    let rig = Rig::new();
    let opened = number_in(&open_first(&rig));
    for value in [0, 127] {
        rig.midi.play("pads", 1, &cc(7, value));
        for (view, _) in deck::next(&rig.state, &mut Instant::now()) {
            assert_eq!(number_in(&rig.state.for_window(view)), opened);
        }
        assert_eq!(number_in(&open_first(&rig)), opened);
    }
}

/// つまみの動きを書いた線の知らせには、変わったクリップの新しい番号と中身が付く。
#[test]
fn the_notice_of_a_written_line_carries_the_new_content() {
    let rig = Rig::new();
    let opened = number_in(&open_first(&rig));
    rig.edit(Command::EnvelopeArm { armed: true });
    rig.ask(&Request::midi_send(PAD.to_vec()));
    let pump = |turns: usize| {
        for _ in 0..turns {
            rig.devices.pump(480).expect("a stream");
            std::thread::sleep(Duration::from_millis(10));
        }
    };
    pump(10);
    for value in [20, 60, 100] {
        rig.ask(&Request::midi_send(cc(10, value).to_vec()));
        pump(5);
    }
    rig.edit(Command::TransportStop);
    drop(rig.state.deck.take_done(&rig.state.seeing));
    let (written, _) = rig.state.tend_writing();
    let (view, _) = written.into_iter().last().expect("a written line");
    let told = serde_json::to_value(rig.state.for_window(view)).expect("json");
    assert!(number_in(&told).as_u64() > opened.as_u64());
    assert!(told["project"]["open"]["envelopes"][0]["points"].is_array());
    // 続けて読んでも、同じ番号。
    assert_eq!(number_in(&open_first(&rig)), number_in(&told));
}

/// つまみの動きを書いているところ。パンのつまみは 80 まで当たっていて、その先はまだ。
fn writing() -> Rig {
    let rig = Rig::new();
    rig.edit(Command::EnvelopeArm { armed: true });
    rig.ask(&Request::midi_send(PAD.to_vec()));
    pump(&rig, 10);
    for value in [40, 80] {
        // 同じ入力から: 別の入力のつまみは、つかむところから始まる。
        rig.midi.play("pads", 1, &cc(10, value));
        rig.state.play_deck();
        pump(&rig, 5);
    }
    drop(rig.state.deck.take_done(&rig.state.seeing));
    rig
}

/// 10 ミリ秒のブロックを `blocks` 個、同じだけの時間をかけて鳴らす。
fn pump(rig: &Rig, blocks: usize) {
    for _ in 0..blocks {
        rig.devices.pump(480).expect("a stream");
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// 当てるのを待っているもの。
fn waiting(rig: &Rig) -> usize {
    rig.state.deck.with(|surface| surface.len())
}

/// 書かれたパンの線の、いちばん大きい値を、つまみの位置で。
fn written_up_to(rig: &Rig) -> Option<f64> {
    rig.project(|project| {
        let clip = project.tracks[0].clips[0].as_ref().expect("a clip");
        let values = clip.envelopes.iter().flat_map(|own| own.points.iter());
        let values = values.filter_map(|point| match point.value {
            ParamValue::Number(value) => Some(f64::midpoint(f64::from(value), 1.0) * 127.0),
            _ => None,
        });
        values.reduce(f64::max).map(f64::round)
    })
}

fn stop(expected: Expected) -> Request {
    Request::Dispatch {
        command: Command::TransportStop,
        expected,
        gesture: None,
    }
}

/// 見ていた文書と revision。画面の依頼には、いつも付く。
fn seen(rig: &Rig) -> Expected {
    let shown = rig.ask(&Request::Show);
    Expected {
        document: Some(shown.document),
        revision: Some(shown.revision),
    }
}

/// 止める前に届いていた動きは、当てるのを待っていても、線に入る。前提は、当てる前のもの。画面には、起きた順に届く。
#[test]
fn a_move_that_waits_when_the_song_stops_is_written() {
    for bound in [false, true] {
        let rig = writing();
        rig.midi.play("pads", 1, &cc(10, 120));
        pump(&rig, 3);
        assert_eq!(waiting(&rig), 1);
        let expected = if bound { seen(&rig) } else { Expected::NOTHING };
        let answer = super::answers::handle(&rig.state, &stop(expected), jobs::From::Window);
        let answer = answer.expect("stop").into_view();
        assert_eq!(waiting(&rig), 0);
        assert_eq!(written_up_to(&rig), Some(120.0), "{bound}");
        let writing = answer.playhead.writing;
        assert!(writing.is_none_or(|own| own.refused.is_empty()), "{bound}");
        let done = rig.state.deck.take_done(&rig.state.seeing);
        let [(moved, Request::Touch { .. })] = &done[..] else {
            panic!("one move is told, not {}", done.len());
        };
        assert!(moved.sequence < answer.sequence);
    }
}

/// 古い前提の依頼は断る。待っている動きはそのまま残り、いつもの道で 1 度だけ当たる。
#[test]
fn a_stale_stop_is_refused_and_leaves_the_moves_waiting() {
    let rig = writing();
    let old = seen(&rig);
    rig.edit(Command::TempoSet { bpm: 121.0 });
    rig.midi.play("pads", 1, &cc(10, 120));
    let before = rig.ask(&Request::Show);
    let error = super::answers::handle(&rig.state, &stop(old), jobs::From::Window);
    assert!(error.expect_err("stale").is_stale());
    let after = rig.ask(&Request::Show);
    assert_eq!(
        (after.sequence, after.project),
        (before.sequence, before.project)
    );
    assert_eq!(waiting(&rig), 1);
    rig.state.play_deck();
    assert_eq!(waiting(&rig), 0);
    assert_eq!(rig.state.deck.take_done(&rig.state.seeing).len(), 1);
}

/// 押したことは、止める依頼に追い越されるだけで、あとの動きに追い越されない。
#[test]
fn a_stop_applies_only_the_moves_before_the_first_press() {
    let rig = writing();
    rig.midi.play("pads", 1, &cc(10, 100));
    rig.midi.play("pads", 2, PAD);
    rig.midi.play("pads", 3, &cc(10, 120));
    pump(&rig, 3);
    assert_eq!(waiting(&rig), 3);
    let expected = seen(&rig);
    super::answers::handle(&rig.state, &stop(expected), jobs::From::Window).expect("stop");
    assert_eq!(waiting(&rig), 2);
    assert_eq!(written_up_to(&rig), Some(100.0));
    assert_eq!(rig.state.deck.take_done(&rig.state.seeing).len(), 1);
    rig.state.play_deck();
    let done = rig.state.deck.take_done(&rig.state.seeing);
    let launched = |request: &Request| {
        matches!(
            request,
            Request::Dispatch {
                command: Command::ClipLaunch { .. },
                ..
            }
        )
    };
    let order: Vec<bool> = done.iter().map(|(_, request)| launched(request)).collect();
    assert_eq!(order, [true, false]);
}

/// 書いていなければ、いままでどおり: 止める依頼は、待っている動きに触らない。
#[test]
fn a_stop_leaves_the_moves_alone_when_nothing_is_written() {
    let rig = Rig::new();
    rig.midi.play("pads", 1, &cc(10, 120));
    let expected = seen(&rig);
    super::answers::handle(&rig.state, &stop(expected), jobs::From::Window).expect("stop");
    assert_eq!(waiting(&rig), 1);
}
