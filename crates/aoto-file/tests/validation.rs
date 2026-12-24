//! プロジェクトファイルの読み込みが、コマンドでは作れない中身を必ず断ること。
//! 断ったときは開いているプロジェクト ([`Document`]) が一切変わらないこと。

#![cfg(test)]

use std::path::{Path, PathBuf};

use aoto_core::{
    Clip, Command, Distortion, Filter, Generation, Instrument, Note, Project, Scene, Session,
    Track, MAX_BPM, MAX_CLIP_BEATS, MAX_CRUSH_BITS, MAX_CRUSH_RATE_HZ, MAX_CUTOFF_HZ, MAX_DRIVE_DB,
    MAX_GAIN_DB, MAX_HISTORY, MAX_NOTES_PER_CLIP, MAX_TRACKS, MIN_BPM, MIN_CRUSH_RATE_HZ,
    MIN_CUTOFF_HZ, MIN_GAIN_DB,
};
use aoto_engine::Engine;
use aoto_file::{Document, MAX_FILE_BYTES};
use proptest::prelude::*;
use serde_json::{json, Value};

/// テストごとの一時ファイル。
fn temp(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!(
        "aoto-file-validation-{name}-{}.aoto",
        std::process::id()
    ))
}

/// 保存していない変更と開いているファイルを持つ、空ではない Document。
fn busy_document() -> Document {
    let mut doc = Document::unsaved(Session::demo());
    doc.path = Some(PathBuf::from("/somewhere/else.aoto"));
    doc.dispatch(&Command::TempoSet { bpm: 99.0 })
        .expect("tempo");
    doc
}

/// `text` を中身とするファイルを開く。断られたら Document が変わっていないことも確かめる。
fn open_text(name: &str, text: &str) -> Result<Document, String> {
    let path = temp(name);
    std::fs::write(&path, text).expect("write");
    let result = open(&path);
    let _ = std::fs::remove_file(&path);
    result
}

fn open(path: &Path) -> Result<Document, String> {
    let mut doc = busy_document();
    let before = doc.clone();
    match doc.open(path) {
        Ok(()) => Ok(doc),
        Err(error) => {
            assert_eq!(doc, before, "a refused file changed the document: {error}");
            Err(error.to_string())
        }
    }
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
        "undo": [],
        "redo": [],
        "revision": 0,
        "next_id": count + 1,
    }))
    .expect("session")
}

/// Undo 履歴 3 つ、Redo 履歴 1 つを持つ正しいファイルの中身 (いまの版の封筒)。
/// トラック 2 / シーン 3 (Bass / Drop) はノート 8 個のクリップで、再生中。
fn valid_file() -> Value {
    let mut session = Session::demo();
    for command in [
        Command::SceneLaunch { scene: 3.into() },
        Command::TrackSetCrushBits {
            track: 2.into(),
            bits: 8,
        },
        Command::TempoSet { bpm: 140.0 },
        Command::TrackSetGain {
            track: 1.into(),
            db: 3.0,
        },
        Command::Undo,
    ] {
        session.dispatch(&command).expect("command");
    }
    let text = aoto_file::format::encode(&session).expect("encode");
    serde_json::from_str(&text).expect("json")
}

/// ペイロードの `pointer` の場所を `value` に置き換えたファイルの中身。
fn with(pointer: &str, value: Value) -> Value {
    let mut file = valid_file();
    *file["payload"].pointer_mut(pointer).expect("pointer") = value;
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
    let doc = open_text("valid", &valid_file().to_string()).expect("open");
    assert_eq!(doc.session.project().tempo, 140.0);
    assert_eq!(doc.session.undo_history().len(), 3);
    assert_eq!(doc.session.redo_history().len(), 1);
}

