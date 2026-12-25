//! 版 11 (リターン・グループ・センド) の検査: 版 10 のファイルを上げた結果、履歴、行き先の決まりに反するファイル。
//! 手順そのものは `src/migrations/v10_to_v11.rs` のテスト、見本どうしの一致は `tests/format.rs`。

#![cfg(test)]

use std::path::Path;

use aoto_core::{Command, TrackRole};
use aoto_file::format::{decode, encode};
use aoto_file::validation::validate;
use serde_json::{json, Value};

fn fixture(name: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name);
    std::fs::read_to_string(path).expect("read fixture")
}

/// 版 10 のファイルを読んで保存し直すと、版 11 の aoto が同じスクリプトで作ったファイルと、1 バイトも違わない。
#[test]
fn a_version_10_file_becomes_what_version_11_writes() {
    for name in [
        "early",
        "history",
        "mixer",
        "transport",
        "devices",
        "launch",
        "assets",
    ] {
        let old = decode(&fixture(&format!("v10-{name}.aoto"))).expect("decode");
        assert_eq!(validate(&old), Ok(()));
        let tracks = &old.project().tracks;
        assert!(tracks
            .iter()
            .all(|t| t.role == TrackRole::Track && t.output.is_none() && t.sends.is_empty()));
        let real = fixture(&format!("v11-{name}.aoto"));
        assert_eq!(encode(&old).expect("encode"), real.trim_end(), "{name}");
    }
}

#[test]
fn the_history_of_routing_survives_a_save() {
    let mut session = decode(&fixture("v11-routing.aoto")).expect("decode");
    assert_eq!(validate(&session), Ok(()));
    let roles: Vec<TrackRole> = session.project().tracks.iter().map(|t| t.role).collect();
    let expected = [
        TrackRole::Track,
        TrackRole::Track,
        TrackRole::Group,
        TrackRole::Group,
        TrackRole::Return,
        TrackRole::Return,
    ];
    assert_eq!(roles, expected);
    let full = session.project().clone();
    assert_eq!(full.tracks[0].output, Some(full.tracks[2].id));
    assert_eq!(full.tracks[1].sends.len(), 2);
    for _ in 0..2 {
        session.dispatch(&Command::Redo).expect("redo");
    }
    assert_eq!(session.project().tracks[0].output, None);
    assert_eq!(session.project().tracks[1].sends.len(), 1);
    let reloaded = decode(&encode(&session).expect("encode")).expect("decode");
    assert_eq!(reloaded, session);
    while session.dispatch(&Command::Undo).is_ok() {}
    assert_eq!(session.project().tracks, []);
}

/// 輪、いない宛先、種類の違う宛先、並びの乱れ、範囲の外の量、クリップや音源を持つリターンは、開かない。
/// 版 10 と書いてあるのに版 11 の項目を持つファイルは、開くときに断る (黙って書き換えない)。
#[test]
fn a_version_10_file_with_routing_in_it_is_not_opened() {
    let plain: Value = serde_json::from_str(&fixture("v10-mixer.aoto")).expect("json");
    assert!(decode(&plain.to_string()).is_ok());
    for (field, value) in [
        ("role", json!("group")),
        ("output", json!(null)),
        ("sends", json!([])),
    ] {
        let mut file = plain.clone();
        file["payload"]["project"]["tracks"][0][field] = value;
        let error = decode(&file.to_string()).expect_err(field).to_string();
        assert!(error.contains(field), "{field}: {error}");
    }
}

#[test]
fn a_file_that_breaks_the_routing_rules_is_refused() {
    let file: Value = serde_json::from_str(&fixture("v11-routing.aoto")).expect("json");
    let id = |track: usize| file["payload"]["project"]["tracks"][track]["id"].clone();
    let send = |to: usize, level: f64| json!({"to": id(to), "level_db": level, "pre": false});
    let instrument =
        json!([{"id": 999, "bypassed": false, "kind": "instrument", "instrument": "saw"}]);
    for (pointer, value, says) in [
        ("3/output", id(2), "loop"),
        ("2/output", id(2), "loop"),
        ("0/output", id(1), "not a group"),
        ("0/output", json!(12345), "not a group"),
        ("4/output", id(2), "a return always plays into the master"),
        ("5/sends", json!([send(4, 0.0)]), "loop"),
        ("0/sends", json!([send(2, 0.0)]), "not a return"),
        ("0/sends/0/to", json!(12345), "not a return"),
        (
            "0/sends",
            json!([send(5, 0.0), send(4, 0.0)]),
            "not in order",
        ),
        (
            "0/sends",
            json!([send(4, 0.0), send(4, 0.0)]),
            "not in order",
        ),
        ("0/sends/0/level_db", json!(6.5), "send level"),
        ("4/clips", json!([null]), "clip slot"),
        ("4/strip/armed", json!(true), "armed"),
        ("4/devices", instrument, "instrument"),
        ("0/role", json!("bus"), "unknown variant"),
    ] {
        let mut file = file.clone();
        // 履歴との食い違いで断られないように、いまの状態だけのファイルにする。
        let history = json!({"base": 1, "undo": [], "redo": [], "next_position": 2});
        file["payload"]["history"] = history;
        decode(&file.to_string())
            .map_err(|e| e.to_string())
            .and_then(|s| validate(&s).map_err(|e| e.to_string()))
            .expect("the file without its history");
        let at = format!("/payload/project/tracks/{pointer}");
        *file.pointer_mut(&at).expect(pointer) = value;
        let error = decode(&file.to_string())
            .map_err(|error| error.to_string())
            .and_then(|session| validate(&session).map_err(|error| error.to_string()))
            .expect_err(pointer);
        assert!(error.contains(says), "{pointer}: {error}");
    }
}
