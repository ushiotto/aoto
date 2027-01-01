//! マクロの線を開いた線 ([`aoto_core::opened`]) が、どの拍でも、マクロの線のその拍の位置を、先の範囲に写した値になるか。
//!
//! マクロの線の位置は、本体の線 (`Line`) を借りず、ここに書いた式で出す。写すのは、つまみを手で回すときの式 ([`MacroTarget::at`])。
//! 違ってよいのは [`NEAR`] まで: 点の値を `f32` に丸めるぶんと、計算の順の違い。

use aoto_core::{
    Automation, Bend, ChainPart, Command, DeviceKind, EnvelopePoint, LineTargetRef, MacroRef,
    MacroTarget, ParamId, ParamValue, PointShape, Range, SampleRate, Scaling, Session,
    TICKS_PER_BEAT,
};
use proptest::prelude::*;

use super::{run, Lanes, SR};

/// 目盛りの端から端までを 1 とした違い。つまみの 1 目もり (100 分の 1) の、1000 分の 1。
const NEAR: f64 = 1e-5;

/// ラックに入るデバイスか: 音源でも、音源の前のノートのデバイスでもない。
fn is_effect(kind: DeviceKind) -> bool {
    kind.part() == ChainPart::Audio
}

/// ラックに入るデバイスの、線を引けるパラメータ。
fn linear() -> Vec<ParamId> {
    let all = ParamId::all();
    all.filter(|own| is_effect(own.device()) && own.descriptor().automation == Automation::Linear)
        .collect()
}

/// `param` のデバイスだけを入れたラックに、先のないマクロが 1 つ。デバイスの番号も。
fn stage(param: ParamId) -> Session {
    let mut s = Session::default();
    let track = 1.into();
    run(
        &mut s,
        &[
            Command::TrackAdd { name: "a".into() },
            Command::DeviceInsert {
                track,
                position: 2,
                kind: param.device(),
                chain: None,
            },
            Command::RackGroup {
                track,
                first: 2.into(),
                last: 2.into(),
            },
            Command::MacroAdd {
                track,
                rack: 1.into(),
                name: None,
            },
        ],
    );
    s
}

const MACRO: MacroRef = MacroRef::Within {
    rack: aoto_core::Ref::Position(1),
    r#macro: aoto_core::Ref::Position(1),
};

/// 点: 前の点からの tick、位置、その先の曲がり (なければ hold)。
fn points() -> impl Strategy<Value = Vec<(u64, f32, Option<f64>)>> {
    let share = prop_oneof![4 => 0.0f32..=1.0, 1 => Just(0.0), 1 => Just(1.0)];
    let bend = prop_oneof![
        1 => Just(None),
        1 => Just(Some(0.0)),
        2 => (-1.0..=1.0f64).prop_map(Some),
        1 => prop::sample::select(vec![Some(-1.0), Some(1.0), Some(1e-6)]),
    ];
    prop::collection::vec((1u64..2_000_000, share, bend), 1..6)
}

/// マクロの線の、`tick` での位置。
fn share_at(points: &[(u64, f32, Option<f64>)], tick: u64) -> f64 {
    let last = points.iter().rposition(|own| own.0 <= tick);
    let Some(last) = last else {
        return f64::from(points[0].1);
    };
    let (start, from, bend) = points[last];
    let (Some(bend), Some((end, to, _))) = (bend, points.get(last + 1)) else {
        return f64::from(from);
    };
    let part = (tick - start) as f64 / (end - start) as f64;
    let (from, to) = (f64::from(from), f64::from(*to));
    let k = if to > from { -8.0 * bend } else { 8.0 * bend };
    let height = if k.abs() < 1e-9 {
        part
    } else {
        (k * part).exp_m1() / k.exp_m1()
    };
    from + (to - from) * height
}

/// 線の `tick` での値。急なところは、先ごとに、つまみのつなぎ方で鳴る (ふつうの線と同じ) ので、どこも急にならない遅さで読む。
fn read(lane: &super::super::line::Lane, tick: u64) -> f32 {
    const STILL: f64 = 1e-6;
    let [own, second] = lane.parts(lane.seek(0, tick), STILL);
    let second = second.filter(|second| second.from <= tick);
    let own = second.or(own).expect("a segment");
    own.at(tick).number().expect("a number")
}

/// `own` と `wanted` の、目盛りの上の違い。
fn apart(param: ParamId, own: f64, wanted: f64) -> f64 {
    let descriptor = param.descriptor();
    let Range::Number { min, max, .. } = descriptor.range else {
        panic!("{param}: a number");
    };
    let (min, max) = (f64::from(min), f64::from(max));
    if descriptor.scaling == Scaling::Logarithmic {
        ((own / wanted).ln() / (max / min).ln()).abs()
    } else {
        ((own - wanted) / (max - min)).abs()
    }
}

