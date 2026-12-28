//! 曲を持つトラックのあるプロジェクトファイルの形 (#49)。

#![cfg(test)]

use std::path::Path;

use aoto_core::{Command, Session};
use aoto_file::format::{decode, encode};
use aoto_file::validation::validate;
use serde_json::{json, Value};

fn fixture(name: &str) -> String {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    std::fs::read_to_string(dir.join(name)).expect("fixture")
}

fn sample() -> Session {
    let session = decode(&fixture("v27-song.aoto")).expect("open");
    validate(&session).expect("valid");
    session
}

fn json_of(session: &Session) -> Value {
    serde_json::from_str(&encode(session).expect("encode")).expect("json")
}

fn opens(file: &Value) -> bool {
    decode(&file.to_string()).is_ok_and(|session| validate(&session).is_ok())
}

/// 前の版のファイルは、番号のほかは変わらず、空の曲として開く。
#[test]
fn a_version_26_file_only_changes_its_number_and_has_no_song() {
    let names = [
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
        "arm",
        "envelopes",
        "monitor",
        "warp",
        "lfo",
        "chorus",
    ];
    for name in names {
        let old = fixture(&format!("v26-{name}.aoto"));
        let session = decode(&old).expect("26");
        assert_eq!(session.project().placements(), 0);
        let renumbered = old
            .trim_end()
            .replacen("\"version\":26", "\"version\":27", 1);
        assert_eq!(
            encode(&session).expect("save").trim_end(),
            renumbered,
            "{name}"
        );
        let new = fixture(&format!("v27-{name}.aoto"));
        assert_eq!(renumbered, new.trim_end(), "{name}");
    }
}

/// いまの状態にも、Undo と Redo にも曲があり、どの段で保存しても読め、端まで戻してやり直しても同じところへ来る。
#[test]
fn the_sample_holds_a_song_in_the_project_and_on_both_sides_of_the_history() {
    let mut session = sample();
    let project = session.project().clone();
    assert!(project.tracks.iter().all(|track| !track.song.is_empty()));
    let stems = project.tracks.iter().flat_map(|track| &track.song);
    assert!(stems.filter(|own| own.stem.is_some()).count() >= 2);
    let file = json_of(&session);
    for side in ["undo", "redo"] {
        let side = file["payload"]["history"][side].to_string();
        assert!(side.contains("\"type\":\"song\""), "{side}");
    }
    let mut undone = 0;
    while session.dispatch(&Command::Undo).is_ok() {
        undone += 1;
        let again = decode(&encode(&session).expect("save")).expect("open");
        validate(&again).expect("valid");
        assert_eq!(again.project(), session.project());
    }
    for _ in 0..undone {
        session.dispatch(&Command::Redo).expect("redo");
    }
    assert_eq!(session.project(), &project);
}

/// 版 26 と名乗るファイルに曲があれば断る: いまの状態だけ、Undo だけ、Redo だけのどれでも。曲の上のクリップを直す変更だけでも。
#[test]
fn a_version_26_file_with_a_song_is_refused_wherever_the_song_is() {
    let refused = |mut file: Value| {
        file["version"] = json!(26);
        let error = decode(&file.to_string()).expect_err("版 26 にはない形");
        assert!(error.to_string().contains("has a song"), "{error}");
    };
    // いまの状態だけ。
    let mut now = json_of(&sample());
    for side in ["undo", "redo"] {
        now["payload"]["history"][side] = json!([]);
    }
    refused(now);
    // Redo だけ (はじめまで戻したもの) と、Undo だけ (曲を空にしたもの)。
    let mut session = sample();
    while session.dispatch(&Command::Undo).is_ok() {}
    assert_eq!(session.project().placements(), 0);
    refused(json_of(&session));
    let mut session = sample();
    for track in 1..=3 {
        while !session.project().tracks[track - 1].song.is_empty() {
            let command = Command::ArrangeRemove {
                track: track.into(),
                placement: 1.into(),
            };
            session.dispatch(&command).expect("remove");
        }
    }
    let file = json_of(&session);
    assert_eq!(file["payload"]["history"]["redo"], json!([]));
    refused(file);
    // 履歴の、曲の上のクリップを指す変更 1 つ。
    let mut session = sample();
    let clip = session.project().tracks[0].song[0].clip.id;
    let command = Command::ClipSetLength {
        track: 1.into(),
        scene: clip.into(),
        beats: 2.0,
    };
    session.dispatch(&command).expect("edit");
    let mut file = json_of(&session);
    let undo = file["payload"]["history"]["undo"].as_array_mut();
    let last = undo.expect("undo").pop().expect("entry");
    assert!(last.to_string().contains("\"type\":\"clip_length\""));
    file["payload"]["history"]["undo"] = json!([last]);
    for track in file["payload"]["project"]["tracks"]
        .as_array_mut()
        .expect("tracks")
    {
        track.as_object_mut().expect("object").remove("song");
    }
    refused(file);
}

