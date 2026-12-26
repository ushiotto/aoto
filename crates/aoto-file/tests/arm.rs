//! 録音待ちのオーディオトラックを持つプロジェクトファイルの形。

#![cfg(test)]

use std::path::Path;

use aoto_core::{Command, Session};
use aoto_file::format::{decode, encode};
use serde_json::{json, Value};

fn fixture(name: &str) -> String {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    std::fs::read_to_string(dir.join(name)).expect("fixture")
}

fn relabelled(text: &str, version: u32) -> String {
    let mut file: Value = serde_json::from_str(text).expect("json");
    file["version"] = json!(version);
    file.to_string()
}

#[test]
fn a_version_20_file_only_changes_its_number() {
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
        "moves",
        "notes",
    ] {
        let old = fixture(&format!("v20-{name}.aoto"));
        let new = fixture(&format!("v21-{name}.aoto"));
        assert_eq!(
            serde_json::from_str::<Value>(&relabelled(&old, 21)).expect("json"),
            serde_json::from_str::<Value>(&new).expect("json"),
            "{name}"
        );
        assert_eq!(
            decode(&old).expect("20"),
            decode(&new).expect("21"),
            "{name}"
        );
    }
}

/// アームは、保存しても、履歴の端まで行って戻っても同じ。前の版と書いてあるファイルは断る。
#[test]
fn an_armed_audio_track_and_its_history_survive_the_file_and_an_older_number_is_refused() {
    let text = fixture("v21-arm.aoto");
    let mut session: Session = decode(&text).expect("decode");
    let again = decode(&encode(&session).expect("encode")).expect("decode again");
    assert_eq!(session, again);
    let armed = |session: &Session| -> Vec<bool> {
        let tracks = session.project().tracks.iter();
        tracks.map(|track| track.strip.armed).collect()
    };
    assert_eq!(armed(&session), [true, true, false]);
    let project = session.project().clone();
    session.dispatch(&Command::Undo).expect("undo");
    assert_eq!(
        armed(&session),
        [true, true, false, true],
        "消したトラックは、アームしたまま戻る"
    );
    let mut steps = 1;
    while session.dispatch(&Command::Undo).is_ok() {
        steps += 1;
    }
    for _ in 0..steps {
        session.dispatch(&Command::Redo).expect("redo");
    }
    assert_eq!(session.project(), &project);
    let error = decode(&relabelled(&text, 20)).expect_err("版 20 にはない形");
    assert!(error.to_string().contains("arms an audio track"), "{error}");
}
