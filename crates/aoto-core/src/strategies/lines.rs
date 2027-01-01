//! 線の編集。先には、ラックのマクロも入る。

use proptest::prelude::*;

use super::{clip, envelope_target, macro_ref, mix_value, track};
use crate::{
    Bend, Command, EnvelopePoint, EnvelopeTarget, Host, HostRef, LineHome, LineHomeRef,
    LineTargetRef, MixParam, ParamValue, PointShape,
};

/// 線の先と、そこに書く値。
pub(super) fn line_target() -> impl Strategy<Value = (LineTargetRef, BoxedStrategy<ParamValue>)> {
    let share = prop_oneof![
        12 => 0.0f32..=1.0,
        2 => prop::sample::select(vec![0.0, 1.0]),
        1 => prop::sample::select(vec![-0.0, -0.1, 1.5]),
    ];
    let share = share.prop_map(ParamValue::Number).boxed();
    prop_oneof![
        4 => envelope_target().prop_map(|(target, value)| (target.into(), value)),
        1 => macro_ref().prop_map(move |r#macro| (LineTargetRef::Macro { r#macro }, share.clone())),
    ]
}

/// 点 1 つ。拍は、同じものが続けて出るように、少ない種類から選ぶ (クリップの終わりより後ろと、通らないものを含む)。
fn envelope_point(value: BoxedStrategy<ParamValue>) -> impl Strategy<Value = EnvelopePoint> {
    let beat = prop_oneof![
        8 => (0u8..24).prop_map(|step| f64::from(step) / 4.0),
        4 => 0.0f64..5.0,
        1 => prop::sample::select(vec![-0.0, -1.0, 1024.0, 1024.5, 16_384.0, 16_384.5, 1_000_001.0]),
    ];
    let shape = prop_oneof![
        8 => Just(PointShape::Hold),
        8 => Just(PointShape::LINEAR),
        8 => (-1.0..=1.0f64).prop_map(|own| PointShape::Line(Bend::written(own))),
        1 => prop::sample::select(vec![1.0, -1.0, 1e-300, 1.000_1, -2.0])
            .prop_map(|own| PointShape::Line(Bend::written(own))),
    ];
    (beat, value, shape).prop_map(|(beat, value, shape)| EnvelopePoint { beat, value, shape })
}

/// クリップと曲の時間のエンベロープを置く・消す・点を変える編集。
pub fn envelopes() -> impl Strategy<Value = Command> {
    let on = || {
        prop_oneof![
            12 => (1usize..5).prop_map(HostRef::from),
            2 => track().prop_map(Host::Track),
            1 => Just(Host::Master),
        ]
    };
    let row = || (1usize..4).prop_map(LineHomeRef::from);
    let at = move || {
        prop_oneof![
            6 => row(),
            1 => clip().prop_map(LineHome::Clip),
            4 => Just(LineHome::Song),
        ]
    };
    let set = line_target().prop_flat_map(move |(target, value)| {
        // 値の取り合わせが、線の引けない先でも通るように、半分は、すべての点を hold にして順に並べる。
        let points = prop::collection::vec(envelope_point(value), 0..6);
        (on(), at(), Just(target), points, any::<[bool; 2]>()).prop_map(
            |(track, scene, target, mut points, [sort, hold])| {
                if sort {
                    points.sort_by(|a, b| a.beat.total_cmp(&b.beat));
                    points.dedup_by(|a, b| a.beat == b.beat);
                }
                if hold {
                    for point in &mut points {
                        point.shape = PointShape::Hold;
                    }
                }
                Command::EnvelopeSet {
                    track,
                    scene,
                    target,
                    points,
                }
            },
        )
    });
    let set_point = line_target().prop_flat_map(move |(target, value)| {
        (on(), at(), Just(target), envelope_point(value)).prop_map(
            |(track, scene, target, point)| Command::EnvelopeSetPoint {
                track,
                scene,
                target,
                point,
            },
        )
    });
    let move_point = line_target().prop_flat_map(move |(target, value)| {
        (on(), at(), Just(target), 0usize..5, envelope_point(value)).prop_map(
            |(track, scene, target, point, to)| Command::EnvelopeMovePoint {
                track,
                scene,
                target,
                point,
                beat: to.beat,
                value: to.value,
            },
        )
    });
    // 上のものは、マスターでは、ほとんど通らない (先がクリップのトラックのもの)。
    let volume = mix_value(MixParam::VolumeDb).prop_map(ParamValue::Number);
    let mastered = envelope_point(volume.boxed()).prop_map(|point| Command::EnvelopeSetPoint {
        track: Host::Master,
        scene: LineHome::Song,
        target: EnvelopeTarget::TrackMix {
            param: MixParam::VolumeDb,
        },
        point,
    });
    prop_oneof![
        1 => mastered.boxed(),
        6 => set.boxed(),
        4 => set_point.boxed(),
        3 => move_point.boxed(),
        2 => (on(), at(), line_target(), 0usize..5).prop_map(|(track, scene, (target, _), point)| {
            Command::EnvelopeRemovePoint { track, scene, target, point }
        }).boxed(),
        1 => (on(), at(), line_target()).prop_map(|(track, scene, (target, _))| {
            Command::EnvelopeClear { track, scene, target }
        }).boxed(),
    ]
}
