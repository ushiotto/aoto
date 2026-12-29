//! まとめて実行した段は、前と後の違いだけをファイルに残す (#260)。

#![cfg(test)]

use aoto_core::{Command, NewNote, NotesRef, Session, MAX_NOTES_PER_CLIP};
use aoto_file::format::{decode, encode};
use aoto_file::validation::{check_size, validate};
use serde_json::{from_value, json};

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
    if session.project() == start.project() {
        // 何も変わらなければ、段もできない。
        assert_eq!(read.undo_depth(), start.undo_depth());
        return text.len() - encode(start).expect("encode").len();
    }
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

/// 丸ごと来たものを、あとから 1 つずつ減らしても、減らしたものは残らない: 写したクリップを縮める (#260)。
#[test]
fn copies_that_are_cut_short_keep_only_what_is_left() {
    let mut start = full_clip();
    for row in 3..=401 {
        let name = row.to_string();
        start.dispatch(&Command::SceneAdd { name }).expect("scene");
    }
    let cut = |scene: usize| {
        let copy = Command::ClipCopy {
            track: 1.into(),
            scene: 1.into(),
            to_track: 1.into(),
            to_scene: scene.into(),
        };
        let short = Command::ClipSetLength {
            track: 1.into(),
            scene: scene.into(),
            beats: 0.25,
        };
        [copy, short]
    };
    let many: Vec<Command> = (2..=401).flat_map(cut).collect();
    let (once, many) = (grown(&start, &cut(2)), grown(&start, &many));
    // 残るのは、短いクリップ 400 個。写したときの 4096 個のノートは、1 度も残らない。
    // (あとのものほど、ID の桁が多い)
    assert!(once < 100_000, "{once} bytes");
    assert!(many < 440 * once, "{many} bytes, once {once}");
}

/// 写したクリップの長い線を、短い線に書き換えても、同じ。
#[test]
fn a_line_that_came_with_a_copy_is_not_kept_when_it_is_redrawn() {
    let mut start = Session::default();
    let line = |scene: usize, points: usize| -> Command {
        let points: Vec<_> = (0..points)
            .map(|at| json!({"beat": at as f64 / 1024.0, "value": 0.5, "shape": "linear"}))
            .collect();
        let target = json!({"type": "track_mix", "param": "pan"});
        let set = json!({"type": "envelope_set", "track": 1, "scene": scene, "target": target, "points": points});
        from_value(set).expect("a command")
    };
    let add = |value| from_value::<Command>(value).expect("a command");
    start
        .dispatch(&add(json!({"type": "track_add", "name": "A"})))
        .expect("track");
    for row in 1..=401 {
        let scene = json!({"type": "scene_add", "name": row.to_string()});
        start.dispatch(&add(scene)).expect("scene");
    }
    let clip = json!({"type": "clip_set", "track": 1, "scene": 1, "name": "c"});
    start.dispatch(&add(clip)).expect("clip");
    start.dispatch(&line(1, 1024)).expect("line");
    let redrawn = |scene: usize| {
        let copy =
            json!({"type": "clip_copy", "track": 1, "scene": 1, "to_track": 1, "to_scene": scene});
        [add(copy), line(scene, 1)]
    };
    let many: Vec<Command> = (2..=401).flat_map(redrawn).collect();
    let (once, many) = (grown(&start, &redrawn(2)), grown(&start, &many));
    assert!(once < 1000, "{once} bytes");
    assert!(many < 401 * once, "{many} bytes, once {once}");
}
