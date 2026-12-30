//! ミキサーの値の変更。

use crate::change::bit;
use crate::change::family::Strips;
use crate::change::find::{broken, track_by_id};
use crate::change::{Change, Direction};
use crate::command::CommandError;
use crate::mixer::MixParam;
use crate::project::{Project, SameBits};

impl Strips<'_> {
    /// [`Change::apply`]
    pub(super) fn apply(
        self,
        project: &mut Project,
        direction: Direction,
    ) -> Result<(), CommandError> {
        match (self, direction) {
            (
                Self::StripValue {
                    track_id,
                    param,
                    before,
                    after,
                },
                _,
            ) => {
                let (from, to) = direction.pick(before, after);
                let value = track_by_id(project, *track_id)?.strip.value_mut(*param);
                if !value.same_bits(from) {
                    return Err(broken(format!("{param} of track {track_id} is not {from}")));
                }
                param.check(*to)?;
                *value = *to;
                Ok(())
            }
            (
                Self::StripMonitor {
                    track_id,
                    before,
                    after,
                },
                _,
            ) => {
                let (from, to) = direction.pick(before, after);
                let scenes = project.scenes.len();
                let track = track_by_id(project, *track_id)?;
                if track.strip.monitor != *from {
                    return Err(broken(format!(
                        "the monitor of track {track_id} is not {from}"
                    )));
                }
                track.strip.monitor = *to;
                track.check_role(scenes).map_err(|problem| {
                    track.strip.monitor = *from;
                    broken(format!("track {track_id}: {problem}"))
                })
            }
            (
                Self::StripSwitch {
                    track_id,
                    switch,
                    before,
                    after,
                },
                _,
            ) => {
                let (from, to) = direction.pick(before, after);
                let scenes = project.scenes.len();
                let track = track_by_id(project, *track_id)?;
                if track.strip.switch(*switch) != *from {
                    return Err(broken(format!(
                        "the {switch:?} switch of track {track_id} is not {from}"
                    )));
                }
                *track.strip.switch_mut(*switch) = *to;
                track.check_role(scenes).map_err(|problem| {
                    *track.strip.switch_mut(*switch) = *from;
                    broken(problem)
                })
            }
            (Self::MasterVolume { before, after }, _) => {
                let (from, to) = direction.pick(before, after);
                if !project.master.volume_db.same_bits(from) {
                    return Err(broken(format!("the master volume is not {from} dB")));
                }
                MixParam::VolumeDb.check(*to)?;
                project.master.volume_db = *to;
                Ok(())
            }
        }
    }

    /// [`Change::changes_nothing`]
    pub(super) fn changes_nothing(self) -> bool {
        match self {
            Self::StripValue { before, after, .. } | Self::MasterVolume { before, after } => {
                before.same_bits(after)
            }
            Self::StripSwitch { before, after, .. } => before == after,
            Self::StripMonitor { before, after, .. } => before == after,
        }
    }

    /// [`Change::touched`]
    #[expect(
        clippy::unnecessary_wraps,
        reason = "ほかの組と同じ形。値の書き換えでない変更を足せば、`None` も返す"
    )]
    pub(super) fn touched(self) -> Option<u16> {
        match self {
            Self::StripSwitch { before, after, .. } => Some(bit(before != after, 0)),
            Self::StripMonitor { before, after, .. } => Some(bit(before != after, 0)),
            Self::StripValue { before, after, .. } | Self::MasterVolume { before, after } => {
                Some(bit(!before.same_bits(after), 0))
            }
        }
    }

    /// [`Change::followed_by`]
    pub(super) fn followed_by(self, next: Self) -> Option<Change> {
        match (self, next) {
            (
                Self::StripValue {
                    track_id,
                    param,
                    before,
                    after,
                },
                Self::StripValue {
                    track_id: same_track,
                    param: same_param,
                    before: joint,
                    after: newer,
                },
            ) if (track_id, param) == (same_track, same_param) && after.same_bits(joint) => {
                Some(Change::StripValue {
                    track_id: *track_id,
                    param: *param,
                    before: *before,
                    after: *newer,
                })
            }
            (
                Self::StripSwitch {
                    track_id,
                    switch,
                    before,
                    after,
                },
                Self::StripSwitch {
                    track_id: same_track,
                    switch: same_switch,
                    before: joint,
                    after: newer,
                },
            ) if (track_id, switch) == (same_track, same_switch) && after == joint => {
                Some(Change::StripSwitch {
                    track_id: *track_id,
                    switch: *switch,
                    before: *before,
                    after: *newer,
                })
            }
            (
                Self::StripMonitor {
                    track_id,
                    before,
                    after,
                },
                Self::StripMonitor {
                    track_id: same_track,
                    before: joint,
                    after: newer,
                },
            ) if track_id == same_track && after == joint => Some(Change::StripMonitor {
                track_id: *track_id,
                before: *before,
                after: *newer,
            }),
            (
                Self::MasterVolume { before, after },
                Self::MasterVolume {
                    before: joint,
                    after: newer,
                },
            ) if after.same_bits(joint) => Some(Change::MasterVolume {
                before: *before,
                after: *newer,
            }),
            _ => None,
        }
    }

    /// [`Change::bytes`] のうち、ヒープのぶん。
    pub(super) fn heap_bytes(self) -> usize {
        match self {
            Self::StripValue { .. }
            | Self::StripSwitch { .. }
            | Self::StripMonitor { .. }
            | Self::MasterVolume { .. } => 0,
        }
    }
}
