//! いちばん大きい曲のファイルを開くのに使うメモリ (refs #420)。
//!
//! 確保された量は、このテストのプロセス全体のもの (`cap`)。だから、このファイルのテストは 1 つだけ。

#![cfg(test)]

use std::alloc::System;

use aoto_core::{Command, Session, MAX_NOTES_PER_CLIP, MAX_PARTS, MAX_PLACEMENTS, MAX_TRACKS};
use aoto_file::format::{decode, encode};
use cap::Cap;

#[global_allocator]
static HEAP: Cap<System> = Cap::new(System, usize::MAX);

const MIB: usize = 1024 * 1024;

fn notes(track: usize, count: usize) -> impl Iterator<Item = Command> {
    (0..count).map(move |index| Command::NoteAdd {
        track: track.into(),
        scene: 1.into(),
        pitch: 60,
        start: index as f64 / 1024.0,
        length: 0.1,
        velocity: 100,
    })
}

/// `tracks` 本のトラックに、`each` 個ずつのノートを持つクリップが 1 つずつ。
fn tracks(tracks: usize, each: usize) -> Session {
    let mut session = Session::default();
    let mut commands = vec![Command::SceneAdd {
        name: "S".to_owned(),
    }];
    for track in 1..=tracks {
        commands.push(Command::TrackAdd {
            name: format!("T{track}"),
        });
        commands.push(Command::ClipSet {
            track: track.into(),
            scene: 1.into(),
            name: "c".to_owned(),
        });
        commands.extend(notes(track, each));
    }
    session.transact(&commands, None, None).expect("tracks");
    session
}

/// 配置もノートも、曲ぜんたいの上限まで。
fn largest_song() -> String {
    let mut session = tracks(MAX_TRACKS, MAX_PARTS / (MAX_PLACEMENTS + MAX_TRACKS));
    let adds: Vec<Command> = (0..MAX_PLACEMENTS)
        .map(|index| Command::ArrangeAdd {
            track: (index % MAX_TRACKS + 1).into(),
            scene: 1.into(),
            start: ((index / MAX_TRACKS) as f64).into(),
            length: Some(1.0),
        })
        .collect();
    session.transact(&adds, None, None).expect("placements");
    assert_eq!(session.project().placements(), MAX_PLACEMENTS);
    encode(&session).expect("encode")
}

/// `text` を開くのに、`text` のほかに使うメモリの山。
fn open(name: &str, text: &str) -> usize {
    // ここまでの最大より多く使わないと、測れない。その差だけ、先に持っておく。
    let ballast = vec![0_u8; HEAP.max_allocated().saturating_sub(HEAP.allocated())];
    let base = HEAP.allocated();
    let session = decode(text).expect("open");
    let peak = HEAP.max_allocated().saturating_sub(base);
    let held = HEAP.allocated() - base;
    println!(
        "{name}: file {} MiB, holds {} MiB, peak {} MiB",
        text.len() / MIB,
        held / MIB,
        peak / MIB
    );
    drop((session, ballast));
    peak
}

/// 開いているあいだに、ファイルの文字列のほかに使うのは、その大きさまで。型のない JSON の木を作れば、20 倍ほどになる。
#[test]
fn the_largest_files_open_in_little_more_memory_than_the_song_takes() {
    let many_notes = |count: usize| encode(&tracks(count, MAX_NOTES_PER_CLIP)).expect("encode");
    for (name, text) in [
        ("placements", largest_song()),
        ("notes", many_notes(MAX_PARTS / MAX_NOTES_PER_CLIP / 4)),
    ] {
        let peak = open(name, &text);
        assert!(peak < text.len(), "{name}: {peak}");
    }
}