/// 壊れた曲 1 つ: `song` (いまの曲か、変更の `added`) と、ほかのトラックのクリップ。
type Damage = fn(&mut Vec<Value>);

/// 壊し方と名前。どれも、元の並びは正しい (2 つ以上の配置がある)。
const DAMAGES: [(&str, Damage); 16] = [
    ("overlap", |song| song[1]["start"] = json!(0.0)),
    ("order", |song| song.reverse()),
    ("short", |song| {
        song[0]["end"] = json!(song[0]["start"].as_f64().expect("beats") + 0.05);
    }),
    ("backwards", |song| song[0]["end"] = json!(0.0)),
    ("off the ticks", |song| song[0]["offset"] = json!(1e-9)),
    ("negative", |song| song[0]["start"] = json!(-1.0)),
    ("past the end", |song| {
        song.last_mut().expect("last")["end"] = json!(1_000_001.0);
    }),
    ("offset", |song| song[0]["offset"] = json!(1e9)),
    ("same clip", |song| {
        song[1]["clip"]["id"] = song[0]["clip"]["id"].clone();
    }),
    ("not given out yet", |song| {
        song[0]["clip"]["id"] = json!(99_999);
    }),
    ("strange stem", |song| song[0]["stem"] = json!(99_999)),
    ("stem of a track", |song| song[0]["stem"] = json!(1)),
    ("launch settings", |song| {
        song[0]["clip"]["launch"]["mode"] = json!("toggle");
    }),
    ("line to nowhere", |song| {
        let to = json!({ "type": "device_param", "device": 9_999, "param": "gain_db" });
        song[0]["clip"]["envelopes"] = json!([{ "target": to, "points":
            [{ "beat": 0.0, "value": 0.0, "shape": "linear" }] }]);
    }),
    ("unknown field", |song| song[0]["more"] = json!(1)),
    ("missing field", |song| {
        song[0].as_object_mut().expect("object").remove("offset");
    }),
];

/// 曲を 2 つの配置で持ち、履歴のないファイル。
fn plain() -> Value {
    let mut file = json_of(&sample());
    for side in ["undo", "redo"] {
        file["payload"]["history"][side] = json!([]);
    }
    file
}

#[test]
fn a_damaged_song_is_refused() {
    let file = plain();
    assert!(opens(&file));
    for (name, damage) in DAMAGES {
        let mut broken = file.clone();
        let song = &mut broken["payload"]["project"]["tracks"][0]["song"];
        damage(song.as_array_mut().expect("song"));
        assert_ne!(broken, file, "{name}");
        assert!(!opens(&broken), "{name}");
    }
}

