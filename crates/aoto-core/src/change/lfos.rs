//! LFOの変更。

use crate::change::checks::check_track_targets;
use crate::change::family::Lfos;
use crate::change::find::{broken, insertion, position, track_by_id};
use crate::change::sizes::lfo_bytes;
use crate::change::{Change, Direction};
use crate::command::CommandError;
use crate::ids::TrackId;
use crate::lfo::Lfo;
use crate::project::Project;

impl Lfos<'_> {
    /// [`Change::apply`]
    pub(super) fn apply(
        self,
        project: &mut Project,
        direction: Direction,
    ) -> Result<(), CommandError> {
        match (self, direction) {
            (
                Self::Lfo {
                    track_id,
                    lfo,
                    before,
                    after,
                },
                _,
            ) => {
                let (from, to) = direction.pick(before, after);
                put_lfo(project, (*track_id, *lfo), from.as_deref(), to.as_deref())
            }
        }
    }

    /// [`Change::changes_nothing`]
    pub(super) fn changes_nothing(self) -> bool {
        match self {
            Self::Lfo { before, after, .. } => before == after,
        }
    }

    /// [`Change::touched`]
    pub(super) fn touched(self) -> Option<u16> {
        match self {
            // 足す・消すのと、動かす先が増える・減るのは、値の書き換えではない。
            Self::Lfo { before, after, .. } => before.as_ref()?.differing(after.as_ref()?),
        }
    }

    /// [`Change::followed_by`]
    pub(super) fn followed_by(self, next: Self) -> Option<Change> {
        match (self, next) {
            (
                Self::Lfo {
                    track_id,
                    lfo,
                    before,
                    after,
                },
                Self::Lfo {
                    track_id: same_track,
                    lfo: same_lfo,
                    before: joint,
                    after: newer,
                },
            ) if (track_id, lfo) == (same_track, same_lfo) && after == joint => Some(Change::Lfo {
                track_id: *track_id,
                lfo: *lfo,
                before: before.clone(),
                after: newer.clone(),
            }),
            _ => None,
        }
    }

    /// [`Change::bytes`] のうち、ヒープのぶん。
    pub(super) fn heap_bytes(self) -> usize {
        match self {
            Self::Lfo { before, after, .. } => [before, after]
                .into_iter()
                .flatten()
                .map(|own| lfo_bytes(own))
                .sum(),
        }
    }
}

/// トラック `track_id` の `lfo` 番め (1 始まり) の LFO を `from` から `to` にする (`None` なら、ない)。
fn put_lfo(
    project: &mut Project,
    (track_id, lfo): (TrackId, usize),
    from: Option<&Lfo>,
    to: Option<&Lfo>,
) -> Result<(), CommandError> {
    let track = track_by_id(project, track_id)?;
    let index = match from {
        Some(_) => position(lfo, track.lfos.len(), "LFO")?,
        None => insertion(lfo, track.lfos.len(), "LFO")?,
    };
    let kept = from.zip(to).is_none_or(|(from, to)| from.id == to.id);
    if !kept || from.is_some_and(|from| track.lfos.get(index) != Some(from)) {
        return Err(broken(format!(
            "LFO {lfo} of track {track_id} is not the one that was recorded"
        )));
    }
    let before = track.lfos.clone();
    let taken = index..index + usize::from(from.is_some());
    track.lfos.splice(taken, to.cloned());
    let checked = check_track_targets(track);
    if checked.is_err() {
        track.lfos = before;
    }
    checked
}
