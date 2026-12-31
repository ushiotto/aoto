//! 曲のコマンドの、CLI での書き方。

use super::*;

use aoto_core::family::{SeveralPlacements, Song};

pub(crate) fn several_placements(command: SeveralPlacements<'_>) -> Line {
    match command {
        SeveralPlacements::PlacementsMove { placements, .. } => {
            ("placements-move", vec![s(placements)])
        }
        SeveralPlacements::PlacementsCopy { placements, .. } => {
            ("placements-copy", vec![s(placements)])
        }
        SeveralPlacements::PlacementsRemove { placements } => {
            ("placements-remove", vec![s(placements)])
        }
    }
}

pub(crate) fn song(command: Song<'_>) -> Line {
    match command {
        Song::ArrangeAdd {
            track,
            scene,
            start,
            length: _,
        } => ("arrange-add", vec![s(track), s(scene), s(start)]),
        Song::ArrangeRemove { track, placement } => {
            ("arrange-remove", vec![s(track), s(placement)])
        }
        Song::ArrangeMove {
            track,
            placement,
            start,
            to_track: _,
        } => ("arrange-move", vec![s(track), s(placement), s(start)]),
        Song::ArrangeTrim {
            track,
            placement,
            start,
            end,
        } => (
            "arrange-trim",
            vec![s(track), s(placement), s(start), s(end)],
        ),
        Song::ArrangeSplit {
            track,
            placement,
            at,
        } => ("arrange-split", vec![s(track), s(placement), s(at)]),
        Song::ArrangeDuplicate {
            track,
            placement,
            at: _,
        } => ("arrange-duplicate", vec![s(track), s(placement)]),
        Song::ArrangeOffset {
            track,
            placement,
            beats,
        } => ("arrange-offset", vec![s(track), s(placement), s(beats)]),
        Song::ArrangeFade {
            track, placement, ..
        } => ("arrange-fade", vec![s(track), s(placement)]),
        Song::ArrangeInsertTime { at, length } => ("arrange-insert-time", vec![s(at), s(length)]),
        Song::ArrangeDeleteTime { start, end } => ("arrange-delete-time", vec![s(start), s(end)]),
        Song::ArrangeScene { scene, start, .. } => ("arrange-scene", vec![s(scene), s(start)]),
    }
}
