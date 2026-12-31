//! 分けた配置のノートが、もとの名前を持ち続けること (#408)。鳴っている声と、ハットの雑音は、この名前で決まる。

#![cfg(test)]

use std::collections::BTreeSet;

use aoto_core::{ClipId, Command, NoteId, PlacementRef, Session};

fn run(session: &mut Session, commands: &[Command]) {
    for command in commands {
        session.dispatch(command).expect("edit");
    }
}

fn split(placement: PlacementRef, beats: f64) -> Command {
    Command::ArrangeSplit {
        track: 1.into(),
        placement,
        at: beats.into(),
    }
}

fn remove(placement: PlacementRef) -> Command {
    Command::ArrangeRemove {
        track: 1.into(),
        placement,
    }
}

/// ノート 2 つのクリップを 1 つ、曲の頭から 16 拍。
fn stage() -> Session {
    let mut session = Session::default();
    let note = |pitch, start| Command::NoteAdd {
        track: 1.into(),
        scene: 1.into(),
        pitch,
        start,
        length: 0.5,
        velocity: 100,
    };
    let (track, scene) = (1.into(), 1.into());
    let commands = [
        Command::TrackAdd { name: "a".into() },
        Command::SceneAdd { name: "s".into() },
        Command::ClipSet {
            track,
            scene,
            name: "c".into(),
        },
        note(60, 0.0),
        note(64, 1.0),
        Command::ArrangeAdd {
            track,
            scene: 1.into(),
            start: 0.0.into(),
            length: Some(16.0),
        },
    ];
    run(&mut session, &commands);
    session
}

/// トラック `track` の、配置ごとのノートの ID と名前。
fn notes(session: &Session, track: usize) -> Vec<Vec<(NoteId, NoteId)>> {
    let song = &session.project().tracks[track].song;
    let named = |own: &aoto_core::Placement| {
        let notes = own.clip.notes().iter();
        notes.map(|note| (note.id, note.name())).collect()
    };
    song.iter().map(named).collect()
}

fn names(notes: &[(NoteId, NoteId)]) -> Vec<NoteId> {
    notes.iter().map(|own| own.1).collect()
}

#[test]
fn a_right_part_keeps_the_names_of_the_first_whole_through_splits_edits_and_undo() {
    let mut session = stage();
    let whole = names(&notes(&session, 0)[0]);
    let before = session.project().clone();
    run(&mut session, &[split(1.into(), 8.0), split(2.into(), 12.0)]);
    let parts = notes(&session, 0);
    assert_eq!(parts.len(), 3);
    let ids: BTreeSet<NoteId> = parts.iter().flatten().map(|own| own.0).collect();
    assert_eq!(ids.len(), 6, "ID は、どれも自分のもの");
    assert!(parts.iter().all(|own| names(own) == whole));

    // 左が 2 つとも消えて、残りを直しても、名前は同じ。足したノートは、自分の名前。
    let right: ClipId = session.project().tracks[0].song[2].clip.id;
    let edits = [
        remove(1.into()),
        remove(1.into()),
        Command::NoteMove {
            track: 1.into(),
            scene: right.into(),
            note: 1.into(),
            pitch: 72,
            start: 2.0,
        },
        Command::NoteAdd {
            track: 1.into(),
            scene: right.into(),
            pitch: 50,
            start: 3.0,
            length: 0.25,
            velocity: 90,
        },
    ];
    run(&mut session, &edits);
    let left = &notes(&session, 0)[0];
    assert_eq!(names(&left[..2]), whole);
    assert_eq!(left[2].0, left[2].1);

    let after = session.project().clone();
    run(&mut session, &vec![Command::Undo; 6]);
    assert_eq!(session.project(), &before);
    run(&mut session, &vec![Command::Redo; 6]);
    assert_eq!(session.project(), &after);
}

/// トラックの写しは、写しの中で同じつながり方をする。もとが消えていても、もとのトラックの名前では鳴らない (同じ雑音が重ならない)。
#[test]
fn a_copied_track_names_its_notes_after_its_own() {
    for gone in [false, true] {
        let mut session = stage();
        run(&mut session, &[split(1.into(), 4.0), split(2.into(), 8.0)]);
        if gone {
            run(&mut session, &[remove(1.into())]);
        }
        let copy = Command::TrackDuplicate { track: 1.into() };
        run(&mut session, &[copy]);
        let (old, new) = (notes(&session, 0), notes(&session, 1));
        assert_eq!(old.len(), new.len());
        let copied = &session.project().tracks[1].song[0].clip;
        assert!(copied.notes().iter().all(|own| own.stem.is_none()));
        let first: Vec<NoteId> = new[0].iter().map(|own| own.0).collect();
        assert!(new.iter().all(|own| names(own) == first), "{gone}");
        assert!(names(&old[0]).iter().all(|own| !first.contains(own)));
    }
}
