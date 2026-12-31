//! ノートの変更。

use crate::change::bit;
use crate::change::family::Notes;
use crate::change::find::{broken, insertion, position};
use crate::change::places::{clip_at, Places};
use crate::change::{Change, Direction};
use crate::command::CommandError;
use crate::project::{check_note, check_note_count, Note, Project, SameBits};
use crate::song::ClipAt;

impl Notes<'_> {
    /// [`Change::apply`]
    pub(super) fn apply(
        self,
        project: &mut Project,
        places: &mut Places,
        direction: Direction,
    ) -> Result<(), CommandError> {
        use Direction::{Back, Forward};
        match (self, direction) {
            (
                Self::NoteAdded {
                    track,
                    at,
                    note,
                    value,
                },
                Forward,
            )
            | (
                Self::NoteRemoved {
                    track,
                    at,
                    note,
                    value,
                },
                Back,
            ) => insert_note(project, places, (*track, *at, *note), value),
            (
                Self::NoteAdded {
                    track,
                    at,
                    note,
                    value,
                },
                Back,
            )
            | (
                Self::NoteRemoved {
                    track,
                    at,
                    note,
                    value,
                },
                Forward,
            ) => remove_note(project, places, (*track, *at, *note), value),
            (
                Self::Note {
                    track,
                    at,
                    note,
                    before,
                    after,
                },
                _,
            ) => {
                let (from, to) = direction.pick(before, after);
                let clip = clip_at(project, places, *track, *at)?;
                let length_beats = clip.length_beats;
                let notes = clip.notes_mut().ok_or_else(no_notes)?;
                let index = position(*note, notes.len(), "note")?;
                let recorded =
                    |target: &Note| target == from && (from.id, from.stem) == (to.id, to.stem);
                if !notes.get(index).is_some_and(recorded) {
                    return Err(broken(format!(
                        "note {note} of track {track} / {at} is not the one that was recorded"
                    )));
                }
                check_note(to, length_beats)?;
                let target = notes
                    .get_mut(index)
                    .ok_or_else(|| broken(format!("there is no note {note}")))?;
                target.clone_from(to);
                Ok(())
            }
        }
    }

    /// [`Change::changes_nothing`]
    pub(super) fn changes_nothing(self) -> bool {
        match self {
            Self::Note { before, after, .. } => before == after,
            Self::NoteAdded { .. } | Self::NoteRemoved { .. } => false,
        }
    }

    /// [`Change::touched`]
    pub(super) fn touched(self) -> Option<u16> {
        match self {
            Self::Note { before, after, .. } => {
                let Note {
                    id,
                    pitch,
                    start,
                    length,
                    velocity,
                    stem,
                } = before;
                let moved = *pitch != after.pitch || !start.same_bits(&after.start);
                (*id == after.id && *stem == after.stem).then_some(
                    bit(moved, 0)
                        | bit(!length.same_bits(&after.length), 1)
                        | bit(*velocity != after.velocity, 2),
                )
            }
            Self::NoteAdded { .. } | Self::NoteRemoved { .. } => None,
        }
    }

    /// [`Change::followed_by`]
    pub(super) fn followed_by(self, next: Self) -> Option<Change> {
        match (self, next) {
            (
                Self::Note {
                    track,
                    at,
                    note,
                    before,
                    after,
                },
                Self::Note {
                    track: same_track,
                    at: same_at,
                    note: same_note,
                    before: joint,
                    after: newer,
                },
            ) if (track, at, note) == (same_track, same_at, same_note) && after == joint => {
                Some(Change::Note {
                    track: *track,
                    at: *at,
                    note: *note,
                    before: before.clone(),
                    after: newer.clone(),
                })
            }
            _ => None,
        }
    }

    /// [`Change::bytes`] のうち、ヒープのぶん。
    pub(super) fn heap_bytes(self) -> usize {
        match self {
            Self::NoteAdded { .. } | Self::NoteRemoved { .. } | Self::Note { .. } => 0,
        }
    }
}

/// ノートの変更が、オーディオのクリップを指している。
fn no_notes() -> CommandError {
    broken("an audio clip has no notes")
}

fn insert_note(
    project: &mut Project,
    places: &mut Places,
    (track, at, note): (usize, ClipAt, usize),
    value: &Note,
) -> Result<(), CommandError> {
    let clip = clip_at(project, places, track, at)?;
    let length_beats = clip.length_beats;
    let notes = clip.notes_mut().ok_or_else(no_notes)?;
    let index = insertion(note, notes.len(), "note")?;
    check_note_count(notes.len() + 1)?;
    check_note(value, length_beats)?;
    notes.insert(index, value.clone());
    Ok(())
}

fn remove_note(
    project: &mut Project,
    places: &mut Places,
    (track, at, note): (usize, ClipAt, usize),
    value: &Note,
) -> Result<(), CommandError> {
    let clip = clip_at(project, places, track, at)?;
    let notes = clip.notes_mut().ok_or_else(no_notes)?;
    let index = position(note, notes.len(), "note")?;
    if notes.get(index) != Some(value) {
        return Err(broken(format!(
            "note {note} of track {track} / {at} is not the one that was recorded"
        )));
    }
    notes.remove(index);
    Ok(())
}
