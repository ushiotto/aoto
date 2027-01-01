//! プロジェクトファイルの読み込みが、コマンドでは作れない中身を必ず断ること。
//! (断ったときに、開いているプロジェクトが一切変わらないことは `aoto-app/tests/execute.rs` が確かめる。)

#![cfg(test)]

use std::path::Path;

use aoto_core::{
    ChainPart, Clip, ClipContent, ClipLaunchSettings, Command, Device, DeviceKind, DeviceSettings,
    Distortion, Filter, Generation, Instrument, LaunchMode, LaunchQuantize, Master, Monitor, Note,
    Pad, PadSettings, PadUse, ParamId, ParamValue, Project, Range, SamplerSettings, Scene, Session,
    Strip, Track, MAX_BPM, MAX_CLIP_BEATS, MAX_NOTES_PER_CLIP, MAX_TRACKS, MIN_BPM,
};
use aoto_engine::Engine;
use aoto_file::MAX_FILE_BYTES;
use proptest::prelude::*;
use serde_json::{json, Value};

/// テストごとの一時ファイル。
fn temp(name: &str) -> aoto_cases::Held {
    aoto_cases::Folder::new(&format!("validation-{name}")).holding("song.aoto")
}

/// `text` を中身とするファイルを読む。
fn open_text(name: &str, text: &str) -> Result<Session, String> {
    let path = temp(name);
    std::fs::write(&path, text).expect("write");
    let result = open(&path);
    let _ = std::fs::remove_file(&path);
    result
}

fn open(path: &Path) -> Result<Session, String> {
    aoto_file::load(path).map_err(|error| error.to_string())
}

/// 手で組み立てるものの、仮の ID。ファイルから読むのと同じ入口 (JSON) で作る。
/// 組み立て終えたプロジェクトは [`numbered`] に通して、1 つずつ別の ID にする。
fn id<T: serde::de::DeserializeOwned>() -> T {
    serde_json::from_value(json!(0)).expect("id")
}

/// 手で組み立てたプロジェクトの ID を、1 から順に振り直す。
fn numbered(project: &Project) -> Project {
    let mut json = serde_json::to_value(project).expect("serialize");
    let mut next = 0;
    let mut fresh = |entity: &mut Value| {
        next += 1;
        entity["id"] = json!(next);
    };
    for scene in json["scenes"].as_array_mut().expect("scenes") {
        fresh(scene);
    }
    for track in json["tracks"].as_array_mut().expect("tracks") {
        fresh(track);
        for device in track["devices"].as_array_mut().expect("devices") {
            fresh(device);
        }
        for pad in track
            .get_mut("pads")
            .and_then(Value::as_array_mut)
            .into_iter()
            .flatten()
        {
            fresh(pad);
        }
        for clip in track["clips"].as_array_mut().expect("clips") {
            if clip.is_null() {
                continue;
            }
            fresh(clip);
            for note in clip["notes"].as_array_mut().expect("notes") {
                fresh(note);
            }
        }
    }
    serde_json::from_value(json).expect("deserialize")
}

/// 手で組み立てたプロジェクトだけを持つ (履歴のない) セッション。ファイルと同じ入口 (JSON) で作る。
fn session_of(project: &Project) -> Session {
    let project = serde_json::to_value(numbered(project)).expect("serialize");
    let count = project.to_string().matches(r#""id":"#).count();
    serde_json::from_value(json!({
        "project": project,
        "history": {"base": 0, "undo": [], "redo": [], "next_position": 1},
        "revision": 0,
        "next_id": count + 1,
    }))
    .expect("session")
}

/// Undo 履歴 3 つ、Redo 履歴 1 つを持つ正しいファイルの中身 (いまの版の封筒)。
/// トラック 2 / シーン 3 (Bass / Drop) はノート 8 個のクリップ。保存したときは再生中 (ファイルには入らない)。
fn valid_file() -> Value {
    let mut session = Session::demo();
    for command in [
        Command::SceneLaunch { scene: 3.into() },
        Command::tune(6, ParamId::DriveDb, 6.0),
        Command::tune(2, ParamId::CrushBits, 8),
        Command::TempoSet { bpm: 140.0 },
        Command::tune(1, ParamId::GainDb, 3.0),
        Command::Undo,
    ] {
        session.dispatch(&command).expect("command");
    }
    let text = aoto_file::format::encode(&session).expect("encode");
    serde_json::from_str(&text).expect("json")
}

/// 途中で拍子の変わる曲の、正しいファイルの中身。変化は、いまの状態にも、Undo と Redo にもある。
fn changing_file() -> Value {
    let mut session = Session::demo().without_history();
    let set = |at: f64, numerator| Command::SignatureChangeSet {
        at: at.into(),
        numerator,
        denominator: 4,
    };
    for command in [set(4.0, 3), set(10.0, 5), set(20.0, 7), Command::Undo] {
        session.dispatch(&command).expect("command");
    }
    let text = aoto_file::format::encode(&session).expect("encode");
    serde_json::from_str(&text).expect("json")
}

/// ペイロードの `pointer` の場所を `value` に置き換えたファイルの中身。
fn with(pointer: &str, value: Value) -> Value {
    let mut file = valid_file();
    let payload = &mut file["payload"];
    if let Some(target) = payload.pointer_mut(pointer) {
        *target = value;
    } else {
        // まだない項目は、足す (入れ物は、もうあること)。
        let (parent, key) = pointer.rsplit_once('/').expect("pointer");
        let parent = payload.pointer_mut(parent).expect("pointer");
        let parent = parent.as_object_mut().expect("object");
        parent.insert(key.to_owned(), value);
    }
    file
}

/// 開けないこと、エラー文に `expected` がすべて入っていることを確かめる。
fn assert_refused(name: &str, file: &Value, expected: &[&str]) {
    let Err(error) = open_text(name, &file.to_string()) else {
        panic!("{name}: the file was accepted")
    };
    for part in expected {
        assert!(error.contains(part), "{name}: {error:?} lacks {part:?}");
    }
}

#[test]
fn the_valid_file_loads_with_its_history() {
    let session = open_text("valid", &valid_file().to_string()).expect("open");
    assert_eq!(session.project().tempo_at_start(), 140.0);
    assert_eq!(session.undo_depth(), 3);
    assert_eq!(session.redo_depth(), 1);
}

#[test]
fn files_from_before_sound_shaping_still_load() {
    let old = r#"{"project":{"tempo":120.0,"scenes":[{"name":"A"}],"tracks":[
        {"name":"Bass","gain_db":-3.0,"drive_db":12.0,"playing":1,"clips":[
            {"name":"Riff","length_beats":4.0,"notes":[
                {"pitch":41,"start":0.0,"length":0.5,"velocity":100}]}]}]},
        "undo":[{"tempo":120.0,"scenes":[],"tracks":[]}],"redo":[]}"#;
    let session = open_text("old", old).expect("old file");
    let track = &session.project().tracks[0];
    assert_eq!(track.instrument(), Instrument::Saw);
    assert_eq!(track.number(ParamId::CutoffHz), Some(1000.0));
    assert_eq!(track.number(ParamId::GainDb), Some(-3.0));
    assert_eq!(track.number(ParamId::DriveDb), Some(12.0));
    assert_eq!(session.runtime().playing(), [], "opening stops playback");
    assert!(session.runtime().playing_clip(track).is_none());
}

