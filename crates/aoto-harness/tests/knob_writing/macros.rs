//! マクロを回した動きは、マクロの線 1 本になり、その先を 1 つずつ、同じだけ手で回したのと、同じ値を鳴らす。

use aoto_core::{
    line_to, EnvelopePoint, Host, HostRef, Macro, MacroRef, MacroTarget, ParamId, Scaling,
};
use proptest::strategy::ValueTree;
use proptest::test_runner::TestRunner;

use super::rig::*;

pub const TRACK: HostRef = Host::Track(Ref::Position(1));

pub fn own(at: usize) -> MacroRef {
    MacroRef::Within {
        rack: 1.into(),
        r#macro: at.into(),
    }
}

/// トラック 1 のエフェクトをラックにし、マクロに先 `aims` (範囲つき) を付けて、書きながら鳴らしているところ。
fn stage(aims: &[Aim]) -> Rig {
    stage_after(aims, |_| {})
}

/// デバイスの番号と、パラメータと、範囲。
type Aim = (usize, ParamId, f32, f32);

/// 書き始める前に、`before` を済ませておく。
fn stage_after(aims: &[Aim], before: impl FnOnce(&mut Rig)) -> Rig {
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
    before(&mut rig);
    rig.run(Command::EnvelopeArm { armed: true });
    rig.run(Command::ClipLaunch {
        track: 1.into(),
        scene: 1.into(),
    });
    rig.play(20);
    rig
}

pub fn turned(project: &Project) -> &Macro {
    &project.tracks[0].racks[0].macros[0]
}

/// マクロの位置と、線を忘れたもの。
fn sounding(mut project: Project) -> String {
    let track = &mut project.tracks[0];
    track.racks[0].macros[0].value = 0.0;
    for clip in track.clips.iter_mut().flatten() {
        clip.envelopes.clear();
    }
    serde_json::to_string(&project).expect("json")
}

