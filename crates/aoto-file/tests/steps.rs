//! まとめて実行した段は、前と後の違いだけをファイルに残す (#260)。

#![cfg(test)]

use aoto_core::{Command, NewNote, NotesRef, Session, MAX_NOTES_PER_CLIP};
use aoto_file::format::{decode, encode};
use aoto_file::validation::{check_size, validate};

/// トラック 1 本、シーン 2 つ。1 行めのクリップに、上限の数のノート。
fn full_clip() -> Session {
    let mut session = Session::default();
    let name = |name: &str| name.to_owned();
    let notes = (0..MAX_NOTES_PER_CLIP).map(|index| NewNote {
        pitch: 60,
        start: (index % 16) as f64 / 4.0,
        length: 0.25,
        velocity: 100,
    });
    for command in [
        Command::TrackAdd { name: name("A") },
        Command::SceneAdd { name: name("1") },
        Command::SceneAdd { name: name("2") },
        Command::ClipSet {
            track: 1.into(),
            scene: 1.into(),
            name: name("c"),
        },
        Command::NotesAdd {
            track: 1.into(),
            scene: 1.into(),
            notes: notes.collect(),
        },
    ] {
        session.dispatch(&command).expect("edit");
    }
    session
}

/// `batch` を 1 段で実行して増えるファイルのバイト数。保存でき、開け、行って戻れる。
fn grown(start: &Session, batch: &[Command]) -> usize {
    let mut session = start.clone();
    session.transact(batch, None, None).expect("batch");
    assert_eq!(session.unjoined_steps(), 0);
    let text = encode(&session).expect("encode");
    check_size(text.len() as u64).expect("fits in a file");
    let mut read = decode(&text).expect("open");
    validate(&read).expect("valid");
    assert_eq!(read, session);
    read.dispatch(&Command::Undo).expect("undo");
    assert_eq!(read.project(), start.project());
    read.dispatch(&Command::Redo).expect("redo");
    assert_eq!(read.project(), session.project());
    text.len() - encode(start).expect("encode").len()
}

/// #260 の再現: 写しては消すのを 400 回。前は、保存できない大きさになった。
#[test]
fn copies_that_are_cleared_again_leave_nothing_in_the_file() {
    let start = full_clip();
    let copy = Command::ClipCopy {
        track: 1.into(),
        scene: 1.into(),
        to_track: 1.into(),
        to_scene: 2.into(),
    };
    let clear = Command::ClipClear {
        track: 1.into(),
        scene: 2.into(),
    };
    let many: Vec<Command> = [copy.clone(), clear]
        .into_iter()
        .cycle()
        .take(800)
        .collect();
    let nothing = grown(&start, &many);
    assert!(nothing < 100, "{nothing} bytes");
    // 最後の写しを残すと、1 度だけ写したのと同じ大きさ (ID の桁だけ違う)。
    let once = grown(&start, std::slice::from_ref(&copy));
    let last = grown(&start, &[many, vec![copy]].concat());
    assert!(last < once + once / 10, "{last} bytes, once {once}");
}

/// ノートを何度も動かしても、段が持つのは、動かす前と後だけ。
#[test]
fn notes_that_move_many_times_are_kept_once() {
    let start = full_clip();
    let shift = |pitch: i16| Command::NotesMove {
        track: 1.into(),
        scene: 1.into(),
        notes: NotesRef::All,
        beats: 0.0,
        pitch,
    };
    let once = grown(&start, &[shift(1)]);
    let many: Vec<Command> = [1, -1].into_iter().cycle().take(399).map(shift).collect();
    let many = grown(&start, &many);
    assert!(many <= once, "{many} bytes, once {once}");
}
