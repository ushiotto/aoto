//! マクロを回した動きは、その先を 1 つずつ、同じだけ手で回したのと、同じ線を書き、同じ音を出す。

use aoto_core::{Host, HostRef, Macro, MacroRef, ParamId};
use proptest::strategy::ValueTree;
use proptest::test_runner::TestRunner;

use super::rig::*;

const TRACK: HostRef = Host::Track(Ref::Position(1));

fn own(at: usize) -> MacroRef {
    MacroRef::Within {
        rack: 1.into(),
        r#macro: at.into(),
    }
}

/// トラック 1 のエフェクトをラックにし、マクロに先 `aims` (範囲つき) を付けて、書きながら鳴らしているところ。
fn stage(aims: &[(usize, ParamId, f32, f32)]) -> Rig {
    let mut rig = Rig::new(4.0);
    rig.run(Command::RackGroup {
        track: TRACK,
        first: 2.into(),
        last: 5.into(),
    });
    rig.run(Command::MacroAdd {
        track: TRACK,
        rack: 1.into(),
        name: None,
    });
    for (device, param, from, to) in aims {
        rig.run(Command::MacroMap {
            track: TRACK,
            r#macro: own(1),
            device: (*device).into(),
            param: *param,
            from: Some(*from),
            to: Some(*to),
        });
    }
    // 値を、位置のところに合わせておく: どちらの手も、同じところから始まる。
    rig.run(Command::MacroSet {
        track: TRACK,
        r#macro: own(1),
        value: 0.5,
    });
    rig.run(Command::EnvelopeArm { armed: true });
    rig.run(Command::ClipLaunch {
        track: 1.into(),
        scene: 1.into(),
    });
    rig.play(20);
    rig
}

fn turned(project: &Project) -> &Macro {
    &project.tracks[0].racks[0].macros[0]
}

/// マクロの位置を忘れたもの。
fn sounding(mut project: Project) -> String {
    project.tracks[0].racks[0].macros[0].value = 0.0;
    serde_json::to_string(&project).expect("json")
}

/// 先を手で回すときの、マクロの 1 回の動きと同じ依頼。
fn by_hand(own: &Macro, last: f32, moves: &[(u64, f32)]) -> (Vec<Command>, Vec<HandMove>) {
    let commands = own.targets.iter().map(|target| Command::DeviceSetParam {
        track: TRACK,
        device: Ref::Id { id: target.device },
        param: target.param,
        value: ParamValue::Number(target.at(last)),
    });
    let each = (1..).zip(&own.targets).flat_map(|(command, target)| {
        moves.iter().map(move |(at, share)| HandMove {
            command,
            at: *at,
            value: ParamValue::Number(target.at(*share)),
        })
    });
    (commands.collect(), each.collect())
}

fn touch(rig: &mut Rig, grip: HandGrip, (commands, moves): (Vec<Command>, Vec<HandMove>)) {
    let touch = Request::Touch {
        gesture: "a".into(),
        grip,
        commands,
        moves,
        expected: Expected::NOTHING,
    };
    let done = rig.app.execute(&touch);
    assert!(done.is_ok(), "{:?}", done.err());
}

