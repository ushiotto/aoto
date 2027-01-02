//! スロットと、クリップの設定の変更。

use crate::audio_clip::AudioClip;
use crate::change::bit;
use crate::change::checks::{check_clip_asset, check_track_follows, check_track_targets};
use crate::change::family::Clips;
use crate::change::find::{broken, track_at};
use crate::change::places::{clip_at, slot_at, Places};
use crate::change::sizes::clip_heap_bytes;
use crate::change::{Change, Direction};
use crate::command::CommandError;
use crate::project::{check_clip, check_clip_length, Clip, ClipContent, Project, SameBits};
use crate::song::ClipAt;

impl Clips<'_> {
    /// [`Change::apply`]
    pub(super) fn apply(
        self,
        project: &mut Project,
        places: &mut Places,
        direction: Direction,
    ) -> Result<(), CommandError> {
        match (self, direction) {
            (
                Self::ClipLaunch {
                    track,
                    scene,
                    before,
                    after,
                },
                _,
            ) => {
                let (from, to) = direction.pick(before, after);
                let clip = clip_at(project, places, *track, ClipAt::Scene(*scene))?;
                if clip.launch != *from {
                    return Err(broken(format!(
                        "the launch settings of the clip at track {track} / scene {scene} differ"
                    )));
                }
                clip.launch = *to;
                let checked = check_track_follows(track_at(project, *track)?);
                if checked.is_err() {
                    clip_at(project, places, *track, ClipAt::Scene(*scene))?.launch = *from;
                }
                checked
            }
            (
                Self::Slot {
                    track,
                    scene,
                    before,
                    after,
                },
                _,
            ) => {
                let (from, to) = direction.pick(before, after);
                if let Some(clip) = to {
                    check_clip(clip)?;
                    check_clip_asset(project, clip)?;
                }
                let role = track_at(project, *track)?.role;
                let slot = slot_at(project, *track, *scene)?;
                if to.as_ref().is_some_and(|clip| !role.holds(&clip.content)) {
                    return Err(broken(format!(
                        "track {track} is a {role}: it cannot hold this kind of clip"
                    )));
                }
                if slot.as_ref() != from.as_deref() {
                    return Err(broken(format!(
                        "slot track {track} / scene {scene} does not hold what was recorded"
                    )));
                }
                *slot = to.as_deref().cloned();
                let own = track_at(project, *track)?;
                let checked = check_track_follows(own).and_then(|()| check_track_targets(own));
                if checked.is_err() {
                    *slot_at(project, *track, *scene)? = from.as_deref().cloned();
                }
                checked
            }
            (
                Self::ClipLength {
                    track,
                    at,
                    before,
                    after,
                },
                _,
            ) => {
                let (from, to) = direction.pick(before, after);
                let clip = clip_at(project, places, *track, *at)?;
                if !clip.length_beats.same_bits(from) {
                    return Err(broken(format!(
                        "the clip at track {track} / {at} is not {from} beats long"
                    )));
                }
                check_clip_length(&clip.content, *to)?;
                if clip.notes().iter().any(|note| note.start >= *to) {
                    return Err(broken(format!(
                        "the clip at track {track} / {at} has notes beyond {to} beats"
                    )));
                }
                clip.length_beats = *to;
                Ok(())
            }
            (
                Self::ClipAudio {
                    track,
                    at,
                    before,
                    after,
                },
                _,
            ) => {
                let (from, to) = direction.pick(before, after);
                let clip = clip_at(project, places, *track, *at)?;
                let recorded = from.asset == to.asset && clip.audio() == Some(&**from);
                if !recorded {
                    return Err(broken(format!(
                        "the clip at track {track} / {at} does not play what was recorded"
                    )));
                }
                to.check()?;
                clip.content = ClipContent::Audio(to.as_ref().clone());
                Ok(())
            }
        }
    }

    /// [`Change::changes_nothing`]
    pub(super) fn changes_nothing(self) -> bool {
        match self {
            Self::ClipLength { before, after, .. } => before.same_bits(after),
            Self::Slot { before, after, .. } => before == after,
            Self::ClipAudio { before, after, .. } => before == after,
            Self::ClipLaunch { before, after, .. } => before == after,
        }
    }

    /// [`Change::touched`]
    pub(super) fn touched(self) -> Option<u16> {
        match self {
            Self::ClipLength { before, after, .. } => Some(bit(!before.same_bits(after), 0)),
            Self::ClipLaunch { before, after, .. } => Some(before.differing(*after)),
            Self::ClipAudio { before, after, .. } => Some(before.differing(after)),
            Self::Slot { .. } => None,
        }
    }

    /// [`Change::followed_by`]
    pub(super) fn followed_by(self, next: Self) -> Option<Change> {
        match (self, next) {
            (
                Self::ClipLaunch {
                    track,
                    scene,
                    before,
                    after,
                },
                Self::ClipLaunch {
                    track: same_track,
                    scene: same_scene,
                    before: joint,
                    after: newer,
                },
            ) if (track, scene) == (same_track, same_scene) && after == joint => {
                Some(Change::ClipLaunch {
                    track: *track,
                    scene: *scene,
                    before: *before,
                    after: *newer,
                })
            }
            (
                Self::ClipAudio {
                    track,
                    at,
                    before,
                    after,
                },
                Self::ClipAudio {
                    track: same_track,
                    at: same_at,
                    before: joint,
                    after: newer,
                },
            ) if (track, at) == (same_track, same_at) && after == joint => {
                Some(Change::ClipAudio {
                    track: *track,
                    at: *at,
                    before: before.clone(),
                    after: newer.clone(),
                })
            }
            (
                Self::ClipLength {
                    track,
                    at,
                    before,
                    after,
                },
                Self::ClipLength {
                    track: same_track,
                    at: same_at,
                    before: joint,
                    after: newer,
                },
            ) if (track, at) == (same_track, same_at) && after.same_bits(joint) => {
                Some(Change::ClipLength {
                    track: *track,
                    at: *at,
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
            Self::ClipLaunch { .. } | Self::ClipLength { .. } => 0,
            Self::ClipAudio { before, after, .. } => {
                2 * size_of::<AudioClip>() + before.heap_bytes() + after.heap_bytes()
            }
            Self::Slot { before, after, .. } => [before, after]
                .into_iter()
                .flatten()
                .map(|clip| size_of::<Clip>() + clip_heap_bytes(clip))
                .sum(),
        }
    }
}
