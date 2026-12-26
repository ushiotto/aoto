//! クリップを別のトラックへ移した履歴 (#147) が、ファイルを通っても同じようにたどれる。クリップが入っているトラックは、
//! 1 つの編集の中でだけ変わる。

#![cfg(test)]

use aoto_core::{Command, Session};
use aoto_file::format::{decode, encode};
use serde_json::{json, Value};

fn fixture(name: &str) -> String {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    std::fs::read_to_string(dir.join(name)).expect("fixture")
}

/// ファイルを通したもの。読むときの検査 (履歴を端から端までたどる) も、ここで通す。
fn through_the_file(session: &Session) -> Session {
    let read = decode(&encode(session).expect("encode")).expect("decode");
    aoto_file::validation::validate(&read).expect("valid");
    read
}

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
    let mut read = through_the_file(&kept);
    for step in [Command::Undo, Command::Redo] {
        for _ in 0..3 {
            kept.dispatch(&step).expect("in memory");
            read.dispatch(&step).expect("from the file");
            assert_eq!(kept.project(), read.project());
            // 途中の状態で保存しても、読める。
            let again = through_the_file(&read);
            assert_eq!(again.project(), read.project());
        }
    }
}

/// 版 18 の見本は、版の番号のほかは何も変わらずに版 19 になる。
#[test]
fn a_version_18_file_is_a_version_19_file_as_it_is() {
    for name in [
        "early",
        "history",
        "mixer",
        "transport",
        "devices",
        "launch",
        "assets",
        "routing",
        "follow",
        "sampler",
        "echoes",
        "dynamics",
        "mapping",
        "clips",
        "master",
    ] {
        let old = fixture(&format!("v18-{name}.aoto"));
        let new = fixture(&format!("v19-{name}.aoto"));
        assert_eq!(old.replacen("\"version\":18", "\"version\":19", 1), new);
        assert_eq!(
            decode(&old).expect("18"),
            decode(&new).expect("19"),
            "{name}"
        );
    }
}

/// 別のトラックへ移す編集が Undo だけにあっても、Redo だけにあっても、版 18 と名乗るファイルは断る。
#[test]
fn a_version_18_file_that_moves_a_clip_to_another_track_is_refused() {
    let mut session = decode(&fixture("v19-moves.aoto")).expect("decode");
    aoto_file::validation::validate(&session).expect("valid");
    let relabelled = |session: &Session| {
        let mut file: Value =
            serde_json::from_str(&encode(session).expect("encode")).expect("json");
        file["version"] = json!(18);
        decode(&file.to_string()).expect_err("refused").to_string()
    };
    let what = "moves a clip to another track";
    assert!(relabelled(&session).contains("/history/undo/"));
    while session.dispatch(&Command::Undo).is_ok() {}
    let error = relabelled(&session);
    assert!(
        error.contains("/history/redo/") && error.contains(what),
        "{error}"
    );
}
