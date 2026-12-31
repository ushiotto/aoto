//! テンポと、曲と起動の設定の変更。

use crate::change::bit;
use crate::change::family::Settings;
use crate::change::find::broken;
use crate::change::{Change, Direction};
use crate::command::CommandError;
use crate::project::{check_tempo, Project, SameBits};
use crate::song_time::in_order;

impl Settings<'_> {
    /// [`Change::apply`]
    pub(super) fn apply(
        self,
        project: &mut Project,
        direction: Direction,
    ) -> Result<(), CommandError> {
        match (self, direction) {
            (Self::Tempo { before, after }, _) => {
                let (from, to) = direction.pick(before, after);
                if !project.tempo.same_bits(from) {
                    return Err(broken(format!("the tempo is not {from}")));
                }
                check_tempo(*to)?;
                project.tempo = *to;
                Ok(())
            }
            (Self::Signatures { before, after }, _) => {
                let (from, to) = direction.pick(before, after);
                if project.signatures != *from {
                    return Err(broken("the changes of signature differ"));
                }
                if !in_order(to) {
                    return Err(broken("the changes of signature are out of order"));
                }
                project.signatures.clone_from(to);
                Ok(())
            }
            (Self::Transport { before, after }, _) => {
                let (from, to) = direction.pick(before, after);
                if project.transport != *from {
                    return Err(broken("the transport settings differ".to_owned()));
                }
                to.check()?;
                project.transport = *to;
                Ok(())
            }
            (Self::Launch { before, after }, _) => {
                let (from, to) = direction.pick(before, after);
                if project.launch != *from {
                    return Err(broken("the launch settings differ"));
                }
                project.launch = *to;
                Ok(())
            }
        }
    }

    /// [`Change::changes_nothing`]
    pub(super) fn changes_nothing(self) -> bool {
        match self {
            Self::Tempo { before, after } => before.same_bits(after),
            Self::Signatures { before, after } => before == after,
            Self::Transport { before, after } => before == after,
            Self::Launch { before, after } => before == after,
        }
    }

    /// [`Change::touched`]
    #[expect(
        clippy::unnecessary_wraps,
        reason = "ほかの組と同じ形。値の書き換えでない変更を足せば、`None` も返す"
    )]
    pub(super) fn touched(self) -> Option<u16> {
        match self {
            Self::Tempo { before, after } => Some(bit(!before.same_bits(after), 0)),
            Self::Signatures { before, after } => Some(bit(before != after, 0)),
            Self::Transport { before, after } => Some(before.differing(after)),
            Self::Launch { before, after } => Some(before.differing(*after)),
        }
    }

    /// [`Change::followed_by`]
    pub(super) fn followed_by(self, next: Self) -> Option<Change> {
        match (self, next) {
            (
                Self::Tempo { before, after },
                Self::Tempo {
                    before: joint,
                    after: newer,
                },
            ) if after.same_bits(joint) => Some(Change::Tempo {
                before: *before,
                after: *newer,
            }),
            (
                Self::Signatures { before, after },
                Self::Signatures {
                    before: joint,
                    after: newer,
                },
            ) if after == joint => Some(Change::Signatures {
                before: before.clone(),
                after: newer.clone(),
            }),
            (
                Self::Transport { before, after },
                Self::Transport {
                    before: joint,
                    after: newer,
                },
            ) if after == joint => Some(Change::Transport {
                before: *before,
                after: *newer,
            }),
            (
                Self::Launch { before, after },
                Self::Launch {
                    before: joint,
                    after: newer,
                },
            ) if after == joint => Some(Change::Launch {
                before: *before,
                after: *newer,
            }),
            _ => None,
        }
    }

    /// [`Change::bytes`] のうち、ヒープのぶん。
    pub(super) fn heap_bytes(self) -> usize {
        match self {
            Self::Signatures { before, after } => {
                size_of_val(before.as_slice()) + size_of_val(after.as_slice())
            }
            Self::Tempo { .. } | Self::Transport { .. } | Self::Launch { .. } => 0,
        }
    }
}