#[test]
fn a_macro_writes_the_lines_and_the_sound_of_its_targets_turned_by_hand() {
    let all = [
        (2, ParamId::DriveDb, 24.0, 0.0),
        (4, ParamId::CutoffHz, 200.0, 8_000.0),
        (4, ParamId::Resonance, 0.0, 0.5),
        (5, ParamId::GainDb, 0.0, -12.0),
    ];
    // 回す前に鳴らす長さと、そのあいだの動き (0 から 1)。
    let sweeps = prop::collection::vec(
        (30u64..260, prop::collection::vec(0.0f32..=1.0, 1..4)),
        1..6,
    );
    let mut runner = TestRunner::deterministic();
    let mut written = [0; 5];
    for round in 0..40 {
        let count = round % (all.len() + 1);
        let sweeps = sweeps.new_tree(&mut runner).expect("sweeps").current();
        let [mut knob, mut hand] = [0, 1].map(|_| stage(&all[..count]));
        let before = knob.project();
        let depth = knob.app.document().session().undo_depth();
        let targets = turned(&before).clone();
        assert_eq!(sounding(before.clone()), sounding(hand.project()));
        for (wait, shares) in &sweeps {
            for rig in [&mut knob, &mut hand] {
                rig.play(*wait);
            }
            let now = knob.now();
            assert_eq!(now, hand.now());
            let count = shares.len() as u64;
            let moves = (0..)
                .zip(shares)
                .map(|(at, own)| (now - (count - 1 - at) * 8, *own));
            let moves: Vec<_> = moves.collect();
            let last = *shares.last().expect("a move");
            let set = Command::MacroSet {
                track: TRACK,
                r#macro: own(1),
                value: last,
            };
            let shares = moves.iter().map(|(at, value)| HandMove {
                command: 1,
                at: *at,
                value: ParamValue::Number(*value),
            });
            touch(&mut knob, HandGrip::Held, (vec![set], shares.collect()));
            if !targets.targets.is_empty() {
                touch(&mut hand, HandGrip::Held, by_hand(&targets, last, &moves));
            }
        }
        for rig in [&mut knob, &mut hand] {
            rig.play(50);
            let at = rig.now();
            touch(rig, HandGrip::Released { at }, (Vec::new(), Vec::new()));
            rig.play(200);
            assert_eq!(rig.refused(), None);
        }
        let lines = knob.lines();
        assert_eq!(lines.len(), count, "{sweeps:?}");
        assert_eq!(sounding(knob.project()), sounding(hand.project()));
        // 書いた線を、もう 1 周。
        for _ in 0..60 {
            for rig in [&mut knob, &mut hand] {
                rig.play(BLOCK_MS);
            }
            let [own, other] = [&knob, &hand].map(|rig| {
                let stage = rig.deck.0.lock().expect("stage");
                stage
                    .out
                    .iter()
                    .map(|own| own.to_bits())
                    .collect::<Vec<_>>()
            });
            assert_eq!(own, other);
        }
        let stage = knob.deck.0.lock().expect("stage");
        assert!(stage
            .out
            .iter()
            .rev()
            .take(48_000)
            .any(|own| own.abs() > 0.01));
        drop(stage);
        written[count] += 1;
        // 1 度触ったことは、先がいくつでも 1 段: 値も、位置も、線も、触る前に戻る。
        let after = knob.project();
        assert_eq!(knob.app.document().session().undo_depth(), depth + 1);
        knob.run(Command::Undo);
        assert_eq!(knob.project(), before);
        knob.run(Command::Redo);
        assert_eq!(knob.project(), after);
    }
    assert_eq!(written, [8; 5]);
}

/// マスターのマクロは、値だけが動く。線は書かないと、わけを言う。
#[test]
fn a_macro_of_the_master_turns_and_says_that_it_writes_nothing() {
    let mut rig = Rig::new(4.0);
    rig.run(Command::DeviceInsert {
        track: Host::Master,
        position: 1,
        kind: aoto_core::DeviceKind::Gain,
        chain: None,
    });
    rig.run(Command::RackGroup {
        track: Host::Master,
        first: 1.into(),
        last: 1.into(),
    });
    rig.run(Command::MacroAdd {
        track: Host::Master,
        rack: 1.into(),
        name: None,
    });
    rig.run(Command::MacroMap {
        track: Host::Master,
        r#macro: own(1),
        device: 1.into(),
        param: ParamId::GainDb,
        from: Some(-12.0),
        to: Some(0.0),
    });
    rig.run(Command::EnvelopeArm { armed: true });
    rig.run(Command::ClipLaunch {
        track: 1.into(),
        scene: 1.into(),
    });
    rig.play(100);
    rig.run(Command::MacroSet {
        track: Host::Master,
        r#macro: own(1),
        value: 0.5,
    });
    assert_eq!(rig.refused(), Some(WriteRefusalReason::Master));
    let master = rig.project().master;
    let value = master.devices[0].settings.get(ParamId::GainDb);
    assert_eq!(value, Some(ParamValue::Number(-6.0)));
    assert_eq!(rig.lines(), []);
}