// 監査 (#15) の P0: scenes が 1 つで clips が空のファイルを開いてシーンを起動すると、範囲外で panic した。
#[test]
fn a_track_without_a_slot_for_every_scene_is_refused() {
    let file = json!({
        "project": {
            "tempo": 120.0,
            "scenes": [{"name": "A"}],
            "tracks": [{"name": "T", "gain_db": 0.0, "drive_db": 0.0, "clips": [], "playing": null}],
        },
        "undo": [],
        "redo": [],
    });
    assert_refused(
        "empty-clips",
        &file,
        &[
            "empty-clips",
            "current project: track 1:",
            "0 slots for 1 scenes",
        ],
    );
}

// 監査 (#15) の P0: crush_bits = 32 が通ると、エンジンの `1u32 << 32` が panic した。
#[test]
fn crush_bits_beyond_the_command_limit_are_refused() {
    assert_refused(
        "crush-bits-32",
        &with("/project/tracks/0/devices/2/crush_bits", json!(32)),
        &[
            "current project: track 1 / device 3:",
            "crush_bits must be 0 (off) or a whole number between 1 and 16 bits",
            "found 32",
        ],
    );
}

/// 1 か所だけ壊したファイル: 場所 (JSON pointer)、入れる値 (JSON)、エラー文に入っているはずの文。
/// 場所の `T` はトラック 2、`C` はそのシーン 3 のクリップ、`N` はそのノート 5。
const BROKEN: &[(&str, &str, &str)] = &[
    (
        "/project/tempo",
        "0",
        "current project: invalid value: tempo must be",
    ),
    ("/project/tempo", "0", "(found 0)"),
    (
        "/project/tempo",
        "1000",
        "current project: invalid value: tempo must be",
    ),
    (
        "T/devices/4/gain_db",
        "-71",
        "track 2 / device 5: gain_db must be between -70 and 24 dB, found -71",
    ),
    (
        "T/devices/1/drive_db",
        "-1",
        "track 2 / device 2: drive_db must be between 0 and 48 dB, found",
    ),
    (
        "T/devices/1/drive_db",
        "49",
        "track 2 / device 2: drive_db must be between 0 and 48 dB, found",
    ),
    (
        "T/devices/2/crush_bits",
        "17",
        "track 2 / device 3: crush_bits must be",
    ),
    (
        "T/devices/2/crush_rate_hz",
        "10",
        "track 2 / device 3: crush_rate_hz must be 0 (off) or between 50 and 48000 Hz, found 10",
    ),
    (
        "T/devices/3/cutoff_hz",
        "0",
        "track 2 / device 4: cutoff_hz must be between 20 and 20000 Hz, found 0",
    ),
    (
        "T/devices/3/resonance",
        "1.5",
        "track 2 / device 4: resonance must be between 0 and 1",
    ),
    (
        "T/devices/3/resonance",
        "-0.1",
        "track 2 / device 4: resonance must be between 0 and 1",
    ),
    (
        "T/clips",
        "[]",
        "track 2: a track needs one clip slot per scene",
    ),
    ("T/clips", "[]", "0 slots for 6 scenes"),
    (
        "C/length_beats",
        "0",
        "track 2 / scene 3: invalid value: the length of this clip must be",
    ),
    (
        "C/length_beats",
        "-4",
        "track 2 / scene 3: invalid value: the length of this clip must be",
    ),
    (
        "C/length_beats",
        "2000",
        "track 2 / scene 3: invalid value: the length of this clip must be",
    ),
    // クリップを縮めると、後ろのノートがクリップの外に残る。
    (
        "C/length_beats",
        "1",
        "track 2 / scene 3 / note 3: invalid value: note start must be",
    ),
    (
        "N/pitch",
        "128",
        "track 2 / scene 3 / note 5: invalid value: pitch must be",
    ),
    ("N/pitch", "128", "(found 128)"),
    (
        "N/velocity",
        "0",
        "track 2 / scene 3 / note 5: invalid value: velocity must be",
    ),
    (
        "N/velocity",
        "128",
        "track 2 / scene 3 / note 5: invalid value: velocity must be",
    ),
    (
        "N/start",
        "-1",
        "track 2 / scene 3 / note 5: invalid value: note start must be",
    ),
    (
        "N/start",
        "4",
        "track 2 / scene 3 / note 5: invalid value: note start must be",
    ),
    (
        "N/length",
        "0",
        "track 2 / scene 3 / note 5: invalid value: note length must be",
    ),
    (
        "N/length",
        "2000",
        "track 2 / scene 3 / note 5: invalid value: note length must be",
    ),
    // 履歴の中の変更も、適用した結果を同じように検査する (取り消した結果も、やり直した結果も)。
    (
        "/history/undo/1/changes/0/before",
        "32",
        "undo history entry 2: invalid parameter: crush_bits must be",
    ),
    (
        "/history/undo/2/changes/0/before",
        "0",
        "undo history entry 3: invalid value: tempo must be",
    ),
    (
        "/history/redo/0/changes/0/after",
        "99",
        "redo history entry 1: invalid parameter: gain_db must be",
    ),
    // 変更の前提が、その時点の状態と合わない。
    (
        "/history/undo/2/changes/0/after",
        "141",
        "undo history entry 3: the history does not fit the project: the tempo is not 141",
    ),
    // パラメータの変更の宛先は ID。その ID のトラックがない、そのトラックにその ID のデバイスがない。
    (
        "/history/redo/0/changes/0/track_id",
        "100000",
        "redo history entry 1: the history does not fit the project: there is no track id:100000",
    ),
    (
        "/history/redo/0/changes/0/device_id",
        "7",
        "redo history entry 1: the history does not fit the project: track id:7 has no device id:7",
    ),
    // 位置の番号は、状態ごとに別々で、次に付ける番号より小さい。
    (
        "/history/undo/1/position",
        "1",
        "history: position 1 names two different states",
    ),
    (
        "/history/redo/0/position",
        "0",
        "history: position 0 names two different states",
    ),
    (
        "/history/base",
        "77",
        "history: it uses position 77, but the next position to hand out is 5",
    ),
    (
        "/history/next_position",
        "0",
        "history: the next position is 0",
    ),
    // 続いているジェスチャーの合言葉は、コマンドが受け付ける長さ。
    (
        "/history/gesture",
        "\"\"",
        "history: a gesture key must be 1 to 64 bytes long",
    ),
    ("/history/gesture", "7", "not an aoto project"),
    // f32 に入りきらない数は、JSON の読み取りで断られるか、無限大になって検査で断られる。
    ("T/devices/4/gain_db", "1e39", ""),
    ("T/devices/2/crush_rate_hz", "1e39", ""),
    ("T/devices/3/cutoff_hz", "1e39", ""),
    // 型が合わないものは JSON の読み取りで断られる。
    ("T/devices/2/crush_bits", "256", "not an aoto project"),
    ("/history/undo", "null", "not an aoto project"),
    ("/history", "null", "not an aoto project"),
];

