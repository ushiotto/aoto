//! 版 17 (オーディオクリップ) の検査: 版 16 のファイルが何も変わらないこと、履歴、版の偽り、決まりに反するファイル。

#![cfg(test)]

use std::path::Path;

use aoto_core::{Command, Session, TrackRole};
use aoto_file::format::{decode, encode, CURRENT_VERSION};
use aoto_file::validation::validate;
use serde_json::{json, Value};

const BEFORE: u32 = 16;
const CLIPS: u32 = 17;

fn fixture(version: u32, name: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(format!("v{version}-{name}.aoto"));
    std::fs::read_to_string(path).expect("read fixture")
}

fn sample() -> Value {
    serde_json::from_str(&fixture(CLIPS, "clips")).expect("json")
}

/// 開いて検査まで通すか、断った理由。
fn open(file: &Value) -> Result<Session, String> {
    let session = decode(&file.to_string()).map_err(|error| error.to_string())?;
    validate(&session).map_err(|error| error.to_string())?;
    Ok(session)
}

#[test]
fn a_version_16_file_is_a_version_17_file_as_it_is() {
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
    ] {
        let (old, new) = (fixture(BEFORE, name), fixture(CLIPS, name));
        assert_eq!(old.replacen("\"version\":16", "\"version\":17", 1), new);
        let session = decode(&old).expect("version 16");
        assert_eq!(validate(&session), Ok(()));
        // 保存すると、いまの版の番号になる。ほかは、版 17 の見本のまま。
        let now = format!("\"version\":{CURRENT_VERSION}");
        let expected = new.replacen("\"version\":17", &now, 1);
        assert_eq!(encode(&session).expect("encode"), expected, "{name}");
    }
}

/// 版 16 と書いてあるのに新しいものがあるファイルは、いまの状態にあっても、履歴のどこかにだけあっても断る。
#[test]
fn an_older_file_with_an_audio_clip_in_it_is_refused_wherever_it_is() {
    let mut file = sample();
    file["version"] = json!(BEFORE);
    let error = open(&file).expect_err("tracks");
    assert!(
        error.contains("/project/tracks/1 is an audio track"),
        "{error}"
    );
    // 役割だけを偽ったトラックのクリップも。
    file["payload"]["project"]["tracks"][1]["role"] = json!("track");
    let error = open(&file).expect_err("clips");
    assert!(
        error.contains("/project/tracks/1/clips/0 is an audio clip"),
        "{error}"
    );

    let history: Value = serde_json::from_str(&fixture(BEFORE, "history")).expect("json");
    let mut seen = std::collections::BTreeSet::new();
    for side in ["undo", "redo"] {
        let entries = file["payload"]["history"][side].as_array().expect(side);
        let changes = entries.iter().flat_map(|entry| {
            let changes = entry["changes"].as_array();
            changes.expect("changes").iter()
        });
        for change in changes.filter(|change| change.to_string().contains("\"audio\"")) {
            for target in ["undo", "redo"] {
                let mut old = history.clone();
                old["payload"]["history"][target][0]["changes"][0] = change.clone();
                let error = open(&old).expect_err("history");
                let at = format!("/history/{target}/0/changes/0");
                assert!(error.contains(&at), "{error}");
                assert!(
                    error.contains("which that version does not have"),
                    "{error}"
                );
            }
            seen.insert(change["type"].as_str().expect("type").to_owned());
        }
    }
    assert_eq!(
        seen.into_iter().collect::<Vec<_>>(),
        ["slot", "track_added", "track_removed"]
    );
    let mut old = history.clone();
    let clip_audio = file["payload"]["history"]["undo"]
        .as_array()
        .expect("undo")
        .iter()
        .find(|entry| entry["changes"][0]["type"] == "clip_audio")
        .expect("a clip_audio change");
    old["payload"]["history"]["undo"][0]["changes"][0] = clip_audio["changes"][0].clone();
    let error = open(&old).expect_err("history");
    assert!(error.contains("is a clip_audio change"), "{error}");
}