#[test]
fn files_from_before_sound_shaping_still_load() {
    let old = r#"{"project":{"tempo":120.0,"scenes":[{"name":"A"}],"tracks":[
        {"name":"Bass","gain_db":-3.0,"drive_db":12.0,"playing":1,"clips":[
            {"name":"Riff","length_beats":4.0,"notes":[
                {"pitch":41,"start":0.0,"length":0.5,"velocity":100}]}]}]},
        "undo":[{"tempo":120.0,"scenes":[],"tracks":[]}],"redo":[]}"#;
    let doc = open_text("old", old).expect("old file");
    let track = &doc.session.project().tracks[0];
    assert_eq!(track.instrument, Instrument::Saw);
    assert_eq!(track.cutoff_hz, 1000.0);
    assert_eq!(track.playing, None, "opening stops playback");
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
        &with("/project/tracks/0/crush_bits", json!(32)),
        &["current project: track 1:", "crush bits", "(found 32)"],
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
    ("T/gain_db", "-71", "track 2: invalid value: gain must be"),
    ("T/drive_db", "-1", "track 2: invalid value: drive must be"),
    ("T/drive_db", "49", "track 2: invalid value: drive must be"),
    (
        "T/crush_bits",
        "17",
        "track 2: invalid value: crush bits must be",
    ),
    (
        "T/crush_rate_hz",
        "10",
        "track 2: invalid value: crush rate must be",
    ),
    ("T/cutoff_hz", "0", "track 2: invalid value: cutoff must be"),
    (
        "T/resonance",
        "1.5",
        "track 2: invalid value: resonance must be",
    ),
    (
        "T/resonance",
        "-0.1",
        "track 2: invalid value: resonance must be",
    ),
    (
        "T/clips",
        "[]",
        "track 2: a track needs one clip slot per scene",
    ),
    ("T/clips", "[]", "0 slots for 6 scenes"),
    (
        "T/playing",
        "0",
        "track 2: it is playing scene 0, but scene 0 does not exist",
    ),
    (
        "T/playing",
        "7",
        "track 2: it is playing scene 7, but scene 7 does not exist",
    ),
    (
        "T/playing",
        "1",
        "track 2: it is playing scene 1, but that slot is empty",
    ),
    (
        "C/length_beats",
        "0",
        "track 2 / scene 3: invalid value: clip length must be",
    ),
    (
        "C/length_beats",
        "-4",
        "track 2 / scene 3: invalid value: clip length must be",
    ),
    (
        "C/length_beats",
        "2000",
        "track 2 / scene 3: invalid value: clip length must be",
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
    // 履歴の中のプロジェクトも同じように検査する。
    (
        "/undo/1/tracks/0/crush_bits",
        "32",
        "undo history entry 2: track 1: invalid value: crush",
    ),
    (
        "/undo/2/tracks/3/clips",
        "[]",
        "undo history entry 3: track 4: a track needs one clip",
    ),
    (
        "/redo/0/tempo",
        "0",
        "redo history entry 1: invalid value: tempo must be",
    ),
    // f32 に入りきらない数は、JSON の読み取りで断られるか、無限大になって検査で断られる。
    ("T/gain_db", "1e39", ""),
    ("T/crush_rate_hz", "1e39", ""),
    ("T/cutoff_hz", "1e39", ""),
    // 型が合わないものは JSON の読み取りで断られる。
    ("T/crush_bits", "256", "not an aoto project"),
    ("T/playing", "-1", "not an aoto project"),
    ("/undo", "null", "not an aoto project"),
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
fn a_history_deeper_than_commands_can_make_is_refused() {
    let mut file = valid_file();
    let snapshot = json!({"tempo": 120.0, "scenes": [], "tracks": []});
    file["payload"]["undo"] = Value::Array(vec![snapshot.clone(); MAX_HISTORY]);
    file["payload"]["redo"] = json!([]);
    open_text("history-full", &file.to_string()).expect("a full history is fine");
    file["payload"]["redo"] = json!([snapshot]);
    assert_refused(
        "history",
        &file,
        &["history hold 200 + 1 entries", "at most 200"],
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
    let next = file["payload"]["next_id"].as_u64().expect("next_id");
    let too_big = (1u64 << 53) + 1;
    for (name, pointer, value, expected) in [
        (
            "dup-track",
            "/project/tracks/1/id",
            json!(7),
            &["current project: track 2: id 7 is used more than once"][..],
        ),
        (
            "dup-kinds",
            "/project/scenes/0/id",
            json!(8),
            &["current project: track 1 / scene 1: id 8 is used more than once"],
        ),
        (
            "dup-note",
            "/undo/0/tracks/0/clips/0/notes/1/id",
            json!(9),
            &["undo history entry 1: track 1 / scene 1 / note 2: id 9 is used more than once"],
        ),
        (
            "unallocated",
            "/redo/0/tracks/0/id",
            json!(next),
            &[
                "redo history entry 1: it uses id",
                "the next id to hand out is",
            ],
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
        "/undo/1/scenes/2",
        "/redo/0/tracks/1/clips/2/notes/0",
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

// 独立レビュー (#68): 1 つ 1 つの状態は正しくても、履歴を通して見ると ID が別のものに付け替わっているファイルが読めた。
#[test]
fn a_history_in_which_an_id_changes_what_it_names_is_refused() {
    // シーン 1、トラック A 2 (クリップ 4、ノート 5)、トラック B 3 (クリップ 6、ノート 7)。A を消して C 8 を足す。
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
    assert_eq!(valid["payload"]["project"]["tracks"][1]["id"], 8);
    let edited = |pointer: &str, value: Value| {
        let mut file = valid.clone();
        *file["payload"].pointer_mut(pointer).expect("pointer") = value;
        file
    };

    // 消えた A の ID 2 を、あとから足した C が名乗る (いまの状態と、Redo の先の両方で)。
    let mut reused = edited("/project/tracks/1/id", json!(2));
    reused["payload"]["redo"][0]["tracks"][1]["id"] = json!(2);
    assert_refused(
        "history-reappears",
        &reused,
        &[
            "current project: track 2:",
            "id 2",
            "was removed earlier in the history",
        ],
    );
    // Redo の先でだけ、消えたクリップの ID 4 が戻ってくる。
    assert_refused(
        "history-reappears-redo",
        &edited("/redo/0/tracks/0/clips/0/id", json!(4)),
        &[
            "redo history entry 1: track 1 / scene 1:",
            "id 4",
            "was removed earlier in the history",
        ],
    );

    // トラック B とそのクリップが、途中で ID を取り替える (ID 3 がトラックからクリップになる)。
    let mut swapped = edited("/project/tracks/0/id", json!(6));
    swapped["payload"]["project"]["tracks"][0]["clips"][0]["id"] = json!(3);
    swapped["payload"]["redo"][0]["tracks"][0]["id"] = json!(6);
    swapped["payload"]["redo"][0]["tracks"][0]["clips"][0]["id"] = json!(3);
    assert_refused(
        "history-kind",
        &swapped,
        &[
            "current project: track 1:",
            "id 6 was a clip earlier in the history",
            "here it is a track",
        ],
    );

    // ノートが、別のクリップへ移る (ID 5 は A のクリップのノートだった)。
    let mut moved = edited("/undo/7/tracks/1/clips/0/notes/0/id", json!(5));
    moved["payload"]["undo"][7]["tracks"][0]["clips"][0]["notes"][0]["id"] = json!(7);
    assert_refused(
        "history-parent",
        &moved,
        &[
            "undo history entry 8: track 2 / scene 1 / note 1:",
            "id 5 belonged to id 4 earlier in the history",
            "here it belongs to id 6",
        ],
    );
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
    clip.notes.push(Note {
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
    });
    project.tracks.push(Track {
        clips: vec![Some(clip)],
        ..Track::new(id(), "T", 0)
    });
    let project = numbered(&project);
    let path = temp("exact");
    aoto_file::save(&path, &session_of(&project)).expect("save");
    let loaded = aoto_file::load(&path);
    let _ = std::fs::remove_file(&path);
    assert_eq!(loaded.expect("load").project(), &project);
}

/// どのシーンを起動しても、Undo / Redo でどの履歴に移っても、鳴らした音が有限であること。
fn assert_renders(session: &Session) {
    let mut session = session.clone();
    let mut engine = Engine::new(48_000);
    let mut out = [0.0f32; 128];
    let mut render = |project: &Project| {
        for _ in 0..3 {
            engine.render(Generation::FIRST, project, &mut out);
            assert!(out.iter().all(|s| s.is_finite()), "{project:?}");
        }
    };
    render(session.project());
    for scene in 1..=session.project().scenes.len() {
        session
            .dispatch(&Command::SceneLaunch {
                scene: scene.into(),
            })
            .expect("launch");
        render(session.project());
    }
    while session.dispatch(&Command::Undo).is_ok() {
        render(session.project());
    }
    while session.dispatch(&Command::Redo).is_ok() {
        render(session.project());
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
            id: id(),
            pitch,
            start,
            length,
            velocity,
        })
}

fn valid_clip() -> impl Strategy<Value = Clip> {
    prop_oneof![Just(f64::MIN_POSITIVE), Just(MAX_CLIP_BEATS), 0.01f64..16.0].prop_flat_map(
        |length_beats| {
            prop::collection::vec(valid_note(length_beats), 0..6).prop_map(move |notes| Clip {
                id: id(),
                name: "clip".to_owned(),
                length_beats,
                notes,
            })
        },
    )
}

fn valid_track(scenes: usize) -> impl Strategy<Value = Track> {
    (
        (
            edges_f32(MIN_GAIN_DB, MAX_GAIN_DB),
            edges_f32(0.0, MAX_DRIVE_DB),
            prop::sample::select(vec![Instrument::Saw, Instrument::Kick, Instrument::Hat]),
            prop::sample::select(vec![Distortion::Fold, Distortion::Clip]),
            0..=MAX_CRUSH_BITS,
            prop_oneof![
                Just(0.0f32),
                edges_f32(MIN_CRUSH_RATE_HZ, MAX_CRUSH_RATE_HZ)
            ],
        ),
        (
            prop::sample::select(vec![
                Filter::Off,
                Filter::Lowpass,
                Filter::Highpass,
                Filter::Bandpass,
            ]),
            edges_f32(MIN_CUTOFF_HZ, MAX_CUTOFF_HZ),
            edges_f32(0.0, 1.0),
        ),
        prop::collection::vec(prop::option::weighted(0.7, valid_clip()), scenes),
        any::<prop::sample::Index>(),
    )
        .prop_map(|(source, filter, clips, playing)| {
            let filled: Vec<usize> = (1..=clips.len())
                .filter(|scene| clips[scene - 1].is_some())
                .collect();
            Track {
                id: id(),
                name: "track".to_owned(),
                gain_db: source.0,
                drive_db: source.1,
                instrument: source.2,
                distortion: source.3,
                crush_bits: source.4,
                crush_rate_hz: source.5,
                filter: filter.0,
                cutoff_hz: filter.1,
                resonance: filter.2,
                playing: (!filled.is_empty()).then(|| *playing.get(&filled)),
                clips,
            }
        })
}

/// コマンドの制限いっぱいまで使った、正しいプロジェクト。
fn valid_project() -> impl Strategy<Value = Project> {
    (
        prop_oneof![Just(MIN_BPM), Just(MAX_BPM), MIN_BPM..=MAX_BPM],
        0usize..4,
    )
        .prop_flat_map(|(tempo, scenes)| {
            prop::collection::vec(valid_track(scenes), 0..5).prop_map(move |tracks| {
                numbered(&Project {
                    tempo,
                    scenes: vec![
                        Scene {
                            id: id(),
                            name: "scene".to_owned()
                        };
                        scenes
                    ],
                    tracks,
                })
            })
        })
}

proptest! {
    #[test]
    fn arbitrary_text_never_panics_and_never_changes_the_document(text in ".{0,200}") {
        if let Ok(doc) = open_text("fuzz-text", &text) {
            assert_renders(&doc.session);
        }
    }

    #[test]
    fn arbitrary_bytes_never_panic_and_never_change_the_document(
        bytes in prop::collection::vec(any::<u8>(), 0..200)
    ) {
        let path = temp("fuzz-bytes");
        std::fs::write(&path, &bytes).expect("write");
        let result = open(&path);
        let _ = std::fs::remove_file(&path);
        if let Ok(doc) = result {
            assert_renders(&doc.session);
        }
    }

    #[test]
    fn mutated_files_are_refused_or_safe_to_play(
        mutations in prop::collection::vec((any::<prop::sample::Index>(), mutation()), 1..4),
        legacy in any::<bool>(),
    ) {
        let mut file = valid_file();
        if legacy {
            // 封筒ができる前の形 (裸の Session)。
            file = file["payload"].take();
        }
        for (at, mutation) in &mutations {
            mutate(&mut file, *at, mutation);
        }
        if let Ok(doc) = open_text("fuzz-mutated", &file.to_string()) {
            prop_assert_eq!(aoto_file::validation::validate(&doc.session), Ok(()));
            assert_renders(&doc.session);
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
        aoto_file::save(&path, &session_of(&project)).expect("save");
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
        notes: vec![
            Note {
                id: id(),
                pitch: 127,
                start: 0.0,
                length: MAX_CLIP_BEATS,
                velocity: 127,
            };
            32
        ],
        ..Clip::empty(id(), "loud")
    };
    let track = Track {
        gain_db: MAX_GAIN_DB,
        drive_db: MAX_DRIVE_DB,
        distortion: Distortion::Clip,
        filter: Filter::Bandpass,
        resonance: 1.0,
        clips: vec![Some(clip)],
        playing: Some(1),
        ..Track::new(id(), "T", 0)
    };
    let project = Project {
        tempo: MAX_BPM,
        scenes: vec![Scene {
            id: id(),
            name: "A".to_owned(),
        }],
        tracks: vec![track; MAX_TRACKS],
    };
    let project = numbered(&project);
    assert_eq!(project.validate(), Ok(()));
    assert_renders(&session_of(&project));
}
