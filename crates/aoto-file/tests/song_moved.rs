//! 曲の配置の場所だけを書き換える段 (`song_moved`、版 31 から) のある、プロジェクトファイルの形 (#49)。

#![cfg(test)]

mod common;

use std::path::Path;

use aoto_core::{Command, Session};
use aoto_file::format::{decode, encode, CURRENT_VERSION};
use aoto_file::validation::validate;
use serde_json::{json, Value};

fn fixture(name: &str) -> String {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    std::fs::read_to_string(dir.join(name)).expect("fixture")
}

fn json_of(session: &Session) -> Value {
    serde_json::from_str(&encode(session).expect("encode")).expect("json")
}

fn opens(file: &Value) -> Result<Session, String> {
    let session = decode(&file.to_string()).map_err(|error| error.to_string())?;
    validate(&session).map_err(|error| error.to_string())?;
    Ok(session)
}

/// `side` の履歴にある、種類 `kind` の変更の数。
fn count(file: &Value, side: &str, kind: &str) -> usize {
    let steps = file["payload"]["history"][side].as_array().expect("steps");
    let changes = steps.iter().filter_map(|own| own["changes"].as_array());
    changes.flatten().filter(|own| own["type"] == kind).count()
}

/// 版 30 のファイルは、番号のほかは変わらない: 中身ごと外して置いた前の段も、そのまま。新しい見本も、曲の見本のほかは同じ。
#[test]
fn a_version_30_file_only_changes_its_number_and_keeps_its_old_steps() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let mut seen = 0;
    for entry in std::fs::read_dir(dir).expect("fixtures") {
        let name = entry.expect("entry").file_name();
        let name = name.to_str().expect("a name").to_owned();
        let Some(rest) = name.strip_prefix("v30-") else {
            continue;
        };
        let old = fixture(&name);
        let renamed = |version: u64| {
            let version = format!("\"version\":{version}");
            old.replacen("\"version\":30", &version, 1)
        };
        let session = decode(&old).expect("30");
        validate(&session).expect("valid");
        let saved = common::without_synths(&encode(&session).expect("save"));
        assert_eq!(
            saved.trim_end(),
            renamed(CURRENT_VERSION).trim_end(),
            "{name}"
        );
        let expected = renamed(31);
        let new = fixture(&format!("v31-{rest}"));
        assert_eq!(
            new.trim_end() == expected.trim_end(),
            rest != "song.aoto",
            "{name}"
        );
        seen += 1;
    }
    assert!(seen > 20, "{seen}");
}

/// 同じ手順の、前の版の段 (中身ごと) と、いまの段 (場所だけ) は、同じ状態を通る。前の版のファイルでも、取り消してやり直せる。
#[test]
fn old_steps_and_new_ones_lead_through_the_same_states() {
    let mut old = decode(&fixture("v30-song.aoto")).expect("30");
    let mut new = decode(&fixture("v31-song.aoto")).expect("31");
    let (was, now) = (json_of(&old), json_of(&new));
    assert_eq!(
        count(&was, "undo", "song_moved") + count(&was, "redo", "song_moved"),
        0
    );
    assert!(count(&now, "undo", "song_moved") > 0);
    assert!(count(&now, "redo", "song_moved") > 0);
    assert!(now.to_string().len() < was.to_string().len());
    while old.dispatch(&Command::Redo).is_ok() {}
    while new.dispatch(&Command::Redo).is_ok() {}
    assert_eq!(old.project(), new.project());
    for back in [true, false] {
        let command = if back { Command::Undo } else { Command::Redo };
        while old.dispatch(&command).is_ok() {
            new.dispatch(&command).expect("as many steps");
            assert_eq!(old.project(), new.project());
        }
        new.dispatch(&command).expect_err("no more steps");
    }
}

/// 場所だけの段が、Undo だけにあっても Redo だけにあっても、版 30 とは名乗れない。
#[test]
fn a_move_in_the_history_needs_version_31() {
    let session = decode(&fixture("v31-song.aoto")).expect("31");
    let (mut undone, mut done) = (session.clone(), session);
    while undone.dispatch(&Command::Undo).is_ok() {}
    while done.dispatch(&Command::Redo).is_ok() {}
    for (session, empty) in [(&undone, "undo"), (&done, "redo")] {
        let mut file = json_of(session);
        assert_eq!(file["payload"]["history"][empty], json!([]));
        opens(&file).expect("31");
        for version in [30, 29] {
            file["version"] = json!(version);
            let error = opens(&file).expect_err("ない形");
            assert!(
                error.contains("only moves placements"),
                "{version}: {error}"
            );
        }
    }
}

/// 知らない項目のある段と、項目の足りない段は、読まない。ちょうどの tick ではない位置も。
#[test]
fn a_move_of_another_shape_is_refused() {
    let file = json_of(&decode(&fixture("v31-song.aoto")).expect("31"));
    let spoiled = |spoil: &dyn Fn(&mut Value)| {
        let mut file = file.clone();
        let steps = file["payload"]["history"]["undo"].as_array_mut();
        let changes = steps.expect("steps").iter_mut();
        let mut changes = changes.flat_map(|own| own["changes"].as_array_mut().expect("changes"));
        let moved = changes.find(|own| own["type"] == "song_moved");
        spoil(&mut moved.expect("a move")["moved"][0]);
        opens(&file)
    };
    spoiled(&|_| ()).expect("as it is");
    spoiled(&|own| own["name"] = json!("x")).expect_err("an unknown field");
    spoiled(&|own| own["after"]["stem"] = json!(1)).expect_err("an unknown field of a place");
    spoiled(&|own| own["after"]["start"] = json!(0.1)).expect_err("between two ticks");
    spoiled(&|own| {
        own["before"]
            .as_object_mut()
            .expect("object")
            .remove("offset");
    })
    .expect_err("a missing field");
}
