//! クリップの中身と、置き場所の編集。

use crate::assets::Asset;
use crate::audio_clip::{check_start_frame, natural_beats, AudioClip, FrameSpan};
use crate::change::Change;
use crate::command::family::{ClipContents, ClipPlaces};
use crate::command::CommandError;
use crate::envelope::Envelope;
use crate::ids::{ClipRef, IdAllocator, SceneRef, TrackRef};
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
                    length_beats: natural_beats(source, self.tempo_at_start()),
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
                let (track_index, at, clip) = self.clip_position(*track, *scene)?;
                check_clip_length(&clip.content, *beats)?;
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

    /// クリップを、空いているスロットへ移す変更。
    ///
    /// 同じトラックの中なら、クリップを名指しするフォローアクションはそのまま残す。途中の状態でも「いないクリップを
    /// 名指ししない」ように、消すときと同じく先に外し、移したあとに戻す。
    fn move_clip(
        &self,
        (track, scene): (TrackRef, ClipRef),
        (to_track, to_scene): (TrackRef, SceneRef),
    ) -> Result<Vec<Change>, CommandError> {
        let (track_index, scene_index, clip) = self.slot_position(track, scene)?;
        let (new_track, new_scene) = self.vacant(clip.content.role(), to_track, to_scene)?;
        let same_track = track_index == new_track;
        let mut changes = self.reslot(track_index, scene_index, None);
        let mut names = Vec::new();
        for change in &changes {
            if let Change::ClipLaunch {
                track,
                scene,
                before,
                after,
            } = change
            {
                names.push(Change::ClipLaunch {
                    track: *track,
                    scene: *scene,
                    before: *after,
                    after: *before,
                });
            }
        }
        let moved = Clip {
            launch: clip.launch.renamed(clip.id, clip.id, same_track),
            envelopes: self.fitting(clip, new_track),
            ..clip.clone()
        };
        changes.extend(self.reslot(new_track, new_scene, Some(moved)));
        if same_track {
            changes.extend(names);
        }
        Ok(changes)
    }

    /// `clip` の写しを、空いているスロット (0 始まりの `to_track` と `to_scene`) に置く変更。
    fn replicate(
        &self,
        clip: &Clip,
        same_track: bool,
        (to_track, to_scene): (usize, usize),
        ids: &mut IdAllocator,
    ) -> Result<Vec<Change>, CommandError> {
        let mut copy = clip.replica(ids)?;
        copy.launch = clip.launch.renamed(clip.id, copy.id, same_track);
        copy.envelopes = self.fitting(clip, to_track);
        Ok(self.reslot(to_track, to_scene, Some(copy)))
    }

    /// `clip` のエンベロープのうち、トラック `to` (0 始まり) に先のあるもの。
    fn fitting(&self, clip: &Clip, to: usize) -> Vec<Envelope> {
        let to = self.tracks.get(to);
        to.map_or_else(Vec::new, |to| to.fitting(clip))
    }
}
