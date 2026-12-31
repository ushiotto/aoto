//! トラックと、音の行き先の変更。

use crate::change::bit;
use crate::change::checks::{
    check_asset_exists, check_clip_asset, check_slot_asset, check_track_follows,
    check_track_targets, keep_histories, keep_mapped, keep_routed,
};
use crate::change::family::Tracks;
use crate::change::find::{broken, carry, insertion, position, track_at, track_by_id};
use crate::change::sizes::{clip_heap_bytes, lfo_bytes, pad_bytes, placement_bytes, racks_bytes};
use crate::change::{Change, Direction};
use crate::command::CommandError;
use crate::devices::Device;
use crate::envelope::Envelope;
use crate::ids::TrackId;
use crate::pads::{check_pad_chains, check_pads};
use crate::project::{
    check_clip, check_devices, check_track_count, Clip, Project, SameBits, Track,
};
use crate::routing::TrackSend;
use crate::song::{check_placement_count, check_song};

impl Tracks<'_> {
    /// [`Change::apply`]
    pub(super) fn apply(
        self,
        project: &mut Project,
        direction: Direction,
    ) -> Result<(), CommandError> {
        use Direction::{Back, Forward};
        match (self, direction) {
            (Self::TrackMoved { from, to }, _) => {
                let (from, to) = direction.pick(from, to);
                let count = project.tracks.len();
                let from = position(*from, count, "track")?;
                let to = position(*to, count, "track")?;
                carry(&mut project.tracks, from, to);
                Ok(())
            }
            (Self::TrackAdded { track, value }, Forward)
            | (Self::TrackRemoved { track, value }, Back) => insert_track(project, *track, value),
            (Self::TrackAdded { track, value }, Back)
            | (Self::TrackRemoved { track, value }, Forward) => {
                remove_track(project, *track, value)
            }
            (
                Self::TrackName {
                    track,
                    before,
                    after,
                },
                _,
            ) => {
                let (from, to) = direction.pick(before, after);
                let target = track_at(project, *track)?;
                if target.name != *from {
                    return Err(broken(format!(
                        "the name of track {track} is not the one that was recorded"
                    )));
                }
                target.name.clone_from(to);
                Ok(())
            }
            (
                Self::Output {
                    track_id,
                    before,
                    after,
                },
                _,
            ) => {
                let (from, to) = direction.pick(before, after);
                let output = &mut track_by_id(project, *track_id)?.output;
                if output != from {
                    return Err(broken(format!(
                        "the output of track {track_id} is not the one that was recorded"
                    )));
                }
                *output = *to;
                keep_routed(project, |project| {
                    if let Ok(track) = track_by_id(project, *track_id) {
                        track.output = *from;
                    }
                })
            }
            (
                Self::Send {
                    track_id,
                    to: target,
                    before,
                    after,
                },
                _,
            ) => {
                let (from, to) = direction.pick(before, after);
                let track = track_by_id(project, *track_id)?;
                let of = |send: &Option<TrackSend>| send.is_none_or(|send| send.to == *target);
                if track.send_to(*target) != from.as_ref() || !of(from) || !of(to) {
                    return Err(broken(format!(
                        "the send of track {track_id} to {target} is not the one that was recorded"
                    )));
                }
                put_send(&mut track.sends, *target, *to);
                let revert = |project: &mut Project| {
                    if let Ok(track) = track_by_id(project, *track_id) {
                        put_send(&mut track.sends, *target, *from);
                    }
                };
                if to.is_none() {
                    if let Err(error) = check_track_targets(track_by_id(project, *track_id)?) {
                        revert(project);
                        return Err(error);
                    }
                    keep_mapped(project, revert)?;
                }
                keep_routed(project, revert)
            }
        }
    }

    /// [`Change::changes_nothing`]
    pub(super) fn changes_nothing(self) -> bool {
        match self {
            Self::TrackName { before, after, .. } => before == after,
            Self::TrackMoved { from, to } => from == to,
            Self::Output { before, after, .. } => before == after,
            Self::Send { before, after, .. } => before == after,
            Self::TrackAdded { .. } | Self::TrackRemoved { .. } => false,
        }
    }

    /// [`Change::touched`]
    pub(super) fn touched(self) -> Option<u16> {
        match self {
            Self::TrackName { before, after, .. } => Some(bit(before != after, 0)),
            Self::Output { before, after, .. } => Some(bit(before != after, 0)),
            // 量と、前からかあとからかは、別のパラメータ。作る・消すのは、値の書き換えではない。
            Self::Send { before, after, .. } => {
                let (before, after) = (before.as_ref()?, after.as_ref()?);
                let louder = !before.level_db.same_bits(&after.level_db);
                Some(bit(louder, 0) | bit(before.pre != after.pre, 1))
            }
            Self::TrackAdded { .. } | Self::TrackRemoved { .. } | Self::TrackMoved { .. } => None,
        }
    }

    /// [`Change::followed_by`]
    pub(super) fn followed_by(self, next: Self) -> Option<Change> {
        match (self, next) {
            (
                Self::TrackName {
                    track,
                    before,
                    after,
                },
                Self::TrackName {
                    track: same,
                    before: joint,
                    after: newer,
                },
            ) if track == same && after == joint => Some(Change::TrackName {
                track: *track,
                before: before.clone(),
                after: newer.clone(),
            }),
            (
                Self::Output {
                    track_id,
                    before,
                    after,
                },
                Self::Output {
                    track_id: same_track,
                    before: joint,
                    after: newer,
                },
            ) if track_id == same_track && after == joint => Some(Change::Output {
                track_id: *track_id,
                before: *before,
                after: *newer,
            }),
            (
                Self::Send {
                    track_id,
                    to,
                    before,
                    after,
                },
                Self::Send {
                    track_id: same_track,
                    to: same_to,
                    before: joint,
                    after: newer,
                },
            ) if (track_id, to) == (same_track, same_to) && after == joint => Some(Change::Send {
                track_id: *track_id,
                to: *to,
                before: *before,
                after: *newer,
            }),
            _ => None,
        }
    }

    /// [`Change::bytes`] のうち、ヒープのぶん。
    pub(super) fn heap_bytes(self) -> usize {
        match self {
            Self::TrackMoved { .. } | Self::Output { .. } | Self::Send { .. } => 0,
            Self::TrackAdded { value, .. } | Self::TrackRemoved { value, .. } => track_bytes(value),
            Self::TrackName { before, after, .. } => before.len() + after.len(),
        }
    }
}