/// 先のないマクロも、マスターのマクロも、位置の外の動きは、先のあるマクロと同じく断る。断られた依頼は、何も変えない。
#[test]
fn a_move_outside_the_macro_is_refused_whatever_it_turns() {
    let aim = (2, ParamId::DriveDb, 0.0, 24.0);
    for (track, aims) in [(TRACK, vec![aim]), (TRACK, vec![]), (Host::Master, vec![])] {
        let mut rig = stage(&aims);
        if track == Host::Master {
            for command in [
                Command::DeviceInsert {
                    track,
                    position: 1,
                    kind: aoto_core::DeviceKind::Gain,
                    chain: None,
                },
                Command::RackGroup {
                    track,
                    first: 1.into(),
                    last: 1.into(),
                },
                Command::MacroAdd {
                    track,
                    rack: 1.into(),
                    name: None,
                },
            ] {
                rig.run(command);
            }
        }
        let at = rig.now();
        let before = rig.project();
        let mut attempt = |share: ParamValue| {
            let touch = Request::Touch {
                gesture: "a".into(),
                grip: HandGrip::Held,
                commands: vec![Command::MacroSet {
                    track,
                    r#macro: own(1),
                    value: 1.0,
                }],
                moves: vec![HandMove {
                    command: 1,
                    at,
                    value: share,
                }],
                expected: Expected::NOTHING,
            };
            let done = rig.app.execute(&touch).map(drop);
            (done.map_err(|own| own.to_string()), rig.project())
        };
        for share in [1.5, -0.1, f32::NAN] {
            let (done, after) = attempt(ParamValue::Number(share));
            let error = done.expect_err("refused");
            assert!(error.contains("a macro goes from 0 to 1"), "{error}");
            assert_eq!(after, before);
        }
        let (done, after) = attempt(ParamValue::Number(1.0));
        assert_eq!(done, Ok(()));
        assert_ne!(after, before);
    }
}

/// 線を書けたのが、先の片方だけのとき。線の段の Undo は、その先の値と一緒に、マクロの位置も戻す。書けなかった先は、回したままで、
/// もう 1 度の Undo で戻る。
#[test]
fn a_line_of_one_target_takes_the_macro_back_and_leaves_the_other_target() {
    let mut rig = stage(&[
        (2, ParamId::DriveDb, 0.0, 24.0),
        (4, ParamId::Resonance, 0.0, 0.5),
    ]);
    rig.fill_envelopes(1);
    let before = rig.project();
    let targets = turned(&before).targets.clone();
    let value = |project: &Project, target: &aoto_core::MacroTarget| {
        let mut devices = project.tracks[0].devices.iter();
        let device = devices.find(|own| own.id == target.device).expect("device");
        device.settings.get(target.param)
    };
    let lines = rig.lines().len();
    let depth = rig.app.document().session().undo_depth();
    rig.play(100);
    let moves = [HandMove {
        command: 1,
        at: rig.now(),
        value: ParamValue::Number(1.0),
    }];
    let set = Command::MacroSet {
        track: TRACK,
        r#macro: own(1),
        value: 1.0,
    };
    touch(&mut rig, HandGrip::Held, (vec![set], moves.to_vec()));
    rig.play(100);
    let at = rig.now();
    touch(
        &mut rig,
        HandGrip::Released { at },
        (Vec::new(), Vec::new()),
    );
    let after = rig.project();
    assert_eq!(rig.lines().len(), lines + 1);
    let reasons: Vec<_> = rig.refusals().iter().map(|own| own.0).collect();
    assert_eq!(reasons, [WriteRefusalReason::TooManyEnvelopes]);
    assert_eq!(rig.app.document().session().undo_depth(), depth + 2);

    rig.run(Command::Undo);
    let halfway = rig.project();
    assert_eq!(rig.lines().len(), lines);
    assert_eq!(turned(&halfway).value.to_bits(), 0.5f32.to_bits());
    let back = |target: &&aoto_core::MacroTarget| value(&halfway, target) == value(&before, target);
    let kept = |target: &&aoto_core::MacroTarget| value(&halfway, target) == value(&after, target);
    assert_eq!(targets.iter().filter(back).count(), 1);
    assert_eq!(targets.iter().filter(kept).count(), 1);
    rig.run(Command::Undo);
    assert_eq!(rig.project(), before);
    rig.run(Command::Redo);
    assert_eq!(rig.project(), halfway);
    rig.run(Command::Redo);
    assert_eq!(rig.project(), after);
}

/// マクロ (先は Drive と Cutoff) につまみ 20 を、その先の Drive につまみ 21 を割り当てて、書きながら鳴らしているところ。
fn two_controls() -> Rig {
    let mut rig = stage(&[
        (2, ParamId::DriveDb, 0.0, 24.0),
        (4, ParamId::CutoffHz, 200.0, 8_000.0),
    ]);
    for (source, target) in [
        ("1/cc/20", "macro/1/1.1"),
        ("1/cc/21", "device_param/1/2/drive_db"),
    ] {
        rig.run(Command::MappingAdd {
            source: source.parse().expect("source"),
            target: target.parse().expect("target"),
        });
    }
    rig
}

