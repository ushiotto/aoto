//! 弾いたノートをクリップにする編集 (`Session::note`)。

#![cfg(test)]

use aoto_core::{Command, CommandError, NewNote, Noted, SceneId, Session, TrackId};
use proptest::prelude::*;

/// トラック 2 本、シーン 3 つ。1 本めの、`filled` の行にはクリップがある。
fn session(filled: [bool; 3]) -> Session {
    let mut session = Session::default();
    let mut all = Vec::new();
    for name in ["A", "B"] {
        all.push(Command::TrackAdd { name: name.into() });
    }
    for (row, filled) in filled.into_iter().enumerate() {
        all.push(Command::SceneAdd { name: "S".into() });
        if filled {
            all.push(Command::ClipSet {
                track: 1.into(),
                scene: (row + 1).into(),
                name: "there".into(),
            });
        }
    }
    for command in all {
        session.dispatch(&command).expect("setup");
    }
    session
}

fn at(start: f64) -> NewNote {
    NewNote {
        pitch: 60,
        start,
        length: 0.5,
        velocity: 100,
    }
}

/// 1 本めのトラックの、`scene` の行に。
fn noted(session: &Session, scene: usize, over: bool) -> Noted {
    let project = session.project();
    let clip = project.tracks[0].clips[scene - 1].as_ref();
    Noted {
        track: project.tracks[0].id,
        scene: project.scenes[scene - 1].id,
        into: clip.filter(|_| over).map(|own| own.id),
        name: "played".to_owned(),
        beats: 8.0,
        notes: vec![at(0.0), at(5.0)],
    }
}

#[test]
fn an_overdubbed_clip_is_found_wherever_it_went() {
    let mut session = session([true, false, false]);
    let own = noted(&session, 1, true);
    let moved = Command::ClipMove {
        track: 1.into(),
        scene: 1.into(),
        to_track: 2.into(),
        to_scene: 3.into(),
    };
    session.dispatch(&moved).expect("moved");
    let placed = session.note(&own).expect("placed");
    // クリップは 4 拍なので、5 拍めのノートは入らない。
    assert_eq!((placed.scene, placed.notes, placed.as_asked), (3, 1, true));
    let track = &session.project().tracks[1];
    assert_eq!(placed.track, track.id);
    assert_eq!(track.clips[2].as_ref().expect("a clip").notes().len(), 1);
}

#[test]
fn what_cannot_be_placed_changes_nothing() {
    let mut session = session([false; 3]);
    let before = session.clone();
    let good = noted(&session, 1, false);
    let gone = Noted {
        track: TrackId::from_number(99),
        ..good.clone()
    };
    let refused = session.note(&gone);
    assert!(matches!(refused, Err(CommandError::NoSuchTrack(_))));
    let empty = Noted {
        notes: Vec::new(),
        ..good
    };
    assert_eq!(session.note(&empty), Err(CommandError::EmptyBatch));
    assert_eq!(session, before);
}

proptest! {
    #![proptest_config(aoto_cases::usual(64))]

    /// どの行が埋まっていても、頼んだ行から数えて最初の空きに置き、もうあるものには触らず、Undo 1 回で戻る。
    #[test]
    fn notes_land_in_the_first_empty_slot_from_the_one_asked_for(
        filled in any::<[bool; 3]>(),
        scene in 1_usize..=3,
        scene_gone in any::<bool>(),
    ) {
        let mut session = session(filled);
        let mut own = noted(&session, scene, false);
        if scene_gone {
            own.scene = SceneId::from_number(99);
        }
        let before = session.project().clone();
        let from = if scene_gone { 0 } else { scene - 1 };
        let expected = (0..3).map(|own| (from + own) % 3).find(|row| !filled[*row]);
        let placed = session.note(&own).expect("placed");
        prop_assert_eq!(placed.scene, expected.unwrap_or(3) + 1);
        prop_assert_eq!(placed.new_scene, expected.is_none());
        prop_assert_eq!(placed.as_asked, !scene_gone && !filled[scene - 1]);
        prop_assert_eq!(placed.notes, 2);
        let now = session.project().clone();
        for (row, was) in before.tracks[0].clips.iter().enumerate() {
            prop_assert!(was.is_none() || *was == now.tracks[0].clips[row]);
        }
        let clip = now.tracks[0].clips[placed.scene - 1].as_ref().expect("a clip");
        prop_assert_eq!((clip.length_beats, clip.notes().len()), (8.0, 2));
        session.dispatch(&Command::Undo).expect("undo");
        prop_assert_eq!(session.project(), &before);
        session.dispatch(&Command::Redo).expect("redo");
        prop_assert_eq!(session.project(), &now);
    }
}
