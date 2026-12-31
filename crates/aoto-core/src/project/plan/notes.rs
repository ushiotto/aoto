//! ノートの編集。

use crate::change::Change;
use crate::command::family::{Notes, SeveralNotes};
use crate::command::CommandError;
use crate::ids::{ClipRef, IdAllocator, NoteRef, TrackRef};
use crate::notes::{louder, shifted, Quantize};
use crate::project::checks::{check_length, check_pitch, check_start};
use crate::project::find::position_of;
use crate::project::{check_note_count, check_velocity, Clip, ClipContent, Note, Project};
use crate::song::ClipAt;
use std::sync::Arc;

impl Project {
    pub(super) fn plan_notes(
        &self,
        command: Notes<'_>,
        ids: &mut IdAllocator,
    ) -> Result<Vec<Change>, CommandError> {
        match command {
            Notes::NoteAdd {
                track,
                scene,
                pitch,
                start,
                length,
                velocity,
            } => {
                let (track_index, at, clip, notes) = self.notes_position(*track, *scene)?;
                check_pitch(*pitch)?;
                check_velocity(*velocity)?;
                check_start(*start, clip.length_beats)?;
                check_length(*length)?;
                check_note_count(notes.len() + 1)?;
                Ok(vec![Change::NoteAdded {
                    track: track_index + 1,
                    at,
                    note: notes.len() + 1,
                    value: Note {
                        id: ids.allocate()?,
                        pitch: *pitch,
                        start: *start,
                        length: *length,
                        velocity: *velocity,
                        stem: None,
                    },
                }])
            }
            Notes::NoteRemove { track, scene, note } => {
                let (track_index, at, _, notes) = self.notes_position(*track, *scene)?;
                let index = note_index(notes, *note)?;
                let value = notes.get(index).ok_or(CommandError::NoSuchNote(*note))?;
                Ok(vec![Change::NoteRemoved {
                    track: track_index + 1,
                    at,
                    note: index + 1,
                    value: value.clone(),
                }])
            }
            Notes::NoteMove {
                track,
                scene,
                note,
                pitch,
                start,
            } => self.renote(
                (*track, *scene, *note),
                |clip| {
                    check_pitch(*pitch)?;
                    check_start(*start, clip.length_beats)
                },
                |target| {
                    target.pitch = *pitch;
                    target.start = *start;
                },
            ),
            Notes::NoteSetLength {
                track,
                scene,
                note,
                length,
            } => self.renote(
                (*track, *scene, *note),
                |_| check_length(*length),
                |target| target.length = *length,
            ),
            Notes::NoteSetVelocity {
                track,
                scene,
                note,
                velocity,
            } => self.renote(
                (*track, *scene, *note),
                |_| check_velocity(*velocity),
                |target| target.velocity = *velocity,
            ),
            Notes::NotesClear { track, scene } => {
                let (track_index, at, clip, _) = self.notes_position(*track, *scene)?;
                // ノートの並びを写してから空にすると、写した容量が残る (履歴の大きさに数えられないメモリになる)。
                let cleared = Clip {
                    id: clip.id,
                    name: clip.name.clone(),
                    length_beats: clip.length_beats,
                    launch: clip.launch,
                    content: ClipContent::Notes(Arc::default()),
                    envelopes: clip.envelopes.clone(),
                };
                Ok(vec![match at {
                    ClipAt::Scene(scene) => Change::Slot {
                        track: track_index + 1,
                        scene,
                        before: Some(Box::new(clip.clone())),
                        after: Some(Box::new(cleared)),
                    },
                    ClipAt::Clip(id) => self.arrange_replace(*track, id, cleared)?,
                }])
            }
        }
    }

    pub(super) fn plan_several_notes(
        &self,
        command: SeveralNotes<'_>,
        ids: &mut IdAllocator,
    ) -> Result<Vec<Change>, CommandError> {
        match command {
            SeveralNotes::NotesMove {
                track,
                scene,
                notes,
                beats,
                pitch,
            } => self.notes_edited((*track, *scene, notes), |note| {
                shifted(note, *beats, *pitch)
            }),
            SeveralNotes::NotesStretch {
                track,
                scene,
                notes,
                beats,
            } => self.notes_edited((*track, *scene, notes), |note| Note {
                length: note.length + beats,
                ..note.clone()
            }),
            SeveralNotes::NotesVelocity {
                track,
                scene,
                notes,
                by,
            } => self.notes_edited((*track, *scene, notes), |note| louder(note, *by)),
            SeveralNotes::NotesRemove {
                track,
                scene,
                notes,
            } => self.notes_removed((*track, *scene, notes)),
            SeveralNotes::NotesCopy {
                track,
                scene,
                notes,
                beats,
                pitch,
            } => self.notes_copied((*track, *scene, notes), (*beats, *pitch), ids),
            SeveralNotes::NotesAdd {
                track,
                scene,
                notes,
            } => self.notes_added((*track, *scene), notes, ids),
            SeveralNotes::NotesQuantize {
                track,
                scene,
                notes,
                grid,
                amount,
                ends,
            } => {
                let quantize = Quantize {
                    grid: *grid,
                    amount: *amount,
                    ends: *ends,
                };
                self.notes_quantized((*track, *scene, notes), quantize)
            }
            SeveralNotes::NotesTransform {
                track,
                scene,
                notes,
                how,
            } => self.notes_transformed((*track, *scene, notes), *how),
        }
    }

    /// ノート 1 つの値を `set` で書き換える変更。`check` は、ノートが見つかったあとに値を確かめる。
    fn renote(
        &self,
        (track, scene, note): (TrackRef, ClipRef, NoteRef),
        check: impl FnOnce(&Clip) -> Result<(), CommandError>,
        set: impl FnOnce(&mut Note),
    ) -> Result<Vec<Change>, CommandError> {
        let (track_index, at, clip, notes) = self.notes_position(track, scene)?;
        let index = note_index(notes, note)?;
        let before = notes.get(index).ok_or(CommandError::NoSuchNote(note))?;
        check(clip)?;
        let mut after = before.clone();
        set(&mut after);
        Ok(vec![Change::Note {
            track: track_index + 1,
            at,
            note: index + 1,
            before: before.clone(),
            after,
        }])
    }
}

fn note_index(notes: &[Note], note: NoteRef) -> Result<usize, CommandError> {
    position_of(notes, note).ok_or(CommandError::NoSuchNote(note))
}
