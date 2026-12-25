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
        let real = decode(&fixture(&format!("v11-{name}.aoto"))).expect("decode");
        // あとの版で変わるもの (版の番号も) は、どちらにも同じように入る。
        assert_eq!(
            encode(&old).expect("encode"),
            encode(&real).expect("encode"),
            "{name}"
        );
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

/// 履歴の中の変更も、役割の決まりを破れない: 録音待ち、クリップ、音源、出力、センド。取り消しの段でも、やり直しの段でも。
#[test]
fn a_history_that_breaks_the_rules_of_a_role_is_refused() {
    let file: Value = serde_json::from_str(&fixture("v11-routing.aoto")).expect("json");
    let project = &file["payload"]["project"];
    let id = |track: usize| project["tracks"][track]["id"].clone();
    let clip = project["tracks"]
        .as_array()
        .expect("tracks")
        .iter()
        .flat_map(|track| track["clips"].as_array().expect("clips"))
        .find(|clip| !clip.is_null())
        .cloned()
        .unwrap_or_else(|| json!({"id": 990, "name": "x", "length_beats": 4.0, "notes": []}));
    let mut bus = project["tracks"][4].clone();
    bus["id"] = json!(991);
    bus["sends"] = json!([]);
    let with = |field: &str, value: Value| {
        let mut bus = bus.clone();
        bus[field] = value;
        bus
    };
    let mut armed = bus.clone();
    armed["strip"]["armed"] = json!(true);
    let instrument =
        json!({"id": 992, "bypassed": false, "kind": "instrument", "instrument": "saw"});
    let added = |value: Value| json!({"type": "track_added", "track": 7, "value": value});
    // 5 番めのリターンと、3 番めのグループについて。
    let ret = id(4);
    let group = id(2);
    let send = json!({"to": group, "level_db": 0.0, "pre": false});
    let table = [
        (
            json!({"type": "strip_switch", "track_id": ret, "switch": "armed", "before": false, "after": true}),
            "armed",
        ),
        (
            json!({"type": "strip_switch", "track_id": group, "switch": "armed", "before": false, "after": true}),
            "armed",
        ),
        (
            json!({"type": "slot", "track": 5, "scene": 1, "before": null, "after": clip}),
            "slot",
        ),
        (
            json!({"type": "device_added", "track": 5, "device": 1, "value": instrument}),
            "instrument",
        ),
        (
            json!({"type": "output", "track_id": ret, "before": null, "after": group}),
            "a return always plays into the master",
        ),
        (
            json!({"type": "send", "track_id": id(0), "to": group, "before": null, "after": send}),
            "not a return",
        ),
        (added(armed), "armed"),
        (added(with("clips", json!([null]))), "slots"),
        (added(with("devices", json!([instrument]))), "instrument"),
        (added(with("output", group.clone())), "a return always"),
        (added(with("sends", json!([send]))), "not a return"),
    ];
    let read = |change: Option<&Value>| {
        let mut file = file.clone();
        let redo: Vec<Value> = change
            .map(|change| json!({"position": 2, "changes": [change]}))
            .into_iter()
            .collect();
        file["payload"]["history"] =
            json!({"base": 1, "undo": [], "redo": redo, "next_position": 3});
        file["payload"]["next_id"] = json!(1000);
        let session = decode(&file.to_string()).map_err(|error| error.to_string())?;
        validate(&session).map_err(|error| error.to_string())?;
        Ok::<_, String>(())
    };
    assert_eq!(read(None), Ok(()));
    let soloed = json!({"type": "strip_switch", "track_id": ret, "switch": "soloed", "before": false, "after": true});
    assert_eq!(read(Some(&soloed)), Ok(()));
    for (change, says) in &table {
        let error = read(Some(change)).expect_err(says);
        assert!(error.contains(says), "{change}: {error}");
    }
}

/// 音の行き先の検査は、センドの数に比例する時間で終わる: いない宛先が何十万も並んでいても、輪を探す前に断る。
#[test]
fn a_file_with_a_mountain_of_sends_is_refused_at_once() {
    let mut file: Value = serde_json::from_str(&fixture("v11-routing.aoto")).expect("json");
    let history = json!({"base": 1, "undo": [], "redo": [], "next_position": 2});
    file["payload"]["history"] = history;
    let to = file["payload"]["project"]["tracks"][4]["id"].clone();
    let far = (0..200_000).map(|n| json!({"to": 1_000 + n, "level_db": 0.0, "pre": false}));
    // 1 番めのトラックが、山を持つリターンへ送る (輪を探す順に、山が 2 度めに当たる)。
    file["payload"]["project"]["tracks"][0]["sends"] =
        json!([{"to": to, "level_db": 0.0, "pre": false}]);
    file["payload"]["project"]["tracks"][4]["sends"] = far.collect();
    let session = decode(&file.to_string());
    let started = std::time::Instant::now();
    let error = session
        .map_err(|error| error.to_string())
        .and_then(|session| validate(&session).map_err(|error| error.to_string()))
        .expect_err("refused");
    assert!(error.contains("not a return"), "{error}");
    let took = started.elapsed();
    assert!(took.as_secs() < 5, "{took:?}");
}
