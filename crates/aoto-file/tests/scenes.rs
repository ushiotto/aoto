//! シーンの名前を変える段と動かす段 (版 36 から) のある、プロジェクトファイルの形 (#369)。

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

fn opens(file: &Value) -> Result<Session, String> {
    let session = decode(&file.to_string()).map_err(|error| error.to_string())?;
    validate(&session).map_err(|error| error.to_string())?;
    Ok(session)
}

fn sample() -> Value {
    serde_json::from_str(&fixture("v36-scenes.aoto")).expect("json")
}

/// `side` の履歴の、変更の種類。
fn kinds(file: &Value, side: &str) -> Vec<String> {
    let steps = file["payload"]["history"][side].as_array().expect("steps");
    let changes = steps.iter().filter_map(|own| own["changes"].as_array());
    let kinds = changes.flatten().filter_map(|own| own["type"].as_str());
    kinds.map(str::to_owned).collect()
}

/// 版 35 のどの見本も、番号のほかは変わらずに開く。新しい版で作り直した同じ見本も、番号しか違わない。
#[test]
fn files_of_version_35_only_change_their_number() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let mut seen = 0;
    for entry in std::fs::read_dir(dir).expect("fixtures") {
        let name = entry.expect("entry").file_name();
        let name = name.to_str().expect("a name").to_owned();
        let Some(rest) = name.strip_prefix("v35-") else {
            continue;
        };
        let old = fixture(&name);
        let renamed = |version: u64| {
            let version = format!("\"version\":{version}");
            old.replacen("\"version\":35", &version, 1)
        };
        let saved =
            common::without_synths(&encode(&decode(&old).expect("an old file")).expect("save"));
        let now = CURRENT_VERSION;
        assert_eq!(saved.trim_end(), renamed(now).trim_end(), "{name}");
        let new = fixture(&format!("v36-{rest}"));
        assert_eq!(new.trim_end(), renamed(36).trim_end(), "{name}");
        seen += 1;
    }
    assert!(seen > 20, "{seen}");
}

/// 名前か並びを変えた段が、Undo か Redo のどちらかにだけあっても、版 35 とは名乗れない。挿す・消す・複製する段だけなら、名乗れる。
#[test]
fn a_step_that_renames_or_moves_a_scene_needs_version_36() {
    let sample = sample();
    opens(&sample).expect("open");
    for (side, other) in [("undo", "redo"), ("redo", "undo")] {
        for kind in ["scene_name", "scene_moved"] {
            assert!(kinds(&sample, side).iter().any(|own| own == kind), "{side}");
            let mut file = sample.clone();
            file["version"] = json!(35);
            file["payload"]["history"][other] = json!([]);
            let steps = file["payload"]["history"][side].as_array_mut();
            // 断られるかどうかは、中身を開く前に決まるので、段を抜いた履歴でよい。
            steps.expect("steps").retain(|step| {
                let changes = step["changes"].as_array().expect("changes");
                changes.iter().any(|own| own["type"] == kind)
            });
            let error = opens(&file).expect_err("refused");
            assert!(error.contains(kind) && error.contains(side), "{error}");
        }
    }
    let mut session = Session::default();
    let name = || "S".to_owned();
    for command in [
        Command::SceneAdd { name: name() },
        Command::SceneInsert {
            position: 1,
            name: name(),
        },
        Command::SceneDuplicate { scene: 1.into() },
        Command::SceneRemove { scene: 2.into() },
        Command::Undo,
    ] {
        session.dispatch(&command).expect("edit");
    }
    let mut file: Value = serde_json::from_str(&encode(&session).expect("save")).expect("json");
    file["version"] = json!(35);
    assert_eq!(opens(&file).expect("open").project(), session.project());
}

/// 見本は、端から端まで Undo と Redo ができ、段を壊せば断る。
#[test]
fn the_steps_of_scenes_are_checked_when_opened() {
    let sample = sample();
    let mut session = opens(&sample).expect("open");
    let shown = session.project().clone();
    let mut undone = 0;
    while session.dispatch(&Command::Undo).is_ok() {
        undone += 1;
    }
    assert_eq!(session.project().scenes, []);
    for _ in 0..undone {
        session.dispatch(&Command::Redo).expect("redo");
    }
    assert_eq!(*session.project(), shown);
    for (kind, key, value) in [
        ("scene_moved", "to", json!(9)),
        ("scene_moved", "from", json!(0)),
        ("scene_name", "scene_id", json!(9999)),
        ("scene_name", "before", json!("another name")),
    ] {
        let mut file = sample.clone();
        let steps = file["payload"]["history"]["undo"].as_array_mut();
        let changes = steps.expect("steps").iter_mut();
        let mut changes = changes
            .filter_map(|own| own["changes"].as_array_mut())
            .flatten();
        let change = changes.find(|own| own["type"] == kind).expect("a change");
        change[key] = value;
        assert!(opens(&file).is_err(), "{kind} {key}");
    }
}
