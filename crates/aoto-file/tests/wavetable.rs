//! ウェーブテーブルの音源 (版 41 から) のある、プロジェクトファイルの形 (#48)。

#![cfg(test)]

use std::path::Path;

use aoto_core::{Command, Session};
use aoto_file::format::decode;
use serde_json::{json, Value};

fn dir() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures")
}

fn fixture(name: &str) -> String {
    std::fs::read_to_string(dir().join(name)).expect(name)
}

fn json_of(text: &str) -> Value {
    serde_json::from_str(text).expect("json")
}

fn opens(file: &Value) -> Result<Session, String> {
    let session = decode(&file.to_string()).map_err(|error| error.to_string())?;
    aoto_file::validation::validate(&session).map_err(|error| error.to_string())?;
    Ok(session)
}

/// 音源の `wt_*` を外す。外した数を返す。
fn strip(value: &mut Value) -> usize {
    match value {
        Value::Object(fields) => {
            let before = fields.len();
            fields.retain(|name, _| !name.starts_with("wt_"));
            before - fields.len() + fields.values_mut().map(strip).sum::<usize>()
        }
        Value::Array(items) => items.iter_mut().map(strip).sum(),
        _ => 0,
    }
}

/// 版 40 のどの見本も開き、同じスクリプトの版 41 の見本と同じものになる。違うのは、版の番号と `wt_*` の既定値だけ。
#[test]
fn files_of_version_40_only_gain_the_defaults() {
    let mut seen = 0;
    for entry in std::fs::read_dir(dir()).expect("fixtures") {
        let name = entry.expect("entry").file_name();
        let name = name.to_str().expect("a name").to_owned();
        let Some(rest) = name.strip_prefix("v40-") else {
            continue;
        };
        let (old, new) = (fixture(&name), fixture(&format!("v41-{rest}")));
        let opened = |text: &str| decode(text).expect("a file");
        assert_eq!(opened(&old), opened(&new), "{name}");
        let mut new = json_of(&new);
        assert_eq!(strip(&mut new) % 7, 0, "{name}");
        new["version"] = json!(40);
        assert_eq!(new, json_of(&old), "{name}");
        seen += 1;
    }
    assert!(seen > 30, "{seen}");
}

/// 見本は、端から端まで Undo と Redo ができる。
#[test]
fn every_step_of_the_sample_can_be_undone_and_redone() {
    let mut session = opens(&json_of(&fixture("v41-wavetable.aoto"))).expect("open");
    let shown = session.project().clone();
    let mut undone = 0;
    while session.dispatch(&Command::Undo).is_ok() {
        undone += 1;
    }
    assert!(undone >= 20 && session.project().tracks.is_empty());
    for _ in 0..undone {
        session.dispatch(&Command::Redo).expect("redo");
    }
    assert_eq!(*session.project(), shown);
}

/// ウェーブテーブルは、版 40 とは名乗れない。範囲の外の値と、知らない表は断る。
#[test]
fn the_wavetable_synth_needs_version_41_and_is_checked() {
    let sample = json_of(&fixture("v41-wavetable.aoto"));
    let mut old = sample.clone();
    old["version"] = json!(40);
    assert!(opens(&old)
        .expect_err("refused")
        .contains("the wavetable synth"));
    // 設定を外して名乗っても、選んだ段が残っていれば分かる。
    strip(&mut old);
    let error = opens(&old).expect_err("refused");
    assert!(error.contains("the wavetable synth"), "{error}");
    for (key, value) in [
        ("wt_position", json!(1.5)),
        ("wt_warp", json!(-0.1)),
        ("wt_amount", json!(-1.01)),
        ("wt_table", json!("saw")),
        ("wt_decay_ms", json!(0)),
        ("wt_sustain", Value::Null),
    ] {
        let mut file = sample.clone();
        file["payload"]["project"]["tracks"][0]["devices"][0][key] = value.clone();
        assert!(opens(&file).is_err(), "{key} {value}");
    }
}
