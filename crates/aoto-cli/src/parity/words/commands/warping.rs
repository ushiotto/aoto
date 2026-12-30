//! ワープのコマンドの、CLI での書き方。

use super::*;

use aoto_core::family::Warping;

pub(crate) fn warping(command: Warping<'_>) -> Line {
    match command {
        Warping::ClipSetWarp {
            track,
            scene,
            enabled,
        } => ("clip-set-warp", vec![s(track), s(scene), s(enabled)]),
        Warping::ClipSetWarpTempo { track, scene, bpm } => {
            ("clip-set-warp-tempo", vec![s(track), s(scene), s(bpm)])
        }
        Warping::ClipSetWarpBars { track, scene, bars } => {
            ("clip-set-warp-bars", vec![s(track), s(scene), s(bars)])
        }
        Warping::ClipScaleWarp { track, scene, by } => {
            ("clip-scale-warp", vec![s(track), s(scene), value(by)])
        }
        Warping::WarpMarkerAdd {
            track,
            scene,
            frame,
            beat,
        } => (
            "warp-marker-add",
            [s(track), s(scene), s(frame)]
                .into_iter()
                .chain(beat.iter().map(s))
                .collect(),
        ),
        Warping::WarpMarkerMove {
            track,
            scene,
            marker,
            frame,
            beat,
        } => (
            "warp-marker-move",
            vec![s(track), s(scene), s(marker), s(frame), s(beat)],
        ),
        Warping::WarpMarkerRemove {
            track,
            scene,
            marker,
        } => ("warp-marker-remove", vec![s(track), s(scene), s(marker)]),
    }
}