#[test]
fn every_value_a_command_would_refuse_is_refused_with_its_location() {
    for (index, (place, value, expected)) in BROKEN.iter().enumerate() {
        let pointer = place
            .replace('N', "C/notes/4")
            .replace('C', "T/clips/2")
            .replace('T', "/project/tracks/1");
        let value: Value = serde_json::from_str(value).expect("value");
        let name = format!("broken-{index}");
        assert_refused(&name, &with(&pointer, value), &[expected]);
    }
}

#[test]
fn too_many_tracks_or_notes_are_refused() {
    let mut file = valid_file();
    let track = file["payload"]["project"]["tracks"][0].clone();
    file["payload"]["project"]["tracks"] = Value::Array(vec![track; MAX_TRACKS + 1]);
    assert_refused(
        "tracks",
        &file,
        &["current project:", "at most 64 tracks", "(found 65)"],
    );

    let mut file = valid_file();
    let notes = &mut file["payload"]["project"]["tracks"][1]["clips"][2]["notes"];
    *notes = Value::Array(vec![notes[0].clone(); MAX_NOTES_PER_CLIP + 1]);
    assert_refused(
        "notes",
        &file,
        &["track 2 / scene 3:", "at most 4096 notes", "(found 4097)"],
    );
}

#[test]
fn text_that_is_not_a_project_is_refused() {
    for (index, text) in [
        "",
        "not json",
        "null",
        "[]",
        "{}",
        r#"{"project":{"tempo":1e999,"scenes":[],"tracks":[]},"undo":[],"redo":[]}"#,
        r#"{"project":{"tempo":NaN,"scenes":[],"tracks":[]},"undo":[],"redo":[]}"#,
        r#"{"project":{"tempo":120,"scenes":[],"tracks":[]},"undo":[],"redo":[]} trailing"#,
        r#"{"project":{"tempo":120,"tempo":120,"scenes":[],"tracks":[]},"undo":[],"redo":[]}"#,
    ]
    .iter()
    .enumerate()
    {
        let error = open_text(&format!("text-{index}"), text).expect_err(text);
        assert!(error.contains("not an aoto project"), "{error}");
    }
    // どれだけ深い入れ子でも、スタックを使い切らずに断る。
    let deep = "[".repeat(100_000);
    assert!(open_text("deep", &deep).is_err());
}

#[test]
fn ids_that_commands_could_not_have_produced_are_refused() {
    // デモの ID: シーンが 1-6、トラック 1 が 7、そのクリップ (シーン 1) が 8、そのノートが 9 から。
    let file = valid_file();
    assert_eq!(file["payload"]["project"]["tracks"][0]["id"], 7);
    assert_eq!(
        file["payload"]["project"]["tracks"][0]["clips"][0]["notes"][0]["id"],
        9
    );
    let too_big = (1u64 << 53) + 1;
    for (name, pointer, value, expected) in [
        (
            "dup-track",
            "/project/tracks/1/id",
            json!(7),
            &["current project: track 2: id 7 is used more than once"][..],
        ),
        (
            "dup-device",
            "/project/tracks/0/devices/1/id",
            json!(7),
            &["current project: track 1 / device 2: id 7 is used more than once"],
        ),
        (
            "dup-kinds",
            "/project/scenes/0/id",
            json!(8),
            &["current project: track 1 / scene 1: id 8 is used more than once"],
        ),
        (
            "counter-behind",
            "/next_id",
            json!(5),
            &[
                "current project: it uses id",
                "the next id to hand out is 5",
            ],
        ),
        ("counter-zero", "/next_id", json!(0), &["the next id is 0"]),
        (
            "counter-huge",
            "/next_id",
            json!(too_big),
            &["the next id is 9007199254740993"],
        ),
        (
            "revision-huge",
            "/revision",
            json!(too_big),
            &["the revision is 9007199254740993"],
        ),
        (
            "revision-negative",
            "/revision",
            json!(-1),
            &["not an aoto project"],
        ),
        (
            "id-text",
            "/project/tracks/0/id",
            json!("7"),
            &["not an aoto project"],
        ),
        (
            "id-negative",
            "/project/scenes/0/id",
            json!(-1),
            &["not an aoto project"],
        ),
    ] {
        assert_refused(name, &with(pointer, value), expected);
    }

    for pointer in [
        "/project/tracks/0",
        "/project/scenes/2",
        "/project/tracks/1/clips/2/notes/0",
    ] {
        let mut file = valid_file();
        let entity = file["payload"].pointer_mut(pointer).expect("pointer");
        entity.as_object_mut().expect("object").remove("id");
        assert_refused(
            "no-id",
            &file,
            &["not an aoto project", "missing field `id`"],
        );
    }
    for counter in ["revision", "next_id"] {
        let mut file = valid_file();
        file["payload"]
            .as_object_mut()
            .expect("object")
            .remove(counter);
        assert_refused(
            "no-counter",
            &file,
            &["not an aoto project", &format!("missing field `{counter}`")],
        );
    }
}