/// 先を手で回すときの、マクロの 1 回の動きと同じ依頼。
fn by_hand(own: &Macro, last: f32, moves: &[(u64, f32)]) -> (Vec<Command>, Vec<HandMove>) {
    let commands = own.targets.iter().map(|target| Command::DeviceSetParam {
        track: TRACK,
        device: target.device.into(),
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

/// 先ごとの、回す前のようす。
#[derive(Debug, Clone, Copy)]
struct Was {
    /// もう自分の線がある。
    line: bool,
    /// マクロの置くところから、ずれている。
    off: bool,
}

/// マクロの先 `target` の線の、`beat` での、つまみの端から端までの中の位置。
fn place_at(rig: &Rig, target: &MacroTarget, beat: f64) -> Option<f64> {
    let own = target.param.descriptor();
    let aoto_core::Range::Number { min, max, .. } = own.range else {
        panic!("a number");
    };
    let place = |value: f32| {
        let [value, min, max] = [value, min, max].map(f64::from);
        let share = match own.scaling {
            Scaling::Logarithmic => (value / min).ln() / (max / min).ln(),
            _ => (value - min) / (max - min),
        };
        #[expect(clippy::cast_possible_truncation, reason = "0 から 1")]
        let share = share as f32;
        ParamValue::Number(share)
    };
    let mut clip = rig.opened(0);
    for line in &mut clip.envelopes {
        let points = line.points.iter().map(|own| EnvelopePoint {
            value: own.value.number().map_or(own.value, place),
            ..*own
        });
        line.points = points.collect::<Vec<_>>().into();
    }
    value_at(&clip, target.place(), beat)
}

/// 回す前の線。先のものか、マクロのもの。
fn a_line(target: LineTarget, at: [f32; 2]) -> Command {
    let point = |beat, value| EnvelopePoint {
        beat,
        value: ParamValue::Number(value),
        shape: PointShape::LINEAR,
    };
    Command::EnvelopeSet {
        track: TRACK,
        scene: 1.into(),
        target: target.into(),
        points: vec![point(0.5, at[0]), point(3.0, at[1])],
    }
}

/// マクロの線 1 本と、それでは聞こえたとおりにならない先の、自分の線だけになる。どの先も、先を 1 つずつ手で回したときと同じ値を、触った
/// ところでも、触っていないところでも鳴らす。
#[test]
fn a_macro_writes_one_line_and_sounds_as_its_targets_turned_by_hand() {
    let all = [
        (2, ParamId::DriveDb, 24.0, 0.0),
        (4, ParamId::CutoffHz, 200.0, 8_000.0),
        (4, ParamId::Resonance, 0.0, 0.5),
        (5, ParamId::GainDb, 0.0, -12.0),
    ];
    // 回す前に鳴らす長さと、そのあいだの動き (0 から 1)。
    let sweeps = prop::collection::vec(
        (80u64..260, prop::collection::vec(0.0f32..=1.0, 1..4)),
        1..6,
    );
    let odd = || prop::bool::weighted(0.25);
    let was = (odd(), odd()).prop_map(|(line, off)| Was { line, off });
    let round = (sweeps, prop::array::uniform4(was), odd());
    let mut runner = TestRunner::deterministic();
    // マクロの線だけ、自分の線も、自分の線だけ。
    let mut seen = [0; 3];
    for turn in 0..60 {
        let count = turn % (all.len() + 1);
        let (sweeps, was, line) = round.new_tree(&mut runner).expect("round").current();
        let was = &was[..count];
        let line = line && count > 0;
        let prepare = |rig: &mut Rig| {
            let own = turned(&rig.project()).clone();
            if line {
                let target = LineTarget::Macro { r#macro: own.id };
                rig.run(a_line(target, [0.125, 0.875]));
            }
            for (aim, was) in all.iter().zip(was) {
                let place = |own: &&MacroTarget| own.param == aim.1;
                let target = own.targets.iter().find(place).expect("a target");
                if was.line {
                    let at = [target.at(0.75), target.at(0.25)];
                    rig.run(a_line(target.place().into(), at));
                }
                if was.off {
                    rig.run(Command::DeviceSetParam {
                        track: TRACK,
                        device: target.device.into(),
                        param: target.param,
                        value: target.at(0.9).into(),
                    });
                }
            }
        };
        let [mut knob, mut hand] = [0, 1].map(|_| stage_after(&all[..count], prepare));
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
        assert_eq!(sounding(knob.project()), sounding(hand.project()));
        let note = format!("{was:?} {line} {sweeps:?}");

        // どの線があるか。
        let alone = |was: &Was| was.line || was.off && !line;
        let beside = was.iter().filter(|own| alone(own)).count();
        let covers = beside < count;
        let lines = knob.clip(0).envelopes;
        assert_eq!(lines.len(), beside + usize::from(line || covers), "{note}");
        let r#macro = targets.id;
        assert_eq!(
            line_to(&lines, LineTarget::Macro { r#macro }).is_some(),
            line || covers,
            "{note}"
        );
        let told = knob.macros();
        if count == 0 {
            assert_eq!(told, []);
        } else {
            let [own] = &told[..] else {
                panic!("{told:?}");
            };
            assert_eq!(
                (own.r#macro, own.line, own.beside.len()),
                (r#macro, covers, beside)
            );
            seen[usize::from(beside > 0) + usize::from(!covers)] += 1;
        }

        // 先を 1 つずつ手で回したものと、同じ値か。線を間引くときの 1 刻みが、両方に 1 つずつ。
        for target in &targets.targets {
            for at in 0..400 {
                let beat = f64::from(at) * 0.01;
                let [own, other] = [&knob, &hand].map(|rig| place_at(rig, target, beat));
                let (own, other) = (own.expect("a line"), other.expect("a line"));
                assert!(
                    (own - other).abs() <= 2.5 * aoto_core::STEP,
                    "{:?} at {beat}: {own} {other} {note}",
                    target.param
                );
            }
        }

        // 1 度触ったことは、先がいくつでも 1 段: 値も、位置も、線も、触る前に戻る。
        let after = knob.project();
        assert_eq!(knob.app.document().session().undo_depth(), depth + 1);
        knob.run(Command::Undo);
        assert_eq!(knob.project(), before);
        knob.run(Command::Redo);
        assert_eq!(knob.project(), after);
    }
    println!("macro alone, with own lines, own lines alone: {seen:?}");
    assert!(seen.iter().all(|own| *own > 2), "{seen:?}");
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

/// マクロの線は 1 本と数える。1 本分だけ空いていれば、先が 2 つでも入る。ずれた先の線も要るなら、書けるのはその線だけで、マクロの線は書かない。
/// どちらのことも言う。書いた段の Undo は、書いた先の値とマクロの位置を戻し、書けなかった先は、もう 1 度の Undo で戻る。
#[test]
fn a_macro_takes_one_place_and_says_what_did_not_fit() {
    for off in [false, true] {
        let aims = [
            (2, ParamId::DriveDb, 0.0, 24.0),
            (4, ParamId::Resonance, 0.0, 0.5),
        ];
        let mut rig = stage_after(&aims, |rig| {
            if off {
                rig.run(Command::DeviceSetParam {
                    track: TRACK,
                    device: 4.into(),
                    param: ParamId::Resonance,
                    value: 0.05.into(),
                });
            }
        });
        rig.fill_envelopes(1);
        let before = rig.project();
        let lines = rig.lines().len();
        let depth = rig.app.document().session().undo_depth();
        rig.play(100);
        let moves = vec![HandMove {
            command: 1,
            at: rig.now(),
            value: ParamValue::Number(1.0),
        }];
        let set = Command::MacroSet {
            track: TRACK,
            r#macro: own(1),
            value: 1.0,
        };
        touch(&mut rig, HandGrip::Held, (vec![set], moves));
        rig.play(100);
        let at = rig.now();
        touch(
            &mut rig,
            HandGrip::Released { at },
            (Vec::new(), Vec::new()),
        );
        let r#macro = LineTarget::Macro {
            r#macro: turned(&before).id,
        };
        let writing = rig.app.playhead().playhead.writing.expect("writing");
        let refusals = writing.refused.iter().map(|own| (own.reason, own.target));
        let refusals: Vec<_> = refusals.collect();
        let written = rig.clip(0).envelopes;
        if off {
            let reason = WriteRefusalReason::TooManyEnvelopes;
            assert_eq!(refusals, [(reason, Some(r#macro))]);
            assert_eq!(written.len(), lines + 1);
            assert!(line_to(&written, r#macro).is_none());
            let told = rig.macros();
            assert_eq!((told[0].line, told[0].beside.len()), (false, 1));
        } else {
            assert_eq!(refusals, []);
            assert_eq!(written.len(), lines + 1);
            assert!(line_to(&written, r#macro).is_some());
        }
        let now = rig.project();
        assert_eq!(at_targets(&now), [24.0, 0.5].map(ParamValue::Number));
        let steps = 1 + usize::from(off);
        assert_eq!(rig.app.document().session().undo_depth(), depth + steps);
        for step in 1..=steps {
            rig.run(Command::Undo);
            let share = turned(&rig.project()).value;
            assert_eq!(share.to_bits(), turned(&before).value.to_bits());
            assert_eq!(rig.project() == before, step == steps);
        }
        for _ in 0..steps {
            rig.run(Command::Redo);
        }
        assert_eq!(rig.project(), now);
    }
}

/// 先だけを手で回すと、その先は自分の線を持つ。触っていないところでは、いままでのマクロの線の動きを、そのまま残す。
#[test]
fn a_target_turned_alone_keeps_the_movement_of_the_macro_around_it() {
    let aims = [
        (2, ParamId::DriveDb, 24.0, 0.0),
        (4, ParamId::CutoffHz, 200.0, 8_000.0),
    ];
    let mut rig = stage_after(&aims, |rig| {
        let r#macro = turned(&rig.project()).id;
        rig.run(a_line(LineTarget::Macro { r#macro }, [0.0, 1.0]));
    });
    let targets = turned(&rig.project()).targets.clone();
    let grid: Vec<f64> = (0..400).map(|at| f64::from(at) * 0.01).collect();
    let places = |rig: &Rig, target: &MacroTarget| -> Vec<f64> {
        let at = |beat: &f64| place_at(rig, target, *beat).expect("a line");
        grid.iter().map(at).collect()
    };
    let before: Vec<_> = targets.iter().map(|own| places(&rig, own)).collect();
    rig.play(480);
    let from = rig.sounded().expect("playing").elapsed;
    rig.run(Command::DeviceSetParam {
        track: TRACK,
        device: 2.into(),
        param: ParamId::DriveDb,
        value: 23.0.into(),
    });
    rig.play(300);
    rig.app
        .execute(&Request::Dispatch {
            command: Command::TransportStop,
            expected: Expected::NOTHING,
            gesture: None,
        })
        .expect("stopped");
    let to = from + 0.7;
    assert_eq!(rig.clip(0).envelopes.len(), 2);
    let after: Vec<_> = targets.iter().map(|own| places(&rig, own)).collect();
    assert_eq!(before[1], after[1], "もう片方は、マクロの線のまま");
    let mut moved = 0;
    for ((beat, was), now) in grid.iter().zip(&before[0]).zip(&after[0]) {
        if *beat < from - 0.03 || *beat > to + 0.03 {
            assert!((was - now).abs() < 1e-3, "{beat}: {was} {now}");
        } else if (was - now).abs() > 0.01 {
            moved += 1;
        }
    }
    assert!(moved > 20, "{moved}");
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
    targets.map(MacroTarget::place).collect()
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
        // どちらも動かした先は自分の線、もう片方はマクロの線。
        let written = rig.clip(0).envelopes;
        assert_eq!(written.len(), 2, "{round}: {written:?}");
        assert!(line_to(&written, lines[0].into()).is_some(), "{round}");
        assert!(line_to(&written, lines[1].into()).is_none(), "{round}");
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

/// 別の手 2 つが、片方はマクロを、片方はその先の 1 つを、掴んだまま代わる代わる回す。書いた線は、どの瞬間も、聞こえていた値のとおり。
/// もう片方の先は、ずっとマクロの線のまま。
#[test]
fn a_macro_and_its_target_held_by_two_hands_are_written_as_heard() {
    let steps = prop::collection::vec((any::<bool>(), 0.0f32..=1.0), 2..14);
    let mut runner = TestRunner::deterministic();
    for round in 0..80 {
        let steps = steps.new_tree(&mut runner).expect("steps").current();
        let mut rig = stage(&[
            (2, ParamId::DriveDb, 0.0, 24.0),
            (4, ParamId::Resonance, 0.0, 0.5),
        ]);
        let targets = turned(&rig.project()).targets.clone();
        rig.play(80);
        let mut heard = Vec::new();
        for (on_macro, share) in &steps {
            let (gesture, command, value) = if *on_macro {
                let set = Command::MacroSet {
                    track: TRACK,
                    r#macro: own(1),
                    value: *share,
                };
                ("macro", set, ParamValue::Number(*share))
            } else {
                let value = ParamValue::Number(targets[0].at(*share));
                let set = Command::DeviceSetParam {
                    track: TRACK,
                    device: targets[0].device.into(),
                    param: targets[0].param,
                    value,
                };
                ("target", set, value)
            };
            let moved = HandMove {
                command: 1,
                at: rig.now(),
                value,
            };
            let touch = Request::Touch {
                gesture: gesture.into(),
                grip: HandGrip::Held,
                commands: vec![command],
                moves: vec![moved],
                expected: Expected::NOTHING,
            };
            rig.app.execute(&touch).expect("touched");
            rig.play(50);
            let elapsed = rig.sounded().expect("playing").elapsed;
            heard.push((elapsed, at_targets(&rig.project())));
            rig.play(50);
        }
        // どちらも放したことになるまで、編集で終わらせる。
        rig.run(Command::EnvelopeArm { armed: false });
        assert_eq!(rig.refused(), None, "{round}");
        let lines = rig.clip(0).envelopes;
        let whole = lines.iter().any(|own| own.target.straight().is_err());
        assert_eq!(whole, steps.iter().any(|own| own.0), "{round}");
        assert!(line_to(&lines, targets[1].place().into()).is_none());
        for (beat, values) in &heard {
            for (target, value) in targets.iter().zip(values) {
                let value = f64::from(value.number().expect("number"));
                let Some(found) = rig.at(target.place(), *beat) else {
                    // マクロを 1 度も回していなければ、もう片方には線がない。
                    assert!(!whole, "{round}");
                    continue;
                };
                let slack = if target.param == ParamId::DriveDb {
                    0.13
                } else {
                    0.005
                };
                assert!(
                    (found - value).abs() <= slack,
                    "{round} {beat} {:?}: {found} {value} {steps:?}",
                    target.param
                );
            }
        }
    }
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
