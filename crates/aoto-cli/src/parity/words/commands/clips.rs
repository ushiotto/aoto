//! クリップのコマンドの、CLI での書き方。

use super::*;

use aoto_core::family::{ClipContents, ClipPlaces};

pub(crate) fn clip_contents(command: ClipContents<'_>) -> Line {
    match command {
        ClipContents::ClipSetAudio {
            track,
            scene,
            asset,
            name,
        } => (
            "clip-set-audio",
            [s(track), s(scene), s(asset)]
                .into_iter()
                .chain(name.iter().map(s))
                .collect(),
        ),
        ClipContents::ClipSetRegion {
            track,
            scene,
            start,
            end,
        } => (
            "clip-set-region",
            vec![s(track), s(scene), s(start), s(end)],
        ),
        ClipContents::ClipSetStart {
            track,
            scene,
            frame,
        } => ("clip-set-start", vec![s(track), s(scene), s(frame)]),
        ClipContents::ClipSetLoop {
            track,
            scene,
            start,
            end,
        } => ("clip-set-loop", vec![s(track), s(scene), s(start), s(end)]),
        ClipContents::ClipSetLoopEnabled {
            track,
            scene,
            enabled,
        } => (
            "clip-set-loop-enabled",
            vec![s(track), s(scene), s(enabled)],
        ),
        ClipContents::ClipSetSound {
            track,
            scene,
            param,
            value: to,
        } => ("clip-set-sound", vec![s(track), s(scene), s(param), s(to)]),
        ClipContents::ClipSet { track, scene, name } => {
            ("clip-set", vec![s(track), s(scene), name.clone()])
        }
    }
}

pub(crate) fn clip_places(command: ClipPlaces<'_>) -> Line {
    match command {
        ClipPlaces::ClipClear { track, scene } => ("clip-clear", vec![s(track), s(scene)]),
        ClipPlaces::ClipMove {
            track,
            scene,
            to_track,
            to_scene,
        } => (
            "clip-move",
            vec![s(track), s(scene), s(to_track), s(to_scene)],
        ),
        ClipPlaces::ClipCopy {
            track,
            scene,
            to_track,
            to_scene,
        } => (
            "clip-copy",
            vec![s(track), s(scene), s(to_track), s(to_scene)],
        ),
        ClipPlaces::ClipDuplicate { track, scene } => ("clip-duplicate", vec![s(track), s(scene)]),
        ClipPlaces::ClipSetLength {
            track,
            scene,
            beats,
        } => ("clip-set-length", vec![s(track), s(scene), s(beats)]),
    }
}
