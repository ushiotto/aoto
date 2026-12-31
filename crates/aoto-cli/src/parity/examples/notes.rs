//! シーンとクリップとノート。

use super::*;

pub(crate) fn notes() -> Vec<(Request, bool)> {
    let track: TrackRef = 1.into();
    let scene = 1.into();
    let clip: ClipRef = 1.into();
    let note = 1.into();
    let one = vec![
        ok(Command::SceneAdd {
            name: "Intro".to_owned(),
        }),
        ok(Command::ClipSet {
            track,
            scene,
            name: "A".to_owned(),
        }),
        (
            Request::ClipDetail {
                track: 1.into(),
                scene: 1.into(),
            },
            true,
        ),
        ok(Command::ClipSetLength {
            track,
            scene: clip,
            beats: 8.0,
        }),
        ok(note_add()),
        ok(Command::NoteMove {
            track,
            scene: clip,
            note,
            pitch: 62,
            start: 1.0,
        }),
        ok(Command::NoteSetLength {
            track,
            scene: clip,
            note,
            length: 2.0,
        }),
        ok(Command::NoteSetVelocity {
            track,
            scene: clip,
            note,
            velocity: 90,
        }),
        ok(Command::NoteRemove {
            track,
            scene: clip,
            note,
        }),
        ok(note_add()),
    ];
    one.into_iter().chain(several()).collect()
}

/// いくつものノートをまとめて (続き)。番号と ID を混ぜても、すべてでも。
fn several() -> Vec<(Request, bool)> {
    let track: TrackRef = 1.into();
    let clip: ClipRef = 1.into();
    vec![
        ok(note_add()),
        ok(Command::NotesMove {
            track,
            scene: clip,
            notes: "1,2".parse().expect("notes"),
            beats: 1.5,
            pitch: -12,
        }),
        no(Command::NotesMove {
            track,
            scene: clip,
            notes: NotesRef::All,
            beats: -2.0,
            pitch: 0,
        }),
        ok(Command::NotesStretch {
            track,
            scene: clip,
            notes: NotesRef::All,
            beats: -0.25,
        }),
        no(Command::NotesStretch {
            track,
            scene: clip,
            notes: NotesRef::All,
            beats: -1.0,
        }),
        ok(Command::NotesVelocity {
            track,
            scene: clip,
            notes: NotesRef::All,
            by: -20,
        }),
        no(Command::NotesVelocity {
            track,
            scene: clip,
            notes: NotesRef::All,
            by: 100,
        }),
        no(Command::NotesRemove {
            track,
            scene: clip,
            notes: "1,1".parse().expect("notes"),
        }),
        ok(Command::NotesRemove {
            track,
            scene: clip,
            notes: "2".parse().expect("notes"),
        }),
        // 残りは 1 つ。隣に写し、2 つ足し、寄せる。
        ok(Command::NotesCopy {
            track,
            scene: clip,
            notes: NotesRef::All,
            beats: 1.0,
            pitch: 7,
        }),
        no(Command::NotesCopy {
            track,
            scene: clip,
            notes: NotesRef::All,
            beats: 99.0,
            pitch: 0,
        }),
        ok(Command::NotesAdd {
            track,
            scene: clip,
            notes: ["60:0.1:0.5", "62:0.6:0.5:90"]
                .map(|own| own.parse().expect("note"))
                .into(),
        }),
        no(Command::NotesAdd {
            track,
            scene: clip,
            notes: Vec::new(),
        }),
        ok(Command::NotesQuantize {
            track,
            scene: clip,
            notes: NotesRef::All,
            grid: QuantizeGrid::EighthTriplet,
            amount: 0.5,
            ends: true,
        }),
        no(Command::NotesQuantize {
            track,
            scene: clip,
            notes: NotesRef::All,
            grid: QuantizeGrid::Sixteenth,
            amount: 1.5,
            ends: false,
        }),
        ok(Command::NotesTransform {
            track,
            scene: clip,
            notes: NotesRef::All,
            how: NoteTransform::Reverse,
        }),
        no(Command::NotesTransform {
            track,
            scene: clip,
            notes: "1,1".parse().expect("notes"),
            how: NoteTransform::Double,
        }),
        ok(Command::NotesClear { track, scene: clip }),
        no(Command::NotesRemove {
            track,
            scene: clip,
            notes: NotesRef::All,
        }),
    ]
}