/// どちらのつまみも、いまの値を通り過ぎて、つかむ。
fn catch_both(midi: &mut Midi, rig: &mut Rig) {
    for controller in [20, 21] {
        midi.turn(rig, controller, 0);
        midi.turn(rig, controller, 127);
    }
}

/// マクロの先の、いまの値。
fn at_targets(project: &Project) -> Vec<ParamValue> {
    let value = |own: &aoto_core::MacroTarget| {
        let mut devices = project.tracks[0].devices.iter();
        let device = devices.find(|device| device.id == own.device);
        let found = device.and_then(|device| device.settings.get(own.param));
        found.expect("a value")
    };
    turned(project).targets.iter().map(value).collect()
}

fn lines_of(project: &Project) -> Vec<Automated> {
    let targets = turned(project).targets.iter();
    let line = |own: &aoto_core::MacroTarget| Automated::DeviceParam {
        device: own.device,
        param: own.param,
    };
    targets.map(line).collect()
}

/// 書きながら、マクロと、その先の 1 つを、別々のつまみで一緒に回す。どの瞬間も、2 つが取り合う値は、あとに動いたほうのもので、書いた線は、
/// そのとき聞こえていた値のとおり。どちらの動きも断られず、触ったことの全部が、Undo 1 回で戻る。
#[test]
fn a_macro_and_its_target_turned_by_two_controls_are_written_as_heard() {
    let pairs = prop::collection::vec((any::<bool>(), 0u8..128, 0u8..128, 0u64..2), 4..12);
    let mut runner = TestRunner::deterministic();
    let mut lasts = [0; 2];
    for round in 0..60 {
        let pairs = pairs.new_tree(&mut runner).expect("pairs").current();
        let mut rig = two_controls();
        let (before, lines) = (rig.project(), lines_of(&rig.project()));
        let targets = turned(&before).targets.clone();
        let depth = rig.app.document().session().undo_depth();
        let mut midi = Midi::default();
        catch_both(&mut midi, &mut rig);
        midi.apply(&mut rig);
        let mut heard = Vec::new();
        for (macro_last, on_macro, on_target, wait) in pairs {
            let mut order = [(20, on_macro), (21, on_target)];
            if macro_last {
                order.reverse();
            }
            for (controller, value) in order {
                rig.play(wait * BLOCK_MS);
                midi.turn(&mut rig, controller, value);
            }
            midi.apply(&mut rig);
            assert_eq!(rig.refused(), None, "{round}");
            let now = rig.project();
            let share = |own: usize, value| now.mappings[own].value_at(value).expect("value");
            let position = share(0, on_macro).number().expect("a position");
            assert_eq!(turned(&now).value.to_bits(), position.to_bits(), "{round}");
            let by_macro = |at: usize| ParamValue::Number(targets[at].at(position));
            let drive = [share(1, on_target), by_macro(0)][usize::from(macro_last)];
            let values = at_targets(&now);
            assert_eq!(values, [drive, by_macro(1)], "{round}");
            lasts[usize::from(macro_last)] += 1;
            // 次の動きまで、この値が鳴る。
            rig.play(50);
            heard.push((rig.sounded().expect("playing").elapsed, values));
            rig.play(50);
        }
        rig.play(LATE_MS + LET_GO_MS + 200);
        assert_eq!(rig.refused(), None, "{round}");
        let written: Vec<_> = rig.lines().into_iter().map(|(_, target)| target).collect();
        assert_eq!(written.len(), 2, "{round}: {written:?}");
        for (beat, values) in &heard {
            for (line, value) in lines.iter().zip(values) {
                let value = f64::from(value.number().expect("number"));
                let found = rig.at(*line, *beat).expect("a line");
                assert!(
                    (found - value).abs() <= value.abs() * 1e-3 + 0.01,
                    "{round} {beat}: {found} {value}"
                );
            }
        }
        let after = rig.project();
        assert_eq!(
            rig.app.document().session().undo_depth(),
            depth + 1,
            "{round}"
        );
        rig.run(Command::Undo);
        assert_eq!(rig.project(), before, "{round}");
        rig.run(Command::Redo);
        assert_eq!(rig.project(), after, "{round}");
    }
    println!("last: target, macro = {lasts:?}");
    assert!(lasts.iter().all(|count| *count > 50), "{lasts:?}");
}

