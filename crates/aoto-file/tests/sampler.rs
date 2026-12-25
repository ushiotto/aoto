//! 版 13 (サンプラー) の検査: 版 12 のファイルが、サンプラーの既定の設定のほかは変わらないこと、履歴、決まりに反するファイル。
//! 手順そのものは `src/migrations/v12_to_v13.rs` のテスト、見本どうしの一致は `tests/format.rs`。

#![cfg(test)]

use std::path::Path;

use aoto_core::{Command, DeviceKind, DeviceSettings, Instrument, Session};
use aoto_file::format::{decode, encode};
use aoto_file::validation::validate;
use serde_json::{json, Value};

const BEFORE: u32 = 12;
const SAMPLER: u32 = 13;

fn fixture(version: u32, name: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(format!("v{version}-{name}.aoto"));
    std::fs::read_to_string(path).expect("read fixture")
}

fn json_of(version: u32, name: &str) -> Value {
    serde_json::from_str(&fixture(version, name)).expect("json")
}

/// 開いて検査まで通すか、断った理由。
fn open(file: &Value) -> Result<Session, String> {
    let session = decode(&file.to_string()).map_err(|error| error.to_string())?;
    validate(&session).map_err(|error| error.to_string())?;
    Ok(session)
}

/// どこにあっても、音源のデバイスから、サンプラーの設定 (既定の値であること) を取る。取った数を返す。
fn without_sampler(value: &mut Value) -> usize {
    let nested = match value {
        Value::Array(items) => items.iter_mut().map(without_sampler).sum(),
        Value::Object(fields) => fields.values_mut().map(without_sampler).sum(),
        _ => 0,
    };
    let defaults = json!(DeviceSettings::default_of(DeviceKind::Instrument));
    match value.as_object_mut() {
        Some(device) if device.get("kind") == Some(&json!("instrument")) => {
            for (name, default) in defaults.as_object().expect("object") {
                if name == "sample" || name.starts_with("smp_") {
                    assert_eq!(device.remove(name).as_ref(), Some(default), "{name}");
                }
            }
            nested + 1
        }
        _ => nested,
    }
}

#[test]
fn an_older_file_gains_the_default_sampler_and_nothing_else() {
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
    ] {
        let session = decode(&fixture(BEFORE, name)).expect("decode");
        assert_eq!(validate(&session), Ok(()));
        let upgraded = encode(&session).expect("encode");
        let new = decode(&fixture(SAMPLER, name)).expect("decode");
        assert_eq!(upgraded, encode(&new).expect("encode"), "{name}");
        let mut stripped: Value = json_of(SAMPLER, name);
        assert!(without_sampler(&mut stripped) > 0, "{name}");
        stripped["version"] = json!(BEFORE);
        assert_eq!(stripped, json_of(BEFORE, name), "{name}");
    }
}

/// 前の版と書いてあるのにサンプラーを使うファイルは、断る (黙って捨てない)。
#[test]
fn an_older_file_with_a_sampler_in_it_is_not_opened() {
    let mut file = json_of(SAMPLER, "sampler");
    assert!(open(&file).is_ok());
    file["version"] = json!(BEFORE);
    let error = open(&file).expect_err("refused");
    assert!(error.contains("/devices/0/s"), "{error}");
}

#[test]
fn the_history_of_a_sampler_survives_a_save() {
    let mut session = decode(&fixture(SAMPLER, "sampler")).expect("decode");
    assert_eq!(validate(&session), Ok(()));
    // 見本の終わり: 1 つめはピアノ、2 つめは (消して戻した) レコードの音。
    let chosen: Vec<_> = (session.project().tracks.iter())
        .map(|track| {
            let id = track.sample().expect("a sample");
            let assets = &session.project().assets;
            let asset = assets.iter().find(|asset| asset.id == id);
            asset.expect("an asset").source.name.clone()
        })
        .collect();
    assert_eq!(chosen, ["piano.wav", "vinyl.wav"]);

    let mut states = Vec::new();
    while session.dispatch(&Command::Redo).is_ok() {}
    loop {
        let written = encode(&session).expect("encode");
        let read = decode(&written).expect("decode");
        assert_eq!(read.project(), session.project());
        assert_eq!(encode(&read).expect("encode"), written);
        states.push(session.project().clone());
        if session.dispatch(&Command::Undo).is_err() {
            break;
        }
    }
    assert!(states.iter().any(|project| {
        let track = project.tracks.first();
        track.is_some_and(|track| {
            track.instrument() == Instrument::Sampler && track.sample().is_none()
        })
    }));
    for state in states.iter().rev().skip(1) {
        session.dispatch(&Command::Redo).expect("redo");
        assert_eq!(session.project(), state);
    }
}

/// 範囲の外の値と、表にないアセットを指すものは、開かない。
#[test]
fn a_file_that_breaks_the_rules_of_a_sampler_is_refused() {
    let mut file = json_of(SAMPLER, "sampler");
    // 履歴との食い違いで断られないように、いまの状態だけのファイルにする。
    file["payload"]["history"] = json!({"base": 1, "undo": [], "redo": [], "next_position": 2});
    let device = "/payload/project/tracks/0/devices/0";
    let track = file["payload"]["project"]["tracks"][0]["id"].clone();
    let with = |field: &str, value: Value| {
        let mut file = file.clone();
        file.pointer_mut(device).expect("device")[field] = value;
        open(&file).map(|_| ())
    };
    assert_eq!(with("sample", json!(null)), Ok(()));
    for (field, value) in [
        ("sample", json!(999)),
        ("sample", track),
        ("sample", json!("piano.wav")),
        ("smp_start", json!(1.5)),
        ("smp_root", json!(128)),
        ("smp_release_ms", json!(0.0)),
        ("smp_mode", json!("sideways")),
        ("smp_extra", json!(1)),
    ] {
        assert!(with(field, value.clone()).is_err(), "{field}: {value}");
    }
}

/// 前の版の、`sampler` と名付けたトラックのあるファイルは、履歴ごと開ける (音源の種類ではない)。
#[test]
fn an_older_file_with_a_track_named_sampler_opens_with_its_history() {
    let file = fixture(BEFORE, "history");
    assert!(file.contains("\"Reese\""));
    for (from, to) in [("\"Reese\"", "\"sampler\""), ("\"Reese\"", "\"sample\"")] {
        let renamed: Value = serde_json::from_str(&file.replace(from, to)).expect("json");
        let mut session = open(&renamed).expect("open");
        while session.undo_depth() > 0 {
            session.dispatch(&Command::Undo).expect("undo");
        }
        while session.redo_depth() > 0 {
            session.dispatch(&Command::Redo).expect("redo");
        }
    }
}