/// コマンド列を実行したセッションのファイル。
fn file_of(commands: &[Value]) -> Value {
    let mut session = Session::default();
    for command in commands {
        let command: Command = serde_json::from_value(command.clone()).expect("command");
        session
            .dispatch(&command)
            .unwrap_or_else(|e| panic!("{command:?}: {e}"));
    }
    let text = aoto_file::format::encode(&session).expect("encode");
    serde_json::from_str(&text).expect("json")
}

/// `file` の履歴の末尾に、手で書いた 1 段を足す (位置の番号は、次に付ける番号を使う)。
fn append_entry(file: &mut Value, changes: Value) {
    let history = &mut file["payload"]["history"];
    let position = history["next_position"].as_u64().expect("next_position");
    history["next_position"] = json!(position + 1);
    let undo = history["undo"].as_array_mut().expect("undo");
    undo.push(json!({"position": position, "changes": changes}));
}

// 独立レビュー (#68): 1 つ 1 つの状態は正しくても、履歴を通して見ると ID が別のものに付け替わっているファイルが読めた。
// 履歴が変更の並びになっても同じ: 変更を古い順に適用しながら、ID の指すものを追う。
#[test]
fn a_history_in_which_an_id_changes_what_it_names_is_refused() {
    // シーン 1、トラック A 2 (デバイス 3-7)、トラック B 8 (デバイス 9-13)、A のクリップ 14 (ノート 15)、B のクリップ 16 (ノート 17)。
    // A を消して C 18 (デバイス 19-23) を足す。
    // 履歴の段 (1 始まり): 1 シーン、2 A、3 B、4 クリップ a、5 ノート 15、6 クリップ b、7 ノート 17、8 A を消す、9 C。
    let commands = [
        json!({"type": "scene_add", "name": "S"}),
        json!({"type": "track_add", "name": "A"}),
        json!({"type": "track_add", "name": "B"}),
        json!({"type": "clip_set", "track": 1, "scene": 1, "name": "a"}),
        json!({"type": "note_add", "track": 1, "scene": 1, "pitch": 60, "start": 0.0, "length": 1.0}),
        json!({"type": "clip_set", "track": 2, "scene": 1, "name": "b"}),
        json!({"type": "note_add", "track": 2, "scene": 1, "pitch": 60, "start": 0.0, "length": 1.0}),
        json!({"type": "track_remove", "track": 1}),
        json!({"type": "track_add", "name": "C"}),
        json!({"type": "tempo_set", "bpm": 90.0}),
        json!({"type": "undo"}),
    ];
    let valid = file_of(&commands);
    open_text("history-valid", &valid.to_string()).expect("the untouched file loads");
    assert_eq!(valid["payload"]["project"]["tracks"][1]["id"], 18);
    assert_eq!(valid["payload"]["next_id"], 24);
    let edited = |edits: &[(&str, Value)]| {
        let mut file = valid.clone();
        for (pointer, value) in edits {
            *file["payload"].pointer_mut(pointer).expect("pointer") = value.clone();
        }
        file
    };

    // 消えた A の ID 2 を、あとから足した C が名乗る。
    assert_refused(
        "history-reappears",
        &edited(&[
            ("/project/tracks/1/id", json!(2)),
            ("/history/undo/8/changes/0/value/id", json!(2)),
        ]),
        &[
            "undo history entry 9:",
            "id 2 was removed earlier in the history",
        ],
    );
    // 同じ状態の中に、同じ ID が 2 つある (A のノート 5 がまだあるうちに、B のノートも 5 を名乗る)。
    assert_refused(
        "history-twice",
        &edited(&[
            ("/project/tracks/0/clips/0/notes/0/id", json!(15)),
            ("/history/undo/6/changes/0/value/id", json!(15)),
        ]),
        &["undo history entry 7:", "id 15 is used more than once"],
    );
    // まだ配っていない ID が、履歴の中にだけある (A が、消える前は 99 だった)。
    assert_refused(
        "history-unallocated",
        &edited(&[
            ("/history/undo/1/changes/0/value/id", json!(99)),
            ("/history/undo/7/changes/0/value/id", json!(99)),
        ]),
        &[
            "undo history entry 2:",
            "it uses id 99, but the next id to hand out is 24",
        ],
    );
    // Redo の先でだけ、消えたクリップの ID 14 が戻ってくる。
    let mut back = valid.clone();
    let redo = back["payload"]["history"]["redo"]
        .as_array_mut()
        .expect("redo");
    let clip = json!({"id": 14, "name": "again", "length_beats": 4.0, "launch": {"mode": "trigger", "quantize": null}, "notes": []});
    redo[0]["changes"] = json!([
        {"type": "slot", "track": 2, "scene": 1, "before": null, "after": clip},
    ]);
    assert_refused(
        "history-reappears-redo",
        &back,
        &[
            "redo history entry 1:",
            "id 14 was removed earlier in the history",
        ],
    );
    // 履歴の中のものに ID がない。
    let mut nameless = valid.clone();
    let value = &mut nameless["payload"]["history"]["undo"][1]["changes"][0]["value"];
    value.as_object_mut().expect("object").remove("id");
    assert_refused(
        "history-no-id",
        &nameless,
        &["not an aoto project", "missing field `id`"],
    );

    // 1 つの段の中で、クリップとそのノートが ID を取り替える (ID 17 がノートからクリップになる)。
    let b_clip = valid["payload"]["project"]["tracks"][0]["clips"][0].clone();
    assert_eq!(
        (&b_clip["id"], &b_clip["notes"][0]["id"]),
        (&json!(16), &json!(17))
    );
    let mut swapped_clip = b_clip.clone();
    swapped_clip["id"] = json!(17);
    swapped_clip["notes"][0]["id"] = json!(16);
    let mut swapped = edited(&[("/project/tracks/0/clips/0", swapped_clip.clone())]);
    append_entry(
        &mut swapped,
        json!([{"type": "slot", "track": 1, "scene": 1, "before": b_clip, "after": swapped_clip}]),
    );
    assert_refused(
        "history-kind",
        &swapped,
        &[
            "undo history entry 10:",
            "id 17 was a note earlier in the history",
            "here it is a clip",
        ],
    );
    // 同じ段の中で、同じものとして戻るのはよい (スロットを丸ごと入れ替える変更は、そうなる)。
    let mut renamed_clip = b_clip.clone();
    renamed_clip["name"] = json!("renamed");
    let mut renamed = edited(&[("/project/tracks/0/clips/0", renamed_clip.clone())]);
    append_entry(
        &mut renamed,
        json!([{"type": "slot", "track": 1, "scene": 1, "before": b_clip, "after": renamed_clip}]),
    );
    let mut session = open_text("history-same-entry", &renamed.to_string()).expect("loads");
    session.dispatch(&Command::Undo).expect("undo");
    let clip = session.project().tracks[0].clips[0].as_ref().expect("clip");
    assert_eq!(clip.name, "b");

    // ノートが、別のクリップへ移る (ID 17 は B のクリップのノートだった)。
    let c_clip = json!({"id": 24, "name": "c", "length_beats": 4.0, "launch": {"mode": "trigger", "quantize": null}, "notes": []});
    let note = b_clip["notes"][0].clone();
    let mut moved = valid.clone();
    moved["payload"]["project"]["tracks"][0]["clips"][0]["notes"] = json!([]);
    // C (トラック 2) に新しいクリップ (ID 24) を置いて、そこへ移す。次に配る ID も進めておく。
    moved["payload"]["next_id"] = json!(25);
    let new_clip = c_clip;
    let mut filled = new_clip.clone();
    filled["notes"] = json!([note]);
    moved["payload"]["project"]["tracks"][1]["clips"][0] = filled;
    append_entry(
        &mut moved,
        json!([
            {"type": "slot", "track": 2, "scene": 1, "before": null, "after": new_clip},
            {"type": "note_removed", "track": 1, "scene": 1, "note": 1, "value": note},
            {"type": "note_added", "track": 2, "scene": 1, "note": 1, "value": note},
        ]),
    );
    assert_refused(
        "history-parent",
        &moved,
        &[
            "undo history entry 10:",
            "id 17 belonged to id 16 earlier in the history",
            "here it belongs to id 24",
        ],
    );
}

