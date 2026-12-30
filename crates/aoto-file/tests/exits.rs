//! パッドがラックのチェーンを名指しするプロジェクトファイルの形 (#47)。

#![cfg(test)]

mod common;

use std::path::Path;

use aoto_core::Session;
use aoto_file::format::{decode, encode};
use aoto_file::validation::validate;
use common::without_synths;
use serde_json::{json, Value};

/// 名指しが入った版の、1 つ前。
const BEFORE: u64 = 39;

fn fixture(name: &str) -> String {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    std::fs::read_to_string(dir.join(name)).expect("fixture")
}

fn sample() -> Value {
    serde_json::from_str(&fixture(&format!("v{}-exits.aoto", BEFORE + 1))).expect("json")
}

fn opens(file: &Value) -> Result<Session, String> {
    let session = decode(&file.to_string()).map_err(|error| error.to_string())?;
    validate(&session).map_err(|error| error.to_string())?;
    Ok(session)
}

/// 1 つ前の版のどの見本も、番号のほかは変わらずに開く: 名指しのない文書に、新しい項目は現れない。
#[test]
fn files_of_the_version_before_only_change_their_number() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let names = std::fs::read_dir(dir).expect("fixtures").map(|entry| {
        let name = entry.expect("entry").file_name();
        name.to_str().expect("a name").to_owned()
    });
    let mut seen = 0;
    for name in names.filter(|name| name.starts_with(&format!("v{BEFORE}-"))) {
        let old = fixture(&name);
        let saved = encode(&decode(&old).expect("an old file")).expect("save");
        let now = format!("\"version\":{}", aoto_file::CURRENT_VERSION);
        let old = old.replacen(&format!("\"version\":{BEFORE}"), &now, 1);
        // あとの版が足した既定の設定は、どちらからも外して比べる。
        let [saved, old] = [&saved, &old].map(|text| without_synths(text.trim_end()));
        assert_eq!(saved, old, "{name}");
        seen += 1;
    }
    assert!(seen > 30, "{seen}");
}

/// 版だけを 1 つ前にしたものは、状態にでも、履歴のどこにでも、名指しがあれば断る。
#[test]
fn an_older_version_has_no_exits_anywhere() {
    let sample = sample();
    opens(&sample).expect("the sample");
    let mut old = sample.clone();
    old["version"] = json!(BEFORE);
    assert!(opens(&old).expect_err("the state").contains("chain"));

    let bare = |file: &mut Value| {
        let tracks = file["payload"]["project"]["tracks"].as_array_mut();
        for track in tracks.expect("tracks") {
            for pad in track["pads"].as_array_mut().into_iter().flatten() {
                pad.as_object_mut().expect("a pad").remove("chain");
            }
        }
    };
    let mut places = 0;
    for side in ["undo", "redo"] {
        let entries = sample["payload"]["history"][side].as_array();
        for entry in entries.expect("a side") {
            if !entry.to_string().contains("\"chain\":") {
                continue;
            }
            let pads = entry["changes"].as_array().expect("changes").iter();
            let named = |own: &Value| {
                let whole = own["value"]["pads"].as_array();
                let mut whole = whole.into_iter().flatten();
                let ends = own["type"] == "pad";
                ends && ["before", "after"]
                    .iter()
                    .any(|end| own[end].get("chain").is_some())
                    || whole.any(|pad| pad.get("chain").is_some())
            };
            if !pads.clone().any(named) {
                continue;
            }
            let mut file = old.clone();
            bare(&mut file);
            file["payload"]["history"] = json!({ "undo": [], "redo": [] });
            file["payload"]["history"][side] = json!([entry]);
            let error = opens(&file).expect_err("the history");
            assert!(
                error.contains("/history/") && error.contains("chain"),
                "{error}"
            );
            places += 1;
        }
    }
    assert!(places >= 8, "{places}");
}

/// ないチェーンを名指しするファイルは断る。
#[test]
fn a_pad_that_names_no_chain_of_its_track_is_refused() {
    let mut file = sample();
    for side in ["undo", "redo"] {
        file["payload"]["history"][side] = json!([]);
    }
    opens(&file).expect("open");
    let other = file["payload"]["project"]["tracks"][1]["racks"][0]["chains"][0]["id"].clone();
    for chain in [json!(9_999), other, json!(0), json!("2")] {
        let mut broken = file.clone();
        broken["payload"]["project"]["tracks"][0]["pads"][0]["chain"] = chain;
        opens(&broken).expect_err("refused");
    }
}
