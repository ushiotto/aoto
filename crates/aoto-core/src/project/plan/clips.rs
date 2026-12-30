//! クリップの中身と、置き場所の編集。

use crate::assets::Asset;
use crate::audio_clip::{check_start_frame, natural_beats, AudioClip, FrameSpan};
use crate::command::family::{ClipContents, ClipPlaces};
use crate::command::CommandError;
use crate::history::Change;
use crate::ids::{ClipRef, IdAllocator};
use crate::launch::ClipLaunchSettings;
use crate::names::tidy_name;
use crate::project::{check_clip_length, Clip, ClipContent, Project};
use crate::routing::TrackRole;

impl Project {
    pub(super) fn plan_clip_contents(
        &self,
        command: ClipContents<'_>,
        ids: &mut IdAllocator,
    ) -> Result<Vec<Change>, CommandError> {
        match command {
            ClipContents::ClipSet { track, scene, name } => {
                let (track_index, scene_index) = self.slot_index(*track, ClipRef::Scene(*scene))?;
                if self.track(*track)?.role == TrackRole::Audio {
                    return Err(CommandError::NeedsInstrumentTrack { track: *track });
                }
                let clip = Clip::empty(ids.allocate()?, name);
                Ok(self.reslot(track_index, scene_index, Some(clip)))
            }
            ClipContents::ClipSetAudio {
                track,
                scene,
                asset,
                name,
            } => {
                self.empty_audio_slot(*track, *scene)?;
                let (track_index, scene_index) = self.slot_index(*track, ClipRef::Scene(*scene))?;
                let (_, Asset { id, source }) = self.asset_position(*asset)?;
                let clip = Clip {
                    id: ids.allocate()?,
                    name: (name.clone()).unwrap_or_else(|| tidy_name(&source.name, "")),
                    length_beats: natural_beats(source, self.tempo),
                    launch: ClipLaunchSettings::default(),
                    content: ClipContent::Audio(AudioClip::whole(*id, source)),
                    envelopes: Vec::new(),
                };
                Ok(self.reslot(track_index, scene_index, Some(clip)))
            }
            ClipContents::ClipSetRegion {
                track,
                scene,
                start,
                end,
            } => self.resound(*track, *scene, |audio, source| {
                audio.region = FrameSpan {
                    start: *start,
                    end: *end,
                };
                audio.region.check(source.frames)
            }),
            ClipContents::ClipSetStart {
                track,
                scene,
                frame,
            } => self.resound(*track, *scene, |audio, source| {
                audio.start = *frame;
                check_start_frame(*frame, source.frames)
            }),
            ClipContents::ClipSetLoop {
                track,
                scene,
                start,
                end,
            } => self.resound(*track, *scene, |audio, source| {
                audio.loop_span = FrameSpan {
                    start: *start,
                    end: *end,
                };
                audio.loop_span.check(source.frames)
            }),
            ClipContents::ClipSetLoopEnabled {
                track,
                scene,
                enabled,
            } => self.resound(*track, *scene, |audio, _| {
                audio.looping = *enabled;
                Ok(())
            }),
            ClipContents::ClipSetSound {
                track,
                scene,
                param,
                value,
            } => self.resound(*track, *scene, |audio, _| {
                *audio.value_mut(*param) = param.accept(*value)?;
                Ok(())
            }),
        }
    }

    pub(super) fn plan_clip_places(
        &self,
        command: ClipPlaces<'_>,
        ids: &mut IdAllocator,
    ) -> Result<Vec<Change>, CommandError> {
        match command {
            ClipPlaces::ClipClear { track, scene } => {
                let (track_index, scene_index) = self.slot_index(*track, *scene)?;
                Ok(self.reslot(track_index, scene_index, None))
            }
            ClipPlaces::ClipMove {
                track,
                scene,
                to_track,
                to_scene,
            } => self.move_clip((*track, *scene), (*to_track, *to_scene)),
            ClipPlaces::ClipCopy {
                track,
                scene,
                to_track,
                to_scene,
            } => {
                let (track_index, _, clip) = self.slot_position(*track, *scene)?;
                let to = self.vacant(clip.content.role(), *to_track, *to_scene)?;
                self.replicate(clip, track_index == to.0, to, ids)
            }
            ClipPlaces::ClipDuplicate { track, scene } => {
                let (track_index, scene_index, clip) = self.slot_position(*track, *scene)?;
                let slots = self.track(*track)?.clips.iter().enumerate();
                let mut below = slots.skip(scene_index + 1);
                let empty = below.find(|(_, slot)| slot.is_none());
                let (free, _) = empty.ok_or(CommandError::NoEmptySlotBelow {
                    track: *track,
                    scene: *scene,
                })?;
                self.replicate(clip, true, (track_index, free), ids)
            }
            ClipPlaces::ClipSetLength {
                track,
                scene,
                beats,
            } => {
                check_clip_length(*beats)?;
                let (track_index, at, clip) = self.clip_position(*track, *scene)?;
                let track = track_index + 1;
                // はみ出すノートを、後ろから順に消してから、長さを変える。
                let dropped = clip.notes().iter().enumerate().rev();
                let mut changes: Vec<Change> = dropped
                    .filter(|(_, note)| note.start >= *beats)
                    .map(|(index, note)| Change::NoteRemoved {
                        track,
                        at,
                        note: index + 1,
                        value: note.clone(),
                    })
                    .collect();
                changes.push(Change::ClipLength {
                    track,
                    at,
                    before: clip.length_beats,
                    after: *beats,
                });
                Ok(changes)
            }
        }
    }
}
