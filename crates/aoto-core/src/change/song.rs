//! 曲の配置の変更。

use crate::change::bit;
use crate::change::family::Song;
use crate::change::sizes::placement_bytes;
use crate::change::{Change, Direction};
use crate::command::CommandError;
use crate::project::Project;
use crate::song::{move_in_song, put_song, Moved};

impl Song<'_> {
    /// [`Change::apply`]
    pub(super) fn apply(
        self,
        project: &mut Project,
        direction: Direction,
    ) -> Result<(), CommandError> {
        match (self, direction) {
            (
                Self::Song {
                    track_id,
                    removed,
                    added,
                },
                _,
            ) => {
                let (from, to) = direction.pick(removed, added);
                put_song(project, *track_id, from, to)
            }
            (Self::SongMoved { moved }, _) => {
                let moves = moved.iter().map(|own| {
                    let (from, to) = direction.pick(&own.before, &own.after);
                    (own.clip_id, *from, *to)
                });
                move_in_song(project, &moves.collect::<Vec<_>>())
            }
        }
    }

    /// [`Change::changes_nothing`]
    pub(super) fn changes_nothing(self) -> bool {
        match self {
            Self::Song { removed, added, .. } => removed == added,
            Self::SongMoved { moved } => moved.iter().all(|own| own.before == own.after),
        }
    }

    /// [`Change::touched`]
    pub(super) fn touched(self) -> Option<u16> {
        match self {
            Self::SongMoved { moved } => {
                Some(bit(moved.iter().any(|own| own.before != own.after), 0))
            }
            Self::Song { .. } => None,
        }
    }

    /// [`Change::followed_by`]
    pub(super) fn followed_by(self, next: Self) -> Option<Change> {
        match (self, next) {
            // 同じものを、続けて動かした。
            (Self::SongMoved { moved: mine }, Self::SongMoved { moved: theirs })
                if mine.len() == theirs.len() =>
            {
                let pairs = mine.iter().zip(theirs);
                let moved = pairs.map(|(own, next)| {
                    let goes_on = own.clip_id == next.clip_id && own.after == next.before;
                    goes_on.then_some(Moved {
                        after: next.after,
                        ..*own
                    })
                });
                Some(Change::SongMoved {
                    moved: moved.collect::<Option<_>>()?,
                })
            }
            _ => None,
        }
    }

    /// [`Change::bytes`] のうち、ヒープのぶん。
    pub(super) fn heap_bytes(self) -> usize {
        match self {
            Self::SongMoved { moved } => size_of_val(moved.as_slice()),
            Self::Song { removed, added, .. } => {
                removed.iter().chain(added).map(placement_bytes).sum()
            }
        }
    }
}