#[test]
fn the_history_of_audio_clips_survives_a_save() {
    let mut session = open(&sample()).expect("open");
    assert_eq!(session.project().tracks[1].role, TrackRole::Audio);
    let mut states = Vec::new();
    while session.dispatch(&Command::Redo).is_ok() {}
    loop {
        let written = encode(&session).expect("encode");
        let read = decode(&written).expect("decode");
        assert_eq!(validate(&read), Ok(()));
        assert_eq!(read.project(), session.project());
        assert_eq!(encode(&read).expect("encode"), written);
        states.push(session.project().clone());
        if session.dispatch(&Command::Undo).is_err() {
            break;
        }
    }
    assert!(states.len() > 20);
    for state in states.iter().rev().skip(1) {
        session.dispatch(&Command::Redo).expect("redo");
        assert_eq!(session.project(), state);
    }
}

/// 決まりに反するクリップは、開かない。
#[test]
fn a_file_that_breaks_the_rules_of_an_audio_clip_is_refused() {
    let mut file = sample();
    // 履歴との食い違いで断られないように、いまの状態だけのファイルにする。
    file["payload"]["history"] = json!({"base": 1, "undo": [], "redo": [], "next_position": 2});
    assert!(open(&file).is_ok());
    let clip = "/payload/project/tracks/1/clips/0";
    let with = |path: &str, field: &str, value: Value| {
        let mut file = file.clone();
        file.pointer_mut(path).expect("path")[field] = value;
        open(&file).map(|_| ())
    };
    let audio = format!("{clip}/audio");
    let track = file["payload"]["project"]["tracks"][1]["id"].clone();
    for (field, value) in [
        ("asset", json!(999)),
        ("asset", track),
        ("asset", json!("break.wav")),
        ("asset", Value::Null),
        ("region", json!({"start": 5, "end": 5})),
        ("region", json!({"start": 6, "end": 5})),
        ("region", json!({"start": -1, "end": 5})),
        ("region", json!({"start": 0, "end": u64::MAX})),
        ("region", json!({"start": 0, "end": 5, "middle": 2})),
        ("loop_span", json!({"start": 9, "end": 9})),
        ("start", json!(u64::MAX)),
        ("start", json!(0.5)),
        ("looping", json!(1)),
        ("gain_db", json!(24.5)),
        ("gain_db", Value::Null),
        ("transpose", json!(-48.5)),
        ("fine", json!(1e40)),
        ("fade_in_ms", json!(-1.0)),
        ("fade_out_ms", json!(1_000.5)),
        ("loop_fade_ms", json!(1e9)),
        ("warp", json!([])),
    ] {
        let shown = format!("{field}: {value}");
        assert!(with(&audio, field, value).is_err(), "{shown}");
    }
    for field in [
        "asset",
        "region",
        "start",
        "looping",
        "loop_span",
        "gain_db",
        "transpose",
        "fine",
        "fade_in_ms",
        "fade_out_ms",
        "loop_fade_ms",
    ] {
        let mut file = file.clone();
        let audio = file.pointer_mut(&audio).and_then(Value::as_object_mut);
        assert!(audio.expect("audio").remove(field).is_some());
        assert!(open(&file).is_err(), "{field} がない");
    }
    // 中身は、ちょうど 1 つ。
    assert!(with(clip, "notes", json!([])).is_err(), "両方");
    let mut neither = file.clone();
    let fields = neither.pointer_mut(clip).and_then(Value::as_object_mut);
    fields.expect("clip").remove("audio");
    assert!(open(&neither).is_err(), "どちらもない");
    assert!(with(clip, "midi", json!([])).is_err());

    // 置く先のトラックと、中身が合っている。
    let mut swapped = file.clone();
    let audio_clip = file.pointer(clip).expect("clip").clone();
    swapped["payload"]["project"]["tracks"][0]["clips"][1] = audio_clip;
    swapped["payload"]["project"]["tracks"][1]["clips"][0] = Value::Null;
    assert!(open(&swapped).is_err(), "ノートのトラックに、オーディオ");
    let mut swapped = file.clone();
    let notes = file
        .pointer("/payload/project/tracks/0/clips/0")
        .expect("clip");
    swapped["payload"]["project"]["tracks"][1]["clips"][0] = notes.clone();
    swapped["payload"]["project"]["tracks"][0]["clips"][0] = Value::Null;
    assert!(open(&swapped).is_err(), "オーディオのトラックに、ノート");
}

