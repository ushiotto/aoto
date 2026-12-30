//! トラックのコマンドの、CLI での書き方。

use super::*;

use aoto_core::family::Tracks;

pub(crate) fn tracks(command: Tracks<'_>) -> Line {
    match command {
        Tracks::TrackAdd { name } => ("track-add", vec![name.clone()]),
        Tracks::ReturnAdd { name } => ("return-add", vec![name.clone()]),
        Tracks::GroupAdd { name } => ("group-add", vec![name.clone()]),
        Tracks::TrackSetOutput { track, group } => (
            "track-set-output",
            [s(track)].into_iter().chain(group.iter().map(s)).collect(),
        ),
        Tracks::SendSet {
            track,
            to,
            level_db,
        } => ("send-set", vec![s(track), s(to), s(level_db)]),
        Tracks::SendSetPre { track, to, pre } => ("send-set-pre", vec![s(track), s(to), s(pre)]),
        Tracks::SendRemove { track, to } => ("send-remove", vec![s(track), s(to)]),
        Tracks::TrackRemove { track } => ("track-remove", vec![s(track)]),
        Tracks::TrackRename { track, name } => ("track-rename", vec![s(track), name.clone()]),
        Tracks::TrackMove { track, position } => ("track-move", vec![s(track), s(position)]),
        Tracks::TrackDuplicate { track } => ("track-duplicate", vec![s(track)]),
        Tracks::AudioTrackAdd { name } => ("audio-track-add", vec![s(name)]),
    }
}
