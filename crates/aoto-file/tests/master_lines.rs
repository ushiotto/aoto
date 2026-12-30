//! マスターの、曲の時間の線のあるプロジェクトファイルの形 (#50)。線の決まりは `song_lines.rs` と同じで、ここで見るのは、版と、
//! マスターにないもの。

#![cfg(test)]

mod common;

use std::path::Path;

use aoto_core::{Command, Host, Session};
use aoto_file::format::{decode, encode};
use aoto_file::validation::validate;
use serde_json::{json, Value};

const LINES: &str = "/payload/project/master/lines";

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
    serde_json::from_str(&fixture("v35-moving.aoto")).expect("json")
}

/// 履歴のない、`file` の写し。
fn without_history(file: &Value) -> Value {
    let mut bare = file.clone();
    for side in ["undo", "redo"] {
        bare["payload"]["history"][side] = json!([]);
    }
    bare
}

/// 版 34 のどの見本も、番号のほかは変わらずに開く: マスターの線のない文書に、新しい項目は現れない。
#[test]
fn files_of_version_34_only_change_their_number() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let mut seen = 0;
    for entry in std::fs::read_dir(dir).expect("fixtures") {
        let name = entry.expect("entry").file_name();
        let name = name.to_str().expect("a name").to_owned();
        if !name.starts_with("v34-") {
            continue;
        }
        let old = fixture(&name);
        let saved =
            common::without_synths(&encode(&decode(&old).expect("an old file")).expect("save"));
        let now = format!("\"version\":{}", aoto_file::CURRENT_VERSION);
        let old = old.replacen("\"version\":34", &now, 1);
        assert_eq!(saved.trim_end(), old.trim_end(), "{name}");
        seen += 1;
    }
    assert!(seen > 20, "{seen}");
}

/// マスターの線が、いまの状態・Undo・Redo のどれか 1 つにだけあっても、版 34 とは名乗れない。トラックの線だけなら、名乗れる。
#[test]
fn a_line_on_the_master_needs_version_35() {
    let refused = |mut file: Value, at: &str| {
        file["version"] = json!(34);
        let error = opens(&file).expect_err("refused");
        assert!(error.contains(at), "{error}");
    };
    let sample = sample();
    refused(without_history(&sample), "/project/master/lines");

    let mut undone = opens(&sample).expect("open");
    while undone.dispatch(&Command::Undo).is_ok() {}
    refused(json_of(&undone), "/history/redo/");

    let mut cleared = opens(&without_history(&sample)).expect("open");
    for target in [
        "track_mix/volume_db",
        "device_param/1/cutoff_hz",
        "device_param/2/gain_db",
    ] {
        let clear = Command::EnvelopeClear {
            track: Host::Master,
            scene: aoto_core::LineHome::Song,
            target: target.parse().expect("a target"),
        };
        cleared.dispatch(&clear).expect("clear");
    }
    let file = json_of(&cleared);
    assert_eq!(file.pointer(LINES), None);
    refused(file.clone(), "/history/undo/");
    let saved = common::without_synths(&encode(&cleared).expect("save"));
    let mut bare = without_history(&serde_json::from_str(&saved).expect("json"));
    assert!(bare.pointer("/payload/project/tracks/0/lines").is_some());
    bare["version"] = json!(34);
    opens(&bare).expect("lines of tracks alone");
}

/// マスターにない先と、デバイスのない先は断る。
#[test]
fn a_line_that_moves_nothing_of_the_master_is_refused() {
    let sample = without_history(&sample());
    opens(&sample).expect("open");
    for (target, value) in [
        (json!({"type": "track_mix", "param": "pan"}), 0.0),
        (json!({"type": "send_level", "to": 1}), 0.0),
        (
            json!({"type": "device_param", "device": 9999, "param": "gain_db"}),
            0.0,
        ),
    ] {
        let mut file = sample.clone();
        *file.pointer_mut(LINES).expect("the lines") = json!([{"target": target, "points": [{"beat": 0.0, "value": value, "shape": "linear"}]}]);
        let error = opens(&file).expect_err("refused");
        assert!(error.contains("nothing to move"), "{error}");
        assert!(error.contains("master"), "{error}");
    }
}