/// いまの状態は正しく、Redo の先だけが壊れている。
#[test]
fn a_song_damaged_only_in_the_redo_history_is_refused() {
    let mut session = decode(&plain().to_string()).expect("open");
    // 1 つの変更で、2 つの配置が現れる編集 (真ん中で分ける) を、Redo に置く。
    let command = Command::ArrangeSplit {
        track: 1.into(),
        placement: 1.into(),
        at: (session.project().tracks[0].song[0].start.to_f64() + 1.0).into(),
    };
    session.dispatch(&command).expect("split");
    session.dispatch(&Command::Undo).expect("undo");
    let file = json_of(&session);
    assert!(opens(&file));
    for (name, damage) in DAMAGES {
        let mut broken = file.clone();
        let change = &mut broken["payload"]["history"]["redo"][0]["changes"][0];
        assert_eq!(change["type"], "song");
        damage(change["added"].as_array_mut().expect("added"));
        assert_ne!(broken, file, "{name}");
        assert!(!opens(&broken), "{name}");
    }
    // 消すものが、そこにあるものと違う。
    let mut broken = file.clone();
    let change = &mut broken["payload"]["history"]["redo"][0]["changes"][0];
    change["removed"][0]["clip"]["name"] = json!("other");
    assert!(!opens(&broken));
}

/// ノートのクリップを、そのまま、オーディオトラックの曲に移したもの。
#[test]
fn a_clip_of_the_wrong_kind_in_a_song_is_refused() {
    let mut file = plain();
    let tracks = &mut file["payload"]["project"]["tracks"];
    let moved = tracks[0]["song"].as_array_mut().expect("song").remove(0);
    assert!(moved["clip"]["notes"].is_array());
    let mut fits = file.clone();
    fits["payload"]["project"]["tracks"][1]["song"] = json!([moved]);
    assert!(opens(&fits));
    file["payload"]["project"]["tracks"][2]["song"] = json!([moved]);
    assert!(!opens(&file));
}

/// 音声ファイルの表にない音を使う配置は断る。
#[test]
fn a_song_whose_sound_is_missing_is_refused() {
    let mut file = plain();
    let song = &mut file["payload"]["project"]["tracks"][2]["song"];
    song[0]["clip"]["audio"]["asset"] = json!(1);
    assert!(!opens(&file));
    let mut file = plain();
    file["payload"]["project"]
        .as_object_mut()
        .expect("project")
        .remove("assets");
    assert!(!opens(&file));
}

/// 数の上限 (4,096) は、いまの状態にも、Redo の先の状態にも効く。
#[test]
fn a_song_with_too_many_placements_is_refused_also_in_the_redo_history() {
    let mut session = Session::demo();
    let add = |index: u32| Command::ArrangeAdd {
        track: 1.into(),
        scene: 1.into(),
        start: f64::from(index).into(),
        length: Some(1.0),
    };
    let adds: Vec<Command> = (0..4_095).map(add).collect();
    session.transact(&adds, None, None).expect("a long song");
    session.dispatch(&add(5_000)).expect("the last one");
    session.dispatch(&Command::Undo).expect("undo");
    let file = json_of(&session);
    assert!(opens(&file));
    // Redo で入る 1 つを、2 つにする (ID は、もう消えたクリップのものではなく、新しいもの)。
    let next = file["payload"]["next_id"].as_u64().expect("next");
    let mut more = file;
    more["payload"]["next_id"] = json!(next + 1);
    let mut extra = more["payload"]["history"]["redo"][0]["changes"][0]["added"][0].clone();
    extra["start"] = json!(6_000.0);
    extra["end"] = json!(6_001.0);
    extra["clip"]["id"] = json!(next);
    extra["clip"]["notes"] = json!([]);
    let mut within = more.clone();
    let added = &mut more["payload"]["history"]["redo"][0]["changes"][0]["added"];
    added.as_array_mut().expect("added").push(extra.clone());
    assert!(!opens(&more));
    // 同じ 1 つが、いまの状態に入るなら、4,096 個めまで。
    for side in ["undo", "redo"] {
        within["payload"]["history"][side] = json!([]);
    }
    let songs = |file: &mut Value, own: Value| {
        let song = &mut file["payload"]["project"]["tracks"][0]["song"];
        song.as_array_mut().expect("song").push(own);
    };
    songs(&mut within, extra.clone());
    assert!(opens(&within));
    extra["start"] = json!(7_000.0);
    extra["end"] = json!(7_001.0);
    extra["clip"]["id"] = json!(next + 1);
    within["payload"]["next_id"] = json!(next + 2);
    songs(&mut within, extra);
    assert!(!opens(&within));
}
