//! 番号か ID で指したものを、変更を当てるプロジェクトの中から探す。

use crate::command::CommandError;
use crate::ids::TrackId;
use crate::project::{Project, Track};

pub(crate) fn broken(what: impl Into<String>) -> CommandError {
    CommandError::BrokenHistory(what.into())
}

/// 1 始まりの番号を、`len` 個の並びの位置 (0 始まり) にする。
pub(super) fn position(number: usize, len: usize, what: &str) -> Result<usize, CommandError> {
    number
        .checked_sub(1)
        .filter(|index| *index < len)
        .ok_or_else(|| broken(format!("there is no {what} {number}")))
}

/// 1 始まりの番号を、`len` 個の並びに 1 つ足すときの位置 (0 始まり) にする。末尾の次まで。
pub(super) fn insertion(number: usize, len: usize, what: &str) -> Result<usize, CommandError> {
    number
        .checked_sub(1)
        .filter(|index| *index <= len)
        .ok_or_else(|| {
            broken(format!(
                "{what} {number} cannot be added: there are only {len}"
            ))
        })
}

pub(super) fn track_at(project: &mut Project, track: usize) -> Result<&mut Track, CommandError> {
    let index = position(track, project.tracks.len(), "track")?;
    project
        .tracks
        .get_mut(index)
        .ok_or_else(|| broken(format!("there is no track {track}")))
}

pub(crate) fn track_by_id(
    project: &mut Project,
    track_id: TrackId,
) -> Result<&mut Track, CommandError> {
    let mut tracks = project.tracks.iter_mut();
    tracks
        .find(|track| track.id == track_id)
        .ok_or_else(|| broken(format!("there is no track {track_id}")))
}

/// `list` の `from` (0 始まり) のものを、`to` へ。どちらも `list` の中。
pub(super) fn carry<T>(list: &mut Vec<T>, from: usize, to: usize) {
    let own = list.remove(from);
    list.insert(to, own);
}