/// `rig` と同じプロジェクトで、書きながら鳴らしていて、編集があと 1 つしかできないところ。
fn nearly_out_of_revisions(rig: &Rig) -> Rig {
    let session = rig.app.document().session();
    let mut file = serde_json::to_value(session).expect("json");
    file["revision"] = (aoto_core::MAX_COUNTER - 1).into();
    let mut rig = Rig::of(serde_json::from_value(file).expect("session"));
    rig.run(Command::EnvelopeArm { armed: true });
    rig.run(Command::ClipLaunch {
        track: 1.into(),
        scene: 1.into(),
    });
    rig.play(20);
    rig
}

/// 2 つに分けた依頼の、2 つめが断られたら (ここでは、revision を使い切って)、1 つめはそのまま残り、わけが返る。
#[test]
fn a_refused_second_request_leaves_the_first_and_says_why() {
    let mut rig = nearly_out_of_revisions(&two_controls());
    let mut midi = Midi::default();
    catch_both(&mut midi, &mut rig);
    midi.turn(&mut rig, 21, 64);
    let ran = midi.run(&mut rig);
    let [error] = &ran.failed[..] else {
        panic!("{:?}", ran.failed);
    };
    assert!(error.to_string().contains("revisions"), "{error}");
    assert_eq!(ran.done.len(), 1);
    let now = rig.project();
    assert_eq!(turned(&now).value.to_bits(), 1.0f32.to_bits());
    assert_eq!(
        at_targets(&now),
        [24.0, 8_000.0].map(ParamValue::Number),
        "マクロの動きは残る"
    );
}

/// 通った依頼ごとに、コマンドの種類と、手の動きの時刻 (`from` から、ミリ秒)。
fn told(ran: &Ran, from: u64) -> Vec<(Vec<&'static str>, Vec<u64>)> {
    let name = |own: &Command| match own {
        Command::MacroSet { .. } => "macro",
        Command::DeviceSetParam { .. } => "target",
        other => panic!("{other:?}"),
    };
    let touch = |(_, request): &(_, Request)| match request {
        Request::Touch {
            commands, moves, ..
        } => (
            commands.iter().map(name).collect(),
            moves.iter().map(|own| own.at - from).collect(),
        ),
        other => panic!("{other:?}"),
    };
    ran.done.iter().map(touch).collect()
}

/// 分けた依頼は、いま動いたものだけを、動いた順に言う。前の依頼が書いたところより前の動きは、もう 1 度は言わない。
#[test]
fn split_requests_tell_only_what_moved_and_each_moment_once() {
    let mut rig = two_controls();
    let mut midi = Midi::default();
    catch_both(&mut midi, &mut rig);
    midi.apply(&mut rig);
    let from = rig.now();
    for (controller, value) in [(20, 100), (21, 30), (20, 90), (21, 40)] {
        rig.play(10);
        midi.turn(&mut rig, controller, value);
    }
    let ran = midi.run(&mut rig);
    assert_eq!(
        told(&ran, from),
        [(vec!["macro"], vec![10, 30]), (vec!["target"], vec![40])]
    );
    // 片方だけが動いたら、もう片方のことは言わない。
    for (controller, value, name) in [(20, 80, "macro"), (21, 50, "target")] {
        rig.play(10);
        let at = rig.now() - from;
        midi.turn(&mut rig, controller, value);
        let ran = midi.run(&mut rig);
        assert_eq!(told(&ran, from), [(vec![name], vec![at])]);
    }
}

/// 3 つに分けた依頼の 2 つめが断られたら、3 つめは送らない。
#[test]
fn nothing_follows_a_refused_request() {
    let mut rig = two_controls();
    let track = Host::Track(1.into());
    rig.run(Command::MacroAdd {
        track,
        rack: 1.into(),
        name: None,
    });
    rig.run(Command::MacroMap {
        track,
        r#macro: "1.2".parse().expect("macro"),
        device: 4.into(),
        param: ParamId::Resonance,
        from: None,
        to: None,
    });
    for (source, target) in [
        ("1/cc/22", "macro/1/1.2"),
        ("1/cc/23", "device_param/1/4/resonance"),
    ] {
        rig.run(Command::MappingAdd {
            source: source.parse().expect("source"),
            target: target.parse().expect("target"),
        });
    }
    let mut rig = nearly_out_of_revisions(&rig);
    let mut midi = Midi::default();
    for controller in 20..24 {
        midi.turn(&mut rig, controller, 0);
        midi.turn(&mut rig, controller, 127);
        midi.turn(&mut rig, controller, 64);
    }
    let ran = midi.run(&mut rig);
    assert_eq!((ran.done.len(), ran.failed.len()), (1, 1));
}