// 独立レビュー (#85): 1 つの段の中でなら、消えた ID が「同じものとして」戻ってよかった。デバイスは種類を見ていなかったので、
// クラッシャーを抜いて同じ ID のフィルターを挿す段が読めた。Undo すると、エンジンはフィルターの状態を持ったままの置き場に
// クラッシャーを通すことになる。デバイスの ID は、同じ段の中でも挿し直せない。種類は、履歴のどこでも変わらない。
#[test]
fn a_device_id_is_never_inserted_again_and_never_changes_its_kind() {
    // トラック 1 (デバイス 2-6: 音源、歪み、クラッシャー 4、フィルター、音量)。クラッシャーを抜いて、同じ位置に挿す (ID 7)。
    let reinserted = |kind: DeviceKind| {
        let mut session = Session::default();
        let name = "A".to_owned();
        session
            .dispatch(&Command::TrackAdd { name })
            .expect("track");
        session
            .dispatch(&Command::tune(1, ParamId::CrushBits, 1))
            .expect("bits");
        let (track, device) = (1.into(), 3.into());
        let batch = [
            Command::DeviceRemove { track, device },
            Command::DeviceInsert {
                track,
                position: 3,
                kind,
                chain: None,
            },
        ];
        session.transact(&batch, None, None).expect("batch");
        let text = aoto_file::format::encode(&session).expect("encode");
        let file: Value = serde_json::from_str(&text).expect("json");
        assert_eq!(
            file["payload"]["project"]["tracks"][0]["devices"][2]["id"],
            7
        );
        let changes = &file["payload"]["history"]["undo"][2]["changes"];
        assert_eq!(changes[0]["value"]["id"], 4, "{changes}");
        assert_eq!(changes[1]["value"]["id"], 7, "{changes}");
        file
    };
    // 挿したデバイスが、抜いたクラッシャーの ID 4 を名乗る。
    let same_id = |mut file: Value| {
        file["payload"]["project"]["tracks"][0]["devices"][2]["id"] = json!(4);
        file["payload"]["history"]["undo"][2]["changes"][1]["value"]["id"] = json!(4);
        file
    };
    for kind in [DeviceKind::Filter, DeviceKind::Crush] {
        let file = reinserted(kind);
        open_text("device-reinserted-valid", &file.to_string()).expect("the untouched file loads");
        assert_refused(
            "device-reinserted",
            &same_id(file),
            &[
                "undo history entry 3:",
                "device id 4 was removed in this step and is inserted again",
            ],
        );
    }

    // トラックを丸ごと入れ替える段 (版 3 からの移行が作る) では、デバイスも同じ ID で戻る。種類が同じなら、よい。
    let mut file = reinserted(DeviceKind::Filter);
    let track = file["payload"]["project"]["tracks"][0].clone();
    append_entry(
        &mut file,
        json!([
            {"type": "track_removed", "track": 1, "value": track},
            {"type": "track_added", "track": 1, "value": track},
        ]),
    );
    open_text("track-replaced", &file.to_string()).expect("the same devices come back");
    // 戻ってきたトラックで、ID 5 のフィルターがクラッシャーになっている。
    let mut changed = track.clone();
    assert_eq!(changed["devices"][3]["kind"], "filter");
    changed["devices"][3] =
        json!({"id": 5, "bypassed": false, "kind": "crush", "crush_bits": 0, "crush_rate_hz": 0.0});
    file["payload"]["project"]["tracks"][0] = changed.clone();
    let entry = file["payload"]["history"]["undo"]
        .as_array_mut()
        .and_then(|undo| undo.last_mut())
        .expect("entry");
    entry["changes"][1]["value"] = changed;
    assert_refused(
        "device-kind",
        &file,
        &[
            "undo history entry 4:",
            "id 5 was a filter device earlier in the history",
            "here it is a crush device",
        ],
    );
}

