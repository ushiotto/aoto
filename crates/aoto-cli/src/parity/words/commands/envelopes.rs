//! エンベロープのコマンドの、CLI での書き方。

use super::*;

use aoto_core::family::Envelopes;

pub(crate) fn envelopes(command: Envelopes<'_>) -> Line {
    match command {
        Envelopes::EnvelopeSet {
            track,
            scene,
            target,
            points,
        } => (
            "envelope-set",
            [s(track), s(scene), s(target)]
                .into_iter()
                .chain(points.iter().map(point_word))
                .collect(),
        ),
        Envelopes::EnvelopeClear {
            track,
            scene,
            target,
        } => ("envelope-clear", vec![s(track), s(scene), s(target)]),
        Envelopes::EnvelopeSetPoint {
            track,
            scene,
            target,
            point,
        } => (
            "envelope-set-point",
            vec![s(track), s(scene), s(target), point_word(point)],
        ),
        Envelopes::EnvelopeMovePoint {
            track,
            scene,
            target,
            point,
            beat,
            value,
        } => (
            "envelope-move-point",
            vec![s(track), s(scene), s(target), s(point), s(beat), s(value)],
        ),
        Envelopes::EnvelopeRemovePoint {
            track,
            scene,
            target,
            point,
        } => (
            "envelope-remove-point",
            vec![s(track), s(scene), s(target), s(point)],
        ),
    }
}

/// エンベロープの点の書き方。線 (書かなければ、線) も書く。
fn point_word(point: &aoto_core::EnvelopePoint) -> String {
    let shape = match point.shape {
        aoto_core::PointShape::Hold => "hold".to_owned(),
        aoto_core::PointShape::Line(bend) if bend.is_none() => "linear".to_owned(),
        aoto_core::PointShape::Line(bend) => bend.get().to_string(),
    };
    format!("{}:{}:{shape}", point.beat, point.value)
}
