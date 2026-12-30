//! シーンのフォローアクション (版 38 から) のある、プロジェクトファイルの形 (#123)。

#![cfg(test)]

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
    serde_json::from_str(&fixture("v38-rows.aoto")).expect("json")
}

/// 版 37 のどの見本も、番号のほかは変わらずに開く。新しい版で作り直した同じ見本も、番号しか違わない。
#[test]
fn files_of_version_37_only_change_their_number() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let mut seen = 0;
    for entry in std::fs::read_dir(dir).expect("fixtures") {
        let name = entry.expect("entry").file_name();
        let name = name.to_str().expect("a name").to_owned();
        let Some(rest) = name.strip_prefix("v37-") else {
            continue;
        };
        let old = fixture(&name);
        let renamed = |version: u64| {
            let version = format!("\"version\":{version}");
            old.replacen("\"version\":37", &version, 1)
        };
        let saved = encode(&decode(&old).expect("an old file")).expect("save");
        let now = CURRENT_VERSION;
        assert_eq!(saved.trim_end(), renamed(now).trim_end(), "{name}");
        let new = fixture(&format!("v38-{rest}"));
        assert_eq!(new.trim_end(), renamed(38).trim_end(), "{name}");
        seen += 1;
    }
    assert!(seen > 20, "{seen}");
}

/// `side` の段のうち、種類が `kind` の変更を 1 つだけ持つファイル。版 37 と名乗る。
fn only(sample: &Value, side: &str, kind: &str) -> Value {
    let mut file = sample.clone();
    file["version"] = json!(37);
    let scenes = file["payload"]["project"]["scenes"].as_array_mut();
    for scene in scenes.expect("scenes") {
        scene.as_object_mut().expect("a scene").remove("follow");
    }
    let steps = sample["payload"]["history"][side]
        .as_array()
        .expect("steps");
    for each in ["undo", "redo"] {
        file["payload"]["history"][each] = json!([]);
    }
    // シーンを足す・消す変更は、フォローアクションの付いたシーンのもの。
    let own = |change: &&Value| {
        change["type"] == kind
            && (kind == "scene_follow" || change["value"].get("follow").is_some())
    };
    let (step, change) = steps
        .iter()
        .find_map(|step| Some((step, step["changes"].as_array()?.iter().find(own)?)))
        .expect("a step");
    let mut step = step.clone();
    step["changes"] = json!([change]);
    file["payload"]["history"][side] = json!([step]);
    file
}

/// フォローアクションは、シーンにだけあっても、段にだけあっても、版 37 とは名乗れない。
#[test]
fn a_follow_action_of_a_scene_needs_version_38() {
    let sample = sample();
    opens(&sample).expect("open");
    let mut shown = sample.clone();
    shown["version"] = json!(37);
    for side in ["undo", "redo"] {
        shown["payload"]["history"][side] = json!([]);
    }
    let error = opens(&shown).expect_err("refused");
    assert!(error.contains("/project/scenes/0/follow"), "{error}");
    for (side, kind) in [
        ("undo", "scene_follow"),
        ("undo", "scene_added"),
        ("redo", "scene_follow"),
        ("redo", "scene_removed"),
    ] {
        let error = opens(&only(&sample, side, kind)).expect_err("refused");
        let place = format!("/history/{side}/0/changes/");
        assert!(error.contains(&place), "{kind}: {error}");
        assert!(
            error.contains("follow action of a scene"),
            "{kind}: {error}"
        );
    }
}

/// 見本は、端から端まで Undo と Redo ができ、壊せば断る。
#[test]
fn the_follow_actions_of_scenes_are_checked_when_opened() {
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
    for (key, value) in [
        // 間隔は 0 にも、1 拍より短くもならない。
        ("count", json!(0)),
        ("count", json!(0.5)),
        ("count", json!(1025)),
        ("chance_a", json!(101)),
        ("unit", json!("loops")),
        ("a", json!({"type": "scene", "scene": 9999})),
    ] {
        let mut file = sample.clone();
        file["payload"]["project"]["scenes"][0]["follow"][key] = value.clone();
        assert!(opens(&file).is_err(), "{key}: {value}");
    }
    // 段が覚えている前とあとは、そのときのプロジェクトのもの。
    for (side, own) in [("undo", "after"), ("redo", "before")] {
        let mut file = sample.clone();
        let steps = file["payload"]["history"][side].as_array_mut();
        let steps = steps.expect("steps").iter_mut();
        let mut changes = steps.flat_map(|step| step["changes"].as_array_mut().expect("changes"));
        let change =
            changes.rfind(|change| change["type"] == "scene_follow" && change[own] != Value::Null);
        change.expect("a change")[own]["count"] = json!(7);
        let error = opens(&file).expect_err("refused");
        assert!(
            error.contains("is not the one that was recorded"),
            "{error}"
        );
    }
}
