//! クリップを別のトラックへ移した履歴 (#147) が、ファイルを通っても同じようにたどれる。クリップが入っているトラックは、
//! 1 つの編集の中でだけ変わる。

#![cfg(test)]

use aoto_core::{Command, Session};
use aoto_file::format::{decode, encode};

fn moved() -> Session {
    let mut session = Session::demo();
    let empty = session.project().tracks[1].clips.iter();
    let to = empty.clone().position(Option::is_none);
    let to = to.expect("the demo leaves a slot of its second track empty") + 1;
    for command in [
        Command::ClipMove {
            track: 1.into(),
            scene: 1.into(),
            to_track: 2.into(),
            to_scene: to.into(),
        },
        // 移したあとのクリップを直して、もとのトラックへ戻す。
        Command::ClipSetLength {
            track: 2.into(),
            scene: to.into(),
            beats: 7.0,
        },
        Command::ClipMove {
            track: 2.into(),
            scene: to.into(),
            to_track: 1.into(),
            to_scene: 1.into(),
        },
    ] {
        session.dispatch(&command).expect("command");
    }
    session
}

#[test]
fn a_history_with_clips_moved_between_tracks_survives_the_file() {
    let mut kept = moved();
    let mut read = decode(&encode(&kept).expect("encode")).expect("decode");
    for step in [Command::Undo, Command::Redo] {
        for _ in 0..3 {
            kept.dispatch(&step).expect("in memory");
            read.dispatch(&step).expect("from the file");
            assert_eq!(kept.project(), read.project());
            // 途中の状態で保存しても、読める。
            let again = decode(&encode(&read).expect("encode")).expect("decode");
            assert_eq!(again.project(), read.project());
        }
    }
}