/// 続いているジェスチャーは、ファイルを開き直しても続く (同じ合言葉の次の書き換えが、同じ段にまとまる)。
#[test]
fn an_open_gesture_survives_the_file() {
    let mut session = Session::demo();
    let tempo = |bpm: f64| Command::TempoSet { bpm };
    session
        .dispatch_with(&tempo(100.0), None, Some("tempo"))
        .expect("tempo");
    let text = aoto_file::format::encode(&session).expect("encode");
    assert!(text.contains(r#""gesture":"tempo""#), "{text}");
    let mut loaded = open_text("gesture", &text).expect("loads");
    assert_eq!(loaded, session);
    loaded
        .dispatch_with(&tempo(101.0), None, Some("tempo"))
        .expect("tempo");
    assert_eq!(loaded.undo_depth(), 1);
    // ジェスチャーが終われば、合言葉はファイルに残らない。
    loaded.dispatch(&Command::Undo).expect("undo");
    let text = aoto_file::format::encode(&loaded).expect("encode");
    assert!(!text.contains("gesture"), "{text}");
    // 編集が 1 つもないのに、ジェスチャーが続いていることはない。
    let mut file: Value = serde_json::from_str(&text).expect("json");
    file["payload"]["history"]["gesture"] = json!("tempo");
    file["payload"]["history"]["redo"] = json!([]);
    assert_refused(
        "gesture-without-an-edit",
        &file,
        &["history: a gesture is open, but there is no edit it could belong to"],
    );
}

/// 履歴の大きさは、読み込みでは断らない (上限を超えていても、次の編集で古い段から捨てられる)。
#[test]
fn a_history_over_the_budget_loads_and_the_next_edit_trims_it() {
    let mut file = valid_file();
    // 4096 ノートのクリップを置いては消す段を、上限を超えるまで足す。
    let empty = file["payload"]["project"]["tracks"][0]["clips"][3].clone();
    assert!(empty.is_null(), "デモのトラック 1 / シーン 4 は空");
    let mut next_id = file["payload"]["next_id"].as_u64().expect("next_id");
    let mut bytes = 0;
    while bytes <= aoto_core::HISTORY_BYTE_BUDGET {
        let notes: Vec<Value> = (0..MAX_NOTES_PER_CLIP as u64)
            .map(|n| json!({"id": next_id + 1 + n, "pitch": 60, "start": 0.0, "length": 1.0, "velocity": 100}))
            .collect();
        let clip = json!({"id": next_id, "name": "big", "length_beats": 4.0, "launch": {"mode": "trigger", "quantize": null}, "notes": notes});
        next_id += 1 + MAX_NOTES_PER_CLIP as u64;
        append_entry(
            &mut file,
            json!([
                {"type": "slot", "track": 1, "scene": 4, "before": null, "after": clip},
                {"type": "slot", "track": 1, "scene": 4, "before": clip, "after": null},
            ]),
        );
        bytes += 2 * MAX_NOTES_PER_CLIP * size_of::<Note>();
    }
    file["payload"]["next_id"] = json!(next_id);
    // Redo があると、手で足した段が「いまの状態」の次に来ない。Redo を空にしておく。
    file["payload"]["history"]["redo"] = json!([]);
    let mut session = open_text("history-over-budget", &file.to_string()).expect("loads");
    assert!(session.history_bytes() > aoto_core::HISTORY_BYTE_BUDGET);
    let depth = session.undo_depth();
    session
        .dispatch(&Command::TempoSet { bpm: 100.0 })
        .expect("edit");
    assert!(session.history_bytes() <= aoto_core::HISTORY_BYTE_BUDGET);
    assert!(session.undo_depth() < depth);
    session.dispatch(&Command::Undo).expect("undo");
    assert_eq!(session.project().tempo_at_start(), 140.0);
}

#[test]
fn a_file_over_the_size_limit_is_refused_before_it_is_read() {
    // 中身のない (ディスクを使わない) 大きなファイル。
    let path = temp("large");
    let file = std::fs::File::create(&path).expect("create");
    file.set_len(MAX_FILE_BYTES + 1).expect("set length");
    let result = open(&path);
    let _ = std::fs::remove_file(&path);
    let error = result.expect_err("too large");
    assert!(error.contains("at most 268435456 bytes"), "{error}");
}

// 性質テストが見つけた例。serde_json の既定の読み取りは末尾の桁がずれることがあり、
// 保存して開き直すだけでノートの位置が変わっていた (`float_roundtrip` で正確に読む)。
#[test]
fn numbers_survive_a_save_and_load_exactly() {
    let mut clip = Clip::empty(id(), "tiny");
    clip.length_beats = f64::MIN_POSITIVE;
    clip.notes_mut().expect("notes").push(Note {
        stem: None,
        id: id(),
        pitch: 0,
        start: 1.053_257_813_750_945e-308,
        length: 0.1,
        velocity: 1,
    });
    let mut project = Project::default();
    project.scenes.push(Scene {
        id: id(),
        name: "A".to_owned(),
        follow: None,
    });
    project.tracks.push(Track {
        clips: vec![Some(clip)],
        ..Track::new(id(), "T", 0, [id(); 5])
    });
    let project = numbered(&project);
    let path = temp("exact");
    aoto_file::save(&path, &session_of(&project), aoto_file::Belief::Unchecked).expect("save");
    let loaded = aoto_file::load(&path);
    let _ = std::fs::remove_file(&path);
    assert_eq!(loaded.expect("load").project(), &project);
}

/// どのシーンを起動しても、Undo / Redo でどの履歴に移っても、鳴らした音が有限であること。
fn assert_renders(session: &Session) {
    let mut session = session.clone();
    let mut engine = Engine::new(48_000);
    let mut out = [0.0f32; 128];
    let mut render = |session: &mut Session| {
        for _ in 0..3 {
            engine.render_project(
                Generation::FIRST,
                session.project(),
                session.runtime(),
                &mut out,
            );
            assert!(out.iter().all(|s| s.is_finite()), "{session:?}");
        }
        // 当て終わった依頼を消す (消さないと、依頼が上限まで溜まる)。
        session.settle_launches(&engine.launches().report(), false);
    };
    render(&mut session);
    for scene in 1..=session.project().scenes.len() {
        session
            .dispatch(&Command::SceneLaunch {
                scene: scene.into(),
            })
            .expect("launch");
        render(&mut session);
    }
    // 履歴のどの状態でも、起動してから鳴らす (Undo / Redo だけでは何も鳴り出さない)。
    let mut launch_and_render = |session: &mut Session| {
        for scene in 1..=session.project().scenes.len() {
            session
                .dispatch(&Command::SceneLaunch {
                    scene: scene.into(),
                })
                .expect("launch");
            render(session);
        }
    };
    while session.dispatch(&Command::Undo).is_ok() {
        launch_and_render(&mut session);
    }
    while session.dispatch(&Command::Redo).is_ok() {
        launch_and_render(&mut session);
    }
}

/// JSON のどこかを壊す操作。
#[derive(Debug, Clone)]
enum Mutation {
    Replace(Value),
    Remove,
    /// 配列やオブジェクトを空にする。
    Empty,
    /// 配列の最後の要素をもう 1 つ足す。
    Grow,
}

fn wild_value() -> impl Strategy<Value = Value> {
    prop_oneof![
        Just(Value::Null),
        any::<bool>().prop_map(Value::from),
        (-2i64..300).prop_map(Value::from),
        any::<i64>().prop_map(Value::from),
        any::<u64>().prop_map(Value::from),
        (-2000.0f64..2000.0).prop_map(Value::from),
        any::<f64>().prop_map(Value::from),
        prop::sample::select(vec![1e39, -1e39, 1e300, 5e-324, -0.0]).prop_map(Value::from),
        "[a-z]{0,4}".prop_map(Value::from),
        Just(json!([])),
        Just(json!({})),
        Just(json!([null])),
    ]
}

fn mutation() -> impl Strategy<Value = Mutation> {
    prop_oneof![
        4 => wild_value().prop_map(Mutation::Replace),
        1 => Just(Mutation::Remove),
        1 => Just(Mutation::Empty),
        1 => Just(Mutation::Grow),
    ]
}

/// 値の中のすべての場所 (JSON pointer)。
fn pointers(value: &Value, here: String, out: &mut Vec<String>) {
    match value {
        Value::Array(items) => {
            for (index, item) in items.iter().enumerate() {
                pointers(item, format!("{here}/{index}"), out);
            }
        }
        Value::Object(fields) => {
            for (key, item) in fields {
                pointers(item, format!("{here}/{key}"), out);
            }
        }
        _ => {}
    }
    out.push(here);
}

fn mutate(file: &mut Value, at: prop::sample::Index, mutation: &Mutation) {
    let mut all = Vec::new();
    pointers(file, String::new(), &mut all);
    let pointer = at.get(&all);
    match mutation {
        Mutation::Replace(value) => {
            if let Some(target) = file.pointer_mut(pointer) {
                *target = value.clone();
            }
        }
        Mutation::Remove => {
            let (parent, key) = pointer.rsplit_once('/').unwrap_or_default();
            match file.pointer_mut(parent) {
                Some(Value::Object(fields)) => {
                    fields.remove(key);
                }
                Some(Value::Array(items)) => {
                    if let Ok(index) = key.parse::<usize>() {
                        items.remove(index);
                    }
                }
                _ => {}
            }
        }
        Mutation::Empty => match file.pointer_mut(pointer) {
            Some(Value::Object(fields)) => fields.clear(),
            Some(Value::Array(items)) => items.clear(),
            _ => {}
        },
        Mutation::Grow => {
            if let Some(Value::Array(items)) = file.pointer_mut(pointer) {
                if let Some(last) = items.last().cloned() {
                    items.push(last);
                }
            }
        }
    }
}

/// 範囲の端の値を多めに出す。
fn edges_f32(min: f32, max: f32) -> impl Strategy<Value = f32> {
    prop_oneof![Just(min), Just(max), min..=max]
}

fn valid_note(clip_beats: f64) -> impl Strategy<Value = Note> {
    let below = clip_beats * (1.0 - f64::EPSILON);
    (
        prop_oneof![Just(0u8), Just(127), 0u8..=127],
        prop_oneof![Just(0.0), Just(below), 0.0..clip_beats],
        prop_oneof![Just(f64::MIN_POSITIVE), Just(MAX_CLIP_BEATS), 0.01f64..8.0],
        prop_oneof![Just(1u8), Just(127), 1u8..=127],
    )
        .prop_map(|(pitch, start, length, velocity)| Note {
            stem: None,
            id: id(),
            pitch,
            start,
            length,
            velocity,
        })
}

fn quantize() -> impl Strategy<Value = LaunchQuantize> {
    prop::sample::select(&LaunchQuantize::ALL[..])
}

fn launch_settings() -> impl Strategy<Value = ClipLaunchSettings> {
    let mode = prop_oneof![Just(LaunchMode::Trigger), Just(LaunchMode::Toggle)];
    (mode, prop::option::of(quantize()), any::<bool>()).prop_map(|(mode, quantize, follows)| {
        ClipLaunchSettings {
            mode,
            quantize,
            follow: follows.then_some(aoto_core::FollowAction {
                count: 3,
                unit: aoto_core::FollowUnit::Bars,
                a: aoto_core::FollowDeed::Any,
                chance_a: 1,
                b: aoto_core::FollowDeed::Stop,
                chance_b: 100,
            }),
        }
    })
}

fn valid_clip() -> impl Strategy<Value = Clip> {
    prop_oneof![Just(f64::MIN_POSITIVE), Just(MAX_CLIP_BEATS), 0.01f64..16.0].prop_flat_map(
        |length_beats| {
            (
                prop::collection::vec(valid_note(length_beats), 0..6),
                launch_settings(),
            )
                .prop_map(move |(notes, launch)| Clip {
                    id: id(),
                    name: "clip".to_owned(),
                    length_beats,
                    launch,
                    content: ClipContent::Notes(notes.into()),
                    envelopes: Vec::new(),
                })
        },
    )
}

/// `param` の、表の範囲の中の値 (端と、オフの値を多めに)。
fn valid_value(param: ParamId) -> BoxedStrategy<ParamValue> {
    match param.descriptor().range {
        Range::Number {
            min,
            max,
            off,
            integer,
        } => {
            let inside = if integer {
                (min..=max).prop_map(f32::round).boxed()
            } else {
                edges_f32(min, max).boxed()
            };
            let off = off.unwrap_or(min);
            prop_oneof![Just(off), Just(min), Just(max), inside]
                .prop_map(ParamValue::Number)
                .boxed()
        }
        Range::Choice { choices } => prop::sample::select(choices).boxed(),
    }
}

fn valid_strip() -> impl Strategy<Value = Strip> {
    let switches = (any::<bool>(), any::<bool>(), any::<bool>(), any::<bool>());
    (edges_f32(-70.0, 6.0), edges_f32(-1.0, 1.0), switches).prop_map(
        |(volume_db, pan, (muted, soloed, armed, off))| Strip {
            volume_db,
            pan,
            muted,
            soloed,
            armed,
            // オーディオトラックにだけある。
            monitor: Monitor::Off,
            off,
        },
    )
}

/// 決まりに合うパッドの表。ノートごとに 1 枚。
fn valid_pads() -> impl Strategy<Value = Vec<Pad>> {
    let values: Vec<_> = Pad::params()
        .map(|param| valid_value(param).prop_map(move |value| (param, value)))
        .collect();
    let notes = prop::collection::btree_map(0u8..=127, (values, 1u8..=127), 0..4);
    notes.prop_map(|notes| {
        let made = notes.into_iter().map(|(note, (values, low))| {
            let mut pad = Pad {
                id: id(),
                name: String::new(),
                note,
                low,
                high: 127,
                sample: None,
                chain: None,
                sampler: SamplerSettings::initial(),
                settings: PadSettings::initial(),
            };
            for (param, value) in values {
                pad.set(param, value).expect("a value in range");
            }
            pad
        });
        made.collect()
    })
}

fn valid_track(scenes: usize) -> impl Strategy<Value = Track> {
    let values: Vec<_> = ParamId::all()
        .filter(|param| param.descriptor().pads != PadUse::Only)
        .map(|param| valid_value(param).prop_map(move |value| (param, value)))
        .collect();
    (
        values,
        prop::collection::vec(prop::option::weighted(0.7, valid_clip()), scenes),
        valid_strip(),
        valid_pads(),
    )
        .prop_map(|(values, clips, strip, pads)| {
            let mut track = Track::new(id(), "track", 0, [id(); 5]);
            track.pads = pads;
            let kinds = DeviceKind::ALL.into_iter();
            let added = kinds.filter(|kind| !aoto_core::LEGACY_CHAIN.contains(kind));
            let (notes, effects): (Vec<_>, Vec<_>) =
                added.partition(|kind| kind.part() == ChainPart::Notes);
            let made =
                |kinds: Vec<DeviceKind>| kinds.into_iter().map(|kind| Device::new(id(), kind));
            track.devices.splice(0..0, made(notes));
            track.devices.extend(made(effects));
            for (param, value) in values {
                track.tune(param, value).expect("a value in range");
            }
            track.clips = clips;
            track.strip = strip;
            track
        })
}

/// コマンドの制限いっぱいまで使った、正しいプロジェクト。
fn valid_project() -> impl Strategy<Value = Project> {
    (
        prop_oneof![Just(MIN_BPM), Just(MAX_BPM), MIN_BPM..=MAX_BPM],
        (-70.0f32..=6.0).prop_map(|volume_db| Master {
            volume_db,
            ..Master::default()
        }),
        0usize..4,
    )
        .prop_flat_map(|(tempo, master, scenes)| {
            prop::collection::vec(valid_track(scenes), 0..5).prop_map(move |tracks| {
                let mut project = Project::at_tempo(tempo);
                project.master = master.clone();
                let scene = Scene {
                    id: id(),
                    name: "scene".to_owned(),
                    follow: None,
                };
                project.scenes = vec![scene; scenes];
                project.tracks = tracks;
                numbered(&project)
            })
        })
}

proptest! {
    #![proptest_config(aoto_cases::usual(256))]

    #[test]
    fn arbitrary_text_never_panics_and_what_loads_is_safe_to_play(text in ".{0,200}") {
        if let Ok(session) = open_text("fuzz-text", &text) {
            assert_renders(&session);
        }
    }

    #[test]
    fn arbitrary_bytes_never_panic_and_what_loads_is_safe_to_play(
        bytes in prop::collection::vec(any::<u8>(), 0..200)
    ) {
        let path = temp("fuzz-bytes");
        std::fs::write(&path, &bytes).expect("write");
        let result = open(&path);
        let _ = std::fs::remove_file(&path);
        if let Ok(session) = result {
            assert_renders(&session);
        }
    }

    #[test]
    fn mutated_files_are_refused_or_safe_to_play(
        mutations in prop::collection::vec((any::<prop::sample::Index>(), mutation()), 1..4),
        legacy in any::<bool>(),
        changing in any::<bool>(),
    ) {
        let mut file = if changing { changing_file() } else { valid_file() };
        if legacy {
            // 封筒ができる前の形 (裸の Session)。
            file = file["payload"].take();
        }
        for (at, mutation) in &mutations {
            mutate(&mut file, *at, mutation);
        }
        if let Ok(session) = open_text("fuzz-mutated", &file.to_string()) {
            prop_assert_eq!(aoto_file::validation::validate(&session), Ok(()));
            assert_renders(&session);
        }
    }

    #[test]
    fn a_truncated_file_is_refused(cut in any::<prop::sample::Index>()) {
        let text = valid_file().to_string();
        let Some(head) = text.get(..cut.index(text.len())) else {
            // 文字の途中では切らない (バイト列は別のテストが見る)。
            return Ok(());
        };
        prop_assert!(open_text("fuzz-truncated", head).is_err());
    }

    #[test]
    fn every_project_that_passes_validation_renders_finite_audio(project in valid_project()) {
        prop_assert_eq!(project.validate(), Ok(()));
        let path = temp("fuzz-valid");
        aoto_file::save(&path, &session_of(&project), aoto_file::Belief::Unchecked).expect("save");
        let loaded = aoto_file::load(&path);
        let _ = std::fs::remove_file(&path);
        let loaded = loaded.expect("a valid project loads back");
        prop_assert_eq!(loaded.project(), &project);
        assert_renders(&loaded);
    }
}

#[test]
fn a_project_at_the_track_limit_renders_finite_audio() {
    let clip = Clip {
        content: ClipContent::Notes(
            vec![
                Note {
                    stem: None,
                    id: id(),
                    pitch: 127,
                    start: 0.0,
                    length: MAX_CLIP_BEATS,
                    velocity: 127,
                };
                32
            ]
            .into(),
        ),
        ..Clip::empty(id(), "loud")
    };
    let mut track = Track::new(id(), "T", 0, [id(); 5]);
    let top = |param: ParamId| match param.descriptor().range {
        Range::Number { max, .. } => ParamValue::Number(max),
        Range::Choice { .. } => param.descriptor().default,
    };
    for param in [ParamId::GainDb, ParamId::DriveDb, ParamId::Resonance] {
        track.tune(param, top(param)).expect("the top of the range");
    }
    track
        .tune(ParamId::Distortion, Distortion::Clip)
        .expect("clip");
    track
        .tune(ParamId::Filter, Filter::Bandpass)
        .expect("bandpass");
    track.clips = vec![Some(clip)];
    assert!(matches!(
        track.devices[4].settings,
        DeviceSettings::Gain { gain_db } if gain_db == 24.0
    ));
    let mut project = Project::at_tempo(MAX_BPM);
    project.master.volume_db = 6.0;
    project.scenes = vec![Scene {
        id: id(),
        name: "A".to_owned(),
        follow: None,
    }];
    project.tracks = vec![track; MAX_TRACKS];
    let project = numbered(&project);
    assert_eq!(project.validate(), Ok(()));
    assert_renders(&session_of(&project));
}