fn insert_track(project: &mut Project, track: usize, value: &Track) -> Result<(), CommandError> {
    let index = insertion(track, project.tracks.len(), "track")?;
    check_track_count(project.tracks.len() + 1)?;
    value.check_role(project.scenes.len()).map_err(broken)?;
    check_devices(value)?;
    check_pads(value.role.has_instrument(), &value.pads)?;
    check_pad_chains(&value.racks, &value.pads)?;
    value.strip.check()?;
    for clip in value.clips.iter().flatten() {
        check_clip(clip)?;
    }
    check_song(value)
        .map_err(|(number, problem)| broken(format!("placement {number}: {problem}")))?;
    check_placement_count(project.placements() + value.song.len())?;
    check_track_follows(value)?;
    check_track_targets(value)?;
    let devices = value.devices.iter();
    for (slot, asset) in devices.flat_map(|own| own.settings.assets()) {
        check_slot_asset(project, slot, asset)?;
    }
    for asset in value.pads.iter().filter_map(|own| own.sample) {
        check_asset_exists(project, asset)?;
    }
    for clip in value.every_clip() {
        check_clip_asset(project, clip)?;
    }
    project.tracks.insert(index, value.clone());
    let remove = |project: &mut Project| {
        project.tracks.remove(index);
    };
    keep_histories(project, remove)?;
    keep_routed(project, remove)
}

fn remove_track(project: &mut Project, track: usize, value: &Track) -> Result<(), CommandError> {
    let index = position(track, project.tracks.len(), "track")?;
    if project.tracks.get(index) != Some(value) {
        return Err(broken(format!(
            "track {track} is not the one that was recorded"
        )));
    }
    let removed = project.tracks.remove(index);
    let back = removed.clone();
    keep_mapped(project, |project| project.tracks.insert(index, back))?;
    keep_routed(project, |project| project.tracks.insert(index, removed))
}

/// センドを、宛先の ID の順のまま入れ替える。
fn put_send(sends: &mut Vec<TrackSend>, to: TrackId, send: Option<TrackSend>) {
    sends.retain(|own| own.to != to);
    if let Some(send) = send {
        let at = sends.partition_point(|own| own.to < send.to);
        sends.insert(at, send);
    }
}

fn track_bytes(track: &Track) -> usize {
    let clips: usize = track.clips.iter().flatten().map(clip_heap_bytes).sum();
    size_of::<Track>()
        + track.name.len()
        + track.devices.len() * size_of::<Device>()
        + racks_bytes(&track.racks)
        + track.pads.iter().map(pad_bytes).sum::<usize>()
        + track.sends.len() * size_of::<TrackSend>()
        + track.lfos.iter().map(lfo_bytes).sum::<usize>()
        + track.clips.len() * size_of::<Option<Clip>>()
        + clips
        + track.song.iter().map(placement_bytes).sum::<usize>()
        + size_of_val(track.lines.as_slice())
        + track.lines.iter().map(Envelope::heap_bytes).sum::<usize>()
}