proptest! {
    #![proptest_config(aoto_cases::usual(256))]

    /// どのパラメータでも、狭めた範囲でも逆向きの範囲でも、まっすぐ・hold・曲がりのどれでも。
    #[test]
    fn a_line_of_a_macro_is_its_position_at_that_beat_carried_to_each_target(
        param in prop::sample::select(linear()),
        ends in prop_oneof![
            Just([0.0f32, 1.0]), Just([1.0, 0.0]), prop::array::uniform2(0.0f32..=1.0),
        ],
        drawn in points(),
        places in prop::collection::vec(0.0f64..1.05, 24),
    ) {
        let mut s = stage(param);
        let Range::Number { min, max, .. } = param.descriptor().range else {
            panic!("{param}: a number");
        };
        let whole = MacroTarget {
            device: s.project().tracks[0].devices[1].id,
            param,
            from: min,
            to: max,
        };
        let [from, to] = ends.map(|own| whole.at(own));
        let mut tick = 0;
        let drawn: Vec<_> = drawn
            .into_iter()
            .map(|(after, share, bend)| {
                tick += after;
                (tick, share, bend)
            })
            .collect();
        let points = drawn.iter().map(|(tick, share, bend)| EnvelopePoint {
            beat: *tick as f64 / TICKS_PER_BEAT as f64,
            value: ParamValue::Number(*share),
            shape: bend.map_or(PointShape::Hold, |own| {
                PointShape::Line(Bend::new(own).expect("a bend"))
            }),
        });
        let track = 1.into();
        run(
            &mut s,
            &[
                Command::MacroMap {
                    track,
                    r#macro: MACRO,
                    device: 2.into(),
                    param,
                    from: Some(from),
                    to: Some(to),
                },
                Command::EnvelopeSet {
                    track,
                    scene: aoto_core::LineHome::Song,
                    target: LineTargetRef::Macro { r#macro: MACRO },
                    points: points.collect(),
                },
            ],
        );
        let own = &s.project().tracks[0];
        let target = own.racks[0].macros[0].targets[0];
        prop_assert_eq!((target.from, target.to), (from, to));
        let rate = SampleRate::new(SR).expect("a rate");
        let lanes = Lanes::along_the_song(&own.lines, &own.racks, rate);
        let lane = &lanes.0[lanes.find(target.place()).expect("a lane")];
        prop_assert_eq!(lanes.0.len(), 1);
        #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "正で小さい")]
        let within = places.iter().map(|own| (own * tick as f64) as u64);
        let around = drawn.iter().flat_map(|own| [own.0 - 1, own.0, own.0 + 1]);
        for at in within.chain(around) {
            let heard = read(lane, at);
            #[expect(clippy::cast_possible_truncation, reason = "位置は f32")]
            let wanted = target.at(share_at(&drawn, at) as f32);
            let off = apart(param, heard.into(), wanted.into());
            prop_assert!(off <= NEAR, "{param} at {at}: {heard}, not {wanted} ({off:e})");
        }
    }
}

/// 表に足したパラメータは、どちらかに入る: 線で動かせるものは上の性質が見て、ほかは、マクロの先になれない。
#[test]
fn every_other_parameter_cannot_be_turned_by_a_macro() {
    let linear = linear();
    assert!(linear.len() > 30, "{}", linear.len());
    let mut refused = 0;
    for param in ParamId::all() {
        if !is_effect(param.device()) || linear.contains(&param) {
            continue;
        }
        let mut s = stage(param);
        let map = Command::MacroMap {
            track: 1.into(),
            r#macro: MACRO,
            device: 2.into(),
            param,
            from: None,
            to: None,
        };
        let error = s.dispatch(&map).expect_err(param.name());
        assert!(
            matches!(
                error,
                aoto_core::CommandError::Rack(aoto_core::RackError::MacroNotLinear { .. })
            ),
            "{param}: {error}"
        );
        refused += 1;
    }
    assert!(refused > 15, "{refused}");
}

/// サチュレーターとフィルターのラックのマクロを、起動したクリップの線が動かす曲。カットオフは逆向き。
fn sounding() -> Session {
    let mut s = Session::default();
    let track = 1.into();
    let insert = |position, kind| Command::DeviceInsert {
        track: 1.into(),
        position,
        kind,
        chain: None,
    };
    let map = |device: usize, param, from, to| Command::MacroMap {
        track: 1.into(),
        r#macro: MACRO,
        device: device.into(),
        param,
        from: Some(from),
        to: Some(to),
    };
    run(
        &mut s,
        &[
            Command::TrackAdd { name: "a".into() },
            Command::TrackAdd { name: "b".into() },
            Command::LaunchSetQuantize {
                quantize: aoto_core::LaunchQuantize::None,
            },
            insert(2, DeviceKind::Saturator),
            insert(3, DeviceKind::Filter),
            Command::RackGroup {
                track,
                first: 2.into(),
                last: 3.into(),
            },
            Command::MacroAdd {
                track,
                rack: 1.into(),
                name: None,
            },
            map(2, ParamId::SatDriveDb, 3.0, 24.0),
            map(3, ParamId::CutoffHz, 9_000.0, 200.0),
            Command::SceneAdd { name: "s".into() },
        ],
    );
    for to in [1usize, 2] {
        let (track, scene) = (to.into(), 1.into());
        run(
            &mut s,
            &[
                Command::ClipSet {
                    track,
                    scene: 1.into(),
                    name: "c".into(),
                },
                Command::NoteAdd {
                    track,
                    scene,
                    pitch: 45,
                    start: 0.0,
                    length: 4.0,
                    velocity: 110,
                },
            ],
        );
    }
    run(
        &mut s,
        &[
            super::set(1, "track_mix/pan", "0:-1 2:1"),
            Command::EnvelopeSet {
                track,
                scene: super::home(1),
                target: LineTargetRef::Macro { r#macro: MACRO },
                points: super::points("0:0:0.7 0.11:1:-0.4 0.2:0.3:hold 0.3:0.9 0.4:0"),
            },
            Command::ClipLaunch {
                track: 1.into(),
                scene: 1.into(),
            },
        ],
    );
    s
}

fn sound(session: &Session, size: usize) -> Vec<u32> {
    let plan = super::plan(session);
    let mut engine = crate::Engine::new(SR);
    let mut sound = vec![0.0f32; 2 * 12_000];
    for block in sound.chunks_mut(2 * size) {
        engine.render(&plan, block);
    }
    sound.into_iter().map(f32::to_bits).collect()
}

/// マクロの線の音は、先ごとの線に書き出したもの (ほどいたあとの線) と、1 ビットも違わない。
#[test]
fn a_line_of_a_macro_sounds_like_the_lines_written_out() {
    let moved = sounding();
    let mut written = moved.clone();
    let own = &moved.project().tracks[0];
    let clip = own.clips[0].as_ref().expect("a clip");
    let lines = aoto_core::opened(&clip.envelopes, &own.racks);
    let mut commands = vec![Command::EnvelopeClear {
        track: 1.into(),
        scene: super::home(1),
        target: LineTargetRef::Macro { r#macro: MACRO },
    }];
    commands.extend(lines.iter().filter(|own| own.r#macro.is_some()).map(|own| {
        Command::EnvelopeSet {
            track: 1.into(),
            scene: super::home(1),
            target: own.target.into(),
            points: own.points.to_vec(),
        }
    }));
    assert_eq!(commands.len(), 3);
    run(&mut written, &commands[..1]);
    let still = sound(&written, 128);
    run(&mut written, &commands[1..]);
    let wanted = sound(&written, 128);
    assert_ne!(still, wanted);
    for size in [128, 97] {
        assert!(sound(&moved, size) == wanted, "{size}");
    }
}

/// マクロの線は、そのマクロの先と範囲が替わったときだけ開き直す。つまみを回しても、ほかのトラックを直しても、前のものを使い回す。
#[test]
fn a_line_of_a_macro_is_opened_again_only_when_its_macro_changes() {
    let mut s = sounding();
    let mut planner = crate::plan::Planner::new(SR);
    let mut lanes = |s: &Session| {
        let (project, runtime) = (s.project(), s.runtime());
        let plan = planner.plan(aoto_core::Generation::FIRST, project, runtime);
        let plan = plan.expect("a plan");
        plan.tracks()[0].lanes.clips[0].1.clone()
    };
    let first = lanes(&s);
    let turn = Command::MacroSet {
        track: 1.into(),
        r#macro: MACRO,
        value: 0.4,
    };
    let other = Command::TrackSetMix {
        track: 2.into(),
        param: aoto_core::MixParam::VolumeDb,
        value: -3.0,
    };
    for command in [turn, other] {
        run(&mut s, &[command]);
        assert!(std::sync::Arc::ptr_eq(&lanes(&s), &first));
    }
    let map = Command::MacroMap {
        track: 1.into(),
        r#macro: MACRO,
        device: 2.into(),
        param: ParamId::SatDriveDb,
        from: Some(3.0),
        to: Some(12.0),
    };
    run(&mut s, &[map]);
    let again = lanes(&s);
    assert_ne!(*again, *first);
    assert_eq!(again, super::plan(&s).tracks()[0].lanes.clips[0].1);
    run(&mut s, &[Command::Undo]);
    assert_eq!(*lanes(&s), *first);
}
