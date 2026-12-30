//! ドラムのパッドの変更。

use crate::change::bit;
use crate::change::checks::check_asset_exists;
use crate::change::family::Pads;
use crate::change::find::{broken, track_by_id};
use crate::change::sizes::pad_bytes;
use crate::change::{Change, Direction};
use crate::command::CommandError;
use crate::ids::TrackId;
use crate::pads::{check_pads, replaced, Pad};
use crate::project::{Project, SameBits};

impl Pads<'_> {
    /// [`Change::apply`]
    pub(super) fn apply(
        self,
        project: &mut Project,
        direction: Direction,
    ) -> Result<(), CommandError> {
        match (self, direction) {
            (
                Self::Pad {
                    track_id,
                    before,
                    after,
                },
                _,
            ) => {
                let (from, to) = direction.pick(before, after);
                put_pad(project, *track_id, from.as_deref(), to.as_deref())
            }
            (
                Self::PadParam {
                    track_id,
                    pad_id,
                    param,
                    before,
                    after,
                },
                _,
            ) => {
                let (from, to) = direction.pick(before, after);
                let mut pads = track_by_id(project, *track_id)?.pads.iter_mut();
                let own = pads.find(|own| own.id == *pad_id);
                let own = own.filter(|own| own.get(*param).is_some_and(|now| now.same_bits(from)));
                let own = own.ok_or_else(|| {
                    broken(format!(
                        "{param} of pad {pad_id} of track {track_id} is not {from}"
                    ))
                })?;
                Ok(own.set(*param, *to)?)
            }
        }
    }

    /// [`Change::changes_nothing`]
    pub(super) fn changes_nothing(self) -> bool {
        match self {
            Self::PadParam { before, after, .. } => before.same_bits(after),
            Self::Pad { before, after, .. } => before == after,
        }
    }

    /// [`Change::touched`]
    pub(super) fn touched(self) -> Option<u16> {
        match self {
            Self::PadParam { before, after, .. } => Some(bit(!before.same_bits(after), 0)),
            // 足す・消すのは、値の書き換えではない。
            Self::Pad { before, after, .. } => before.as_ref()?.rewritten(after.as_ref()?),
        }
    }

    /// [`Change::followed_by`]
    pub(super) fn followed_by(self, next: Self) -> Option<Change> {
        match (self, next) {
            (
                Self::Pad {
                    track_id,
                    before,
                    after,
                },
                Self::Pad {
                    before: joint,
                    after: newer,
                    ..
                },
            ) if after == joint => Some(Change::Pad {
                track_id: *track_id,
                before: before.clone(),
                after: newer.clone(),
            }),
            (
                Self::PadParam {
                    track_id,
                    pad_id,
                    param,
                    before,
                    after,
                },
                Self::PadParam {
                    pad_id: same_pad,
                    param: same_param,
                    before: joint,
                    after: newer,
                    ..
                },
            ) if (pad_id, param) == (same_pad, same_param) && after.same_bits(joint) => {
                Some(Change::PadParam {
                    track_id: *track_id,
                    pad_id: *pad_id,
                    param: *param,
                    before: *before,
                    after: *newer,
                })
            }
            _ => None,
        }
    }

    /// [`Change::bytes`] のうち、ヒープのぶん。
    pub(super) fn heap_bytes(self) -> usize {
        match self {
            Self::PadParam { .. } => 0,
            Self::Pad { before, after, .. } => [before, after]
                .into_iter()
                .flatten()
                .map(|own| pad_bytes(own))
                .sum(),
        }
    }
}

/// トラック `track_id` のパッド 1 枚を `from` から `to` にする (`None` なら、ない)。
fn put_pad(
    project: &mut Project,
    track_id: TrackId,
    from: Option<&Pad>,
    to: Option<&Pad>,
) -> Result<(), CommandError> {
    if let Some(asset) = to.and_then(|own| own.sample) {
        check_asset_exists(project, asset)?;
    }
    let track = track_by_id(project, track_id)?;
    let kept = from.zip(to).is_none_or(|(from, to)| from.id == to.id);
    let pads = replaced(&track.pads, from, to).filter(|_| kept);
    let pads = pads.ok_or_else(|| {
        broken(format!(
            "a pad of track {track_id} is not the one that was recorded"
        ))
    })?;
    check_pads(track.role.has_instrument(), &pads)?;
    track.pads = pads;
    Ok(())
}
