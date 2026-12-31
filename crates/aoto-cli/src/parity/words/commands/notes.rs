//! ノートのコマンドの、CLI での書き方。

use super::*;

use aoto_core::family::{Notes, SeveralNotes};

pub(crate) fn notes(command: Notes<'_>) -> Line {
    match command {
        Notes::NoteAdd {
            track,
            scene,
            pitch,
            start,
            length,
            velocity,
        } => (
            "note-add",
            vec![
                s(track),
                s(scene),
                s(pitch),
                s(start),
                s(length),
                s(velocity),
            ],
        ),
        Notes::NoteRemove { track, scene, note } => {
            ("note-remove", vec![s(track), s(scene), s(note)])
        }
        Notes::NoteMove {
            track,
            scene,
            note,
            pitch,
            start,
        } => (
            "note-move",
            vec![s(track), s(scene), s(note), s(pitch), s(start)],
        ),
        Notes::NoteSetLength {
            track,
            scene,
            note,
            length,
        } => (
            "note-set-length",
            vec![s(track), s(scene), s(note), s(length)],
        ),
        Notes::NoteSetVelocity {
            track,
            scene,
            note,
            velocity,
        } => (
            "note-set-velocity",
            vec![s(track), s(scene), s(note), s(velocity)],
        ),
        Notes::NotesClear { track, scene } => ("notes-clear", vec![s(track), s(scene)]),
    }
}

pub(crate) fn several_notes(command: SeveralNotes<'_>) -> Line {
    match command {
        SeveralNotes::NotesMove {
            track,
            scene,
            notes,
            beats: _,
            pitch: _,
        } => ("notes-move", vec![s(track), s(scene), s(notes)]),
        SeveralNotes::NotesStretch {
            track,
            scene,
            notes,
            beats,
        } => (
            "notes-stretch",
            vec![s(track), s(scene), s(notes), s(beats)],
        ),
        SeveralNotes::NotesVelocity {
            track,
            scene,
            notes,
            by,
        } => ("notes-velocity", vec![s(track), s(scene), s(notes), s(by)]),
        SeveralNotes::NotesRemove {
            track,
            scene,
            notes,
        } => ("notes-remove", vec![s(track), s(scene), s(notes)]),
        SeveralNotes::NotesCopy {
            track,
            scene,
            notes,
            beats: _,
            pitch: _,
        } => ("notes-copy", vec![s(track), s(scene), s(notes)]),
        SeveralNotes::NotesAdd {
            track,
            scene,
            notes,
        } => (
            "notes-add",
            [s(track), s(scene)]
                .into_iter()
                .chain(notes.iter().map(s))
                .collect(),
        ),
        SeveralNotes::NotesQuantize {
            track,
            scene,
            notes,
            grid,
            amount: _,
            ends: _,
        } => (
            "notes-quantize",
            vec![s(track), s(scene), s(notes), s(grid)],
        ),
        SeveralNotes::NotesTransform {
            track,
            scene,
            notes,
            how,
        } => (
            "notes-transform",
            vec![s(track), s(scene), s(notes), s(how)],
        ),
    }
}
