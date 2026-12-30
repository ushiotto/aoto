//! 起動のしかたのコマンドの、CLI での書き方。

use super::*;

use aoto_core::family::Launching;

pub(crate) fn launching(command: Launching<'_>) -> Line {
    match command {
        Launching::LaunchSetQuantize { quantize } => ("launch-set-quantize", vec![value(quantize)]),
        Launching::LaunchSetEmptySlots { empty_slots } => {
            ("launch-set-empty-slots", vec![value(empty_slots)])
        }
        Launching::ClipSetLaunchMode { track, scene, mode } => (
            "clip-set-launch-mode",
            vec![s(track), s(scene), value(mode)],
        ),
        Launching::ClipSetLaunchQuantize {
            track,
            scene,
            quantize,
        } => (
            "clip-set-launch-quantize",
            [s(track), s(scene)]
                .into_iter()
                .chain(quantize.as_ref().map(value))
                .collect(),
        ),
        Launching::ClipSetFollow {
            track,
            scene,
            count,
            unit,
            a,
            chance_a,
            b,
            chance_b,
        } => (
            "clip-set-follow",
            vec![
                s(track),
                s(scene),
                s(count),
                value(unit),
                s(a),
                s(chance_a),
                s(b),
                s(chance_b),
            ],
        ),
        Launching::ClipClearFollow { track, scene } => {
            ("clip-clear-follow", vec![s(track), s(scene)])
        }
    }
}
