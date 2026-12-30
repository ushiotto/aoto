//! 曲の時間の線のあるプロジェクトファイルの形 (#50)。何をしたあとでも同じものとして開くことは、`format.rs` の性質テストが見る
//! (`strategies::envelopes` が、曲の線も作る)。

#![cfg(test)]

mod common;

use std::path::Path;

use aoto_core::{Command, Session, MAX_SONG_BEATS};
use aoto_file::format::{decode, encode};
use aoto_file::validation::validate;
use serde_json::{json, Value};

fn fixture(name: &str) -> String {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    std::fs::read_to_string(dir.join(name)).expect("fixture")
}

/// 開くときの検査をすべて通るか。だめなら、その文。
fn opens(file: &Value) -> Result<Session, String> {
    let session = decode(&file.to_string()).map_err(|error| error.to_string())?;
    validate(&session).map_err(|error| error.to_string())?;
    Ok(session)
}

fn json_of(session: &Session) -> Value {
    serde_json::from_str(&encode(session).expect("encode")).expect("json")
}

fn sample() -> Value {
    serde_json::from_str(&fixture("v33-lines.aoto")).expect("json")
}

/// 履歴のない、`file` の写し。
fn without_history(file: &Value) -> Value {
    let mut bare = file.clone();
    for side in ["undo", "redo"] {
        bare["payload"]["history"][side] = json!([]);
    }
    bare
}

/// 版 32 のどの見本も、番号のほかは変わらずに開く: 線のない文書に、新しい項目は現れない。
#[test]
fn files_of_version_32_only_change_their_number() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let mut seen = 0;
    for entry in std::fs::read_dir(dir).expect("fixtures") {
        let name = entry.expect("entry").file_name();
        let name = name.to_str().expect("a name").to_owned();
        if !name.starts_with("v32-") {
            continue;
        }
        let old = fixture(&name);
        let saved =
            common::without_synths(&encode(&decode(&old).expect("an old file")).expect("save"));
        let now = format!("\"version\":{}", aoto_file::CURRENT_VERSION);
        let old = old.replacen("\"version\":32", &now, 1);
        assert_eq!(saved.trim_end(), old.trim_end(), "{name}");
        seen += 1;
    }
    assert!(seen > 20, "{seen}");
}

/// 線が、いまの状態・Undo・Redo のどれか 1 つにだけあっても、版 32 とは名乗れない: その版の aoto が、線を黙って失うことはない。
#[test]
fn a_line_along_the_song_needs_version_33() {
    let refused = |mut file: Value, at: &str| {
        file["version"] = json!(32);
        let error = opens(&file).expect_err("refused");
        assert!(error.contains(at), "{error}");
    };
    let sample = sample();
    refused(without_history(&sample), "/project/tracks/0/lines");

    let mut undone = opens(&sample).expect("open");
    while undone.dispatch(&Command::Undo).is_ok() {}
    refused(json_of(&undone), "/history/redo/");

    // 線のあるトラックごと消した段は、消したトラックの中に持つ。
    let mut gone = opens(&without_history(&sample)).expect("open");
    for track in (1..=gone.project().tracks.len()).rev() {
        let track = track.into();
        gone.dispatch(&Command::TrackRemove { track })
            .expect("remove");
    }
    refused(json_of(&gone), "/value/lines");
}

/// コマンドでは作れない線と、状態と合わない履歴は断る。
#[test]
fn a_broken_line_or_a_step_that_does_not_fit_is_refused() {
    let sample = without_history(&sample());
    opens(&sample).expect("open");
    let broken = |edit: &dyn Fn(&mut Value)| {
        let mut file = sample.clone();
        edit(&mut file["payload"]["project"]["tracks"][0]["lines"]);
        opens(&file).expect_err("refused")
    };
    let late = broken(&|lines| {
        let points = lines[0]["points"].as_array_mut().expect("points");
        points.last_mut().expect("a point")["beat"] = json!(MAX_SONG_BEATS + 1.0);
    });
    assert!(late.contains("a point must be between"), "{late}");
    let empty = broken(&|lines| lines[0]["points"] = json!([]));
    assert!(empty.contains("at least one point"), "{empty}");
    let twice = broken(&|lines| lines[1] = lines[0].clone());
    assert!(twice.contains("two envelopes"), "{twice}");
    let lost = broken(&|lines| {
        let lines = lines.as_array_mut().expect("lines");
        // 並びは先の ID の順なので、うしろのもの。
        let mut own = lines.iter_mut().rev();
        let own = own.find(|own| own["target"]["type"] == "device_param");
        own.expect("a line")["target"]["device"] = json!(9_999);
    });
    assert!(lost.contains("nothing to move"), "{lost}");

    let mut session = opens(&sample).expect("open");
    let clear = Command::EnvelopeRemovePoint {
        track: 1.into(),
        scene: aoto_core::LineHome::Song,
        target: "track_mix/volume_db".parse().expect("target"),
        point: 1,
    };
    session.dispatch(&clear).expect("a step");
    let file = json_of(&session);
    opens(&file).expect("open");
    let edit = "/payload/history/undo/0/changes/0/edit";
    assert_eq!(file.pointer(edit).expect("the edit")["head"], 0);
    for (part, value) in [
        ("tail", json!(7)),
        ("head", json!(u64::MAX)),
        (
            "added",
            json!([{"beat": 1.0, "value": -3.0, "shape": "linear"}]),
        ),
    ] {
        let mut file = file.clone();
        file.pointer_mut(edit).expect("the edit")[part] = value;
        let error = opens(&file).expect_err("refused");
        assert!(error.contains("not the one that was recorded"), "{error}");
    }
}