/// 履歴の変更が、トラックに合わない中身を置くなら、開かない (いまの状態は合っていても)。
#[test]
fn a_change_that_puts_the_wrong_kind_into_a_slot_is_refused() {
    let mut file = sample();
    let mut entry = file["payload"]["history"]["redo"][0].clone();
    let mut audio = file["payload"]["project"]["tracks"][1]["clips"][1].take();
    let mut notes = audio.clone();
    let fields = notes.as_object_mut().expect("clip");
    fields.remove("audio");
    fields.insert("notes".to_owned(), json!([]));
    audio["name"] = json!("Loop");
    entry["position"] = json!(2);
    for (track, clip, opens) in [
        (2, &audio, true),
        (2, &notes, false),
        (1, &notes, true),
        (1, &audio, false),
    ] {
        let mut entry = entry.clone();
        entry["changes"] = json!([
            {"type": "slot", "track": track, "scene": 2, "before": null, "after": clip}
        ]);
        file["payload"]["history"] =
            json!({"base": 1, "undo": [], "redo": [entry], "next_position": 3});
        let result = open(&file).map(|_| ());
        assert_eq!(result.is_ok(), opens, "track {track}: {result:?}");
    }
}

/// 版 16 になかった役割は、JSON でどう書いてあっても (serde が同じ値として読む形でも) 断る。履歴でも、ほかの種類の名前でも。
#[test]
fn no_other_spelling_of_a_new_role_gets_past_the_version() {
    let mut file: Value = serde_json::from_str(&fixture(BEFORE, "early")).expect("json");
    assert!(open(&file).is_ok());
    file["payload"]["history"] = json!({"base": 1, "undo": [], "redo": [], "next_position": 2});
    file["payload"]["project"]["scenes"] = json!([]);
    let track = &mut file["payload"]["project"]["tracks"][0];
    track["clips"] = json!([]);
    let mut bare = track.clone();
    bare["devices"] = json!([]);
    let track = track.clone();
    file["payload"]["project"]["tracks"] = json!([track]);
    for role in [json!("audio"), json!({"audio": null})] {
        for version in [BEFORE, CLIPS] {
            let mut now = file.clone();
            now["version"] = json!(version);
            now["payload"]["project"]["tracks"][0] = bare.clone();
            now["payload"]["project"]["tracks"][0]["role"] = role.clone();
            let plain = role == "audio" && version == CLIPS;
            assert_eq!(open(&now).is_ok(), plain, "{version} {role}");

            let mut undone = file.clone();
            undone["version"] = json!(version);
            let mut gone = bare.clone();
            gone["id"] = json!(900);
            gone["role"] = role.clone();
            undone["payload"]["next_id"] = json!(1_000);
            undone["payload"]["history"] = json!({"base": 1, "undo": [], "next_position": 3,
            "redo": [{"position": 2, "changes": [
                {"type": "track_added", "track": 2, "value": gone}
            ]}]});
            let result = open(&undone).map(|_| ());
            assert_eq!(
                result.is_ok(),
                plain,
                "history {version} {role}: {result:?}"
            );
        }
    }
    // ほかの名前も、書き方は 1 つ。
    file["payload"]["project"]["tracks"][0]["role"] = json!({"track": null});
    assert!(open(&file).is_err());
}
