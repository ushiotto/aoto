//! ラックの表と、マクロの位置の変更。

use crate::change::bit;
use crate::change::family::Racks;
use crate::change::find::{broken, track_by_id};
use crate::change::sizes::racks_bytes;
use crate::change::{Change, Direction};
use crate::command::CommandError;
use crate::ids::{Host, TrackId};
use crate::project::{Project, SameBits};
use crate::racks;
use crate::racks::Rack;

impl Racks<'_> {
    /// [`Change::apply`]
    pub(super) fn apply(
        self,
        project: &mut Project,
        direction: Direction,
    ) -> Result<(), CommandError> {
        match (self, direction) {
            (
                Self::Racks {
                    track_id,
                    before,
                    after,
                },
                _,
            ) => {
                let (from, to) = direction.pick(before, after);
                let racks = racks_by_id(project, *track_id)?;
                if racks != from {
                    return Err(broken(format!(
                        "the racks of {} are not the ones that were recorded",
                        track_id.named()
                    )));
                }
                racks.clone_from(to);
                Ok(())
            }
            (
                Self::MacroValue {
                    track_id,
                    macro_id,
                    before,
                    after,
                },
                _,
            ) => {
                let (from, to) = direction.pick(before, after);
                let racks = racks_by_id(project, *track_id)?.iter_mut();
                let own = racks.flat_map(|own| &mut own.macros);
                let own = own.into_iter().find(|own| own.id == *macro_id);
                let own = own.filter(|own| own.value.same_bits(from));
                let own = own.ok_or_else(|| {
                    let host = track_id.named();
                    broken(format!("macro id:{macro_id} of {host} is not at {from}"))
                })?;
                own.check_value(*to)?;
                own.value = *to;
                Ok(())
            }
        }
    }

    /// [`Change::changes_nothing`]
    pub(super) fn changes_nothing(self) -> bool {
        match self {
            Self::MacroValue { before, after, .. } => before.same_bits(after),
            Self::Racks { before, after, .. } => before == after,
        }
    }

    /// [`Change::touched`]
    pub(super) fn touched(self) -> Option<u16> {
        match self {
            Self::MacroValue { before, after, .. } => Some(bit(!before.same_bits(after), 0)),
            // 続けて動かすのは、チェーン 1 本の音量だけ。どのチェーンかは、[`Change::followed_by`] が比べる。
            Self::Racks { before, after, .. } => {
                let moved = racks::gain_moved(before, after).is_some();
                (moved || before == after).then(|| bit(moved, 0))
            }
        }
    }

    /// [`Change::followed_by`]
    pub(super) fn followed_by(self, next: Self) -> Option<Change> {
        match (self, next) {
            // どちらかが何も変えていない (動かして、はじめの値を通ったところも) なら、違うチェーンのものと混ざらない。
            (
                Self::Racks {
                    track_id,
                    before,
                    after,
                },
                Self::Racks {
                    track_id: same_host,
                    before: joint,
                    after: newer,
                },
            ) if track_id == same_host
                && after == joint
                && (before == after
                    || joint == newer
                    || racks::gain_moved(before, after) == racks::gain_moved(joint, newer)) =>
            {
                Some(Change::Racks {
                    track_id: *track_id,
                    before: before.clone(),
                    after: newer.clone(),
                })
            }
            (
                Self::MacroValue {
                    track_id,
                    macro_id,
                    before,
                    after,
                },
                Self::MacroValue {
                    macro_id: same_macro,
                    before: joint,
                    after: newer,
                    ..
                },
            ) if macro_id == same_macro && after.same_bits(joint) => Some(Change::MacroValue {
                track_id: *track_id,
                macro_id: *macro_id,
                before: *before,
                after: *newer,
            }),
            _ => None,
        }
    }

    /// [`Change::bytes`] のうち、ヒープのぶん。
    pub(super) fn heap_bytes(self) -> usize {
        match self {
            Self::MacroValue { .. } => 0,
            Self::Racks { before, after, .. } => racks_bytes(before) + racks_bytes(after),
        }
    }
}

/// `host` のラックの表。
fn racks_by_id(project: &mut Project, host: Host<TrackId>) -> Result<&mut Vec<Rack>, CommandError> {
    Ok(match host {
        Host::Master => &mut project.master.racks,
        Host::Track(track_id) => &mut track_by_id(project, track_id)?.racks,
    })
}
