//! プロジェクトファイルの版: 封筒、古い版からの読み取り、新しい版の拒否。
//! 見本 (`tests/fixtures/`) は、それぞれの版の aoto が実際に保存したファイル。

#![cfg(test)]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use aoto_core::{Command, Instrument, Project, Session};
use aoto_file::format::{decode, encode, migrate, FORMAT};
use aoto_file::{Document, CURRENT_VERSION};
use serde_json::{json, Value};

/// 見本 1 つ。ファイル名は `v<版>-<名前>.aoto`。
struct Fixture {
    version: u64,
    name: String,
    path: PathBuf,
    text: String,
}

fn fixtures() -> Vec<Fixture> {
    let directory = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let mut all: Vec<Fixture> = std::fs::read_dir(&directory)
        .expect("list tests/fixtures")
        .map(|entry| entry.expect("entry").path())
        .filter(|path| {
            path.extension()
                .is_some_and(|extension| extension == "aoto")
        })
        .map(|path| {
            let stem = path.file_stem().expect("stem").to_str().expect("utf-8");
            let (version, name) = stem
                .strip_prefix('v')
                .and_then(|rest| rest.split_once('-'))
                .and_then(|(version, name)| Some((version.parse().ok()?, name.to_owned())))
                .unwrap_or_else(|| {
                    panic!(
                        "{}: 見本の名前は v<版>-<名前>.aoto にしてください",
                        path.display()
                    )
                });
            let text = std::fs::read_to_string(&path).expect("read fixture");
            Fixture {
                version,
                name,
                path,
                text,
            }
        })
        .collect();
    all.sort_by(|a, b| a.path.cmp(&b.path));
    all
}

fn temp(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!(
        "aoto-file-format-{name}-{}.aoto",
        std::process::id()
    ))
}

/// 版の番号だけを書き換えた、いまの版の正しいファイル。
fn current_file() -> Value {
    let mut session = Session::demo();
    session
        .dispatch(&Command::TempoSet { bpm: 140.0 })
        .expect("tempo");
    serde_json::from_str(&encode(&session).expect("encode")).expect("json")
}

fn refusal(file: &Value) -> String {
    decode(&file.to_string())
        .expect_err("the file was accepted")
        .to_string()
}

#[test]
fn every_version_has_a_fixture() {
    let have: Vec<u64> = fixtures().iter().map(|fixture| fixture.version).collect();
    for version in 0..=CURRENT_VERSION {
        assert!(
            have.contains(&version),
            "版 {version} の見本がありません。版 {version} の aoto で保存したファイルを \
             crates/aoto-file/tests/fixtures/v{version}-history.aoto として足してください \
             (作り方は同じフォルダの README.md)"
        );
    }
    for version in have {
        assert!(
            version <= CURRENT_VERSION,
            "版 {version} の見本がありますが、いまの版は {CURRENT_VERSION} です。\
             crates/aoto-file/src/migrations/ に手順を足し、STEPS に並べてください"
        );
    }
}

#[test]
fn the_envelope_declares_its_own_version() {
    for fixture in fixtures() {
        let file: Value = serde_json::from_str(&fixture.text).expect("json");
        let declared = if fixture.version == 0 {
            assert!(file.get("format").is_none(), "{}", fixture.path.display());
            0
        } else {
            assert_eq!(file["format"], FORMAT, "{}", fixture.path.display());
            file["version"].as_u64().expect("version")
        };
        assert_eq!(declared, fixture.version, "{}", fixture.path.display());
    }
}

#[test]
fn every_fixture_loads_migrates_the_same_way_every_time_and_saves_back() {
    for fixture in fixtures() {
        let at = fixture.path.display();

        // いまの版に上げた結果は、何度やっても 1 バイトも変わらない。上げたものをもう一度上げても変わらない。
        let migrated = migrate(&fixture.text).unwrap_or_else(|error| panic!("{at}: {error}"));
        assert_eq!(migrate(&fixture.text).expect("again"), migrated, "{at}");
        assert_eq!(migrate(&migrated).expect("current"), migrated, "{at}");
        let envelope: Value = serde_json::from_str(&migrated).expect("json");
        assert_eq!(envelope["version"], CURRENT_VERSION, "{at}");

        // 読めて、検査を通る。上げてから読んでも同じ。
        let session = aoto_file::load(&fixture.path).unwrap_or_else(|error| {
            panic!(
                "{error}\n見本が読めなくなりました。見本は書き換えないでください。\
                 Project の形を変えたのなら、ファイルの版を上げます: \
                 crates/aoto-file/src/migrations/mod.rs の先頭の手順に従ってください"
            )
        });
        assert_eq!(decode(&migrated).expect("migrated"), session, "{at}");
        assert_eq!(aoto_file::validation::validate(&session), Ok(()), "{at}");
        assert!(session.undo_depth() > 0, "{at}: 見本には Undo 履歴を入れる");
        assert!(
            !session.redo_history().is_empty(),
            "{at}: 見本には Redo 履歴を入れる"
        );

        // 保存し直すと、いまの版になり、開けば同じもの。見本そのものは書き換わらない。
        let saved = temp(&format!("{}-{}", fixture.version, fixture.name));
        aoto_file::save(&saved, &session).expect("save");
        let text = std::fs::read_to_string(&saved).expect("read");
        let loaded = aoto_file::load(&saved);
        let _ = std::fs::remove_file(&saved);
        assert_eq!(loaded.expect("load"), session, "{at}");
        assert_eq!(text, encode(&session).expect("encode"), "{at}");
        assert!(
            text.starts_with(&format!(
                r#"{{"format":"aoto-project","version":{CURRENT_VERSION},"payload":{{"#
            )),
            "{at}"
        );
        assert_eq!(
            std::fs::read_to_string(&fixture.path).expect("read"),
            fixture.text,
            "{at}"
        );
    }
}

/// 起動・停止がプロジェクトの revision を進めていた、最後の版。
const LAST_VERSION_COUNTING_PLAYBACK: u64 = 2;

/// 見本のスクリプト (`early.sh` / `history.sh`) が版 2 まで実行していた起動の数。
/// 版 3 からは、ファイルに対する起動は断られるので、スクリプトから外してある。
const LAUNCHES_IN_THE_OLD_SCRIPTS: u64 = 1;

#[test]
fn fixtures_with_the_same_name_hold_the_same_session_in_every_version() {
    let mut by_name: BTreeMap<String, Vec<(PathBuf, u64, Session)>> = BTreeMap::new();
    for fixture in fixtures() {
        let session = decode(&fixture.text).expect("decode");
        by_name
            .entry(fixture.name)
            .or_default()
            .push((fixture.path, fixture.version, session));
    }
    assert!(by_name.values().any(|versions| versions.len() > 1));
    // revision だけを除いた、保存される中身。
    let without_revision = |session: &Session| {
        let mut json = serde_json::to_value(session).expect("serialize");
        json.as_object_mut().expect("object").remove("revision");
        json
    };
    for versions in by_name.values() {
        let (last_path, _, last) = versions.last().expect("fixture");
        for (path, version, session) in versions {
            let message = format!(
                "{} と {} は同じコマンド列から作ったのに、読んだ結果が違います。\
                 手順 (src/migrations/) が中身を変えています",
                path.display(),
                last_path.display()
            );
            // プロジェクト・履歴・ID は、どの版から読んでも同じ。
            assert_eq!(
                without_revision(session),
                without_revision(last),
                "{message}"
            );
            // revision も同じ。ただし版 2 までは起動も数えていたので、そのぶんだけ大きい (手順は revision を減らさない)。
            let counted = if *version <= LAST_VERSION_COUNTING_PLAYBACK {
                LAUNCHES_IN_THE_OLD_SCRIPTS
            } else {
                0
            };
            assert_eq!(
                session.revision().get(),
                last.revision().get() + counted,
                "{message}"
            );
        }
    }
}

// 監査 (#15) の A3: 版 2 までは `playing` がプロジェクトと履歴に入っていて、起動のたびに履歴が 1 つ増えていた。
#[test]
fn a_version_2_file_loses_playing_and_the_history_entries_that_only_launched() {
    for fixture in fixtures() {
        if fixture.version != 2 {
            continue;
        }
        let at = fixture.path.display();
        let before: Value = serde_json::from_str(&fixture.text).expect("json");
        assert!(fixture.text.contains(r#""playing":3"#) || fixture.text.contains(r#""playing":1"#));
        let migrated = migrate(&fixture.text).expect("migrate");
        assert!(!migrated.contains("playing"), "{at}");
        let after: Value = serde_json::from_str(&migrated).expect("json");
        let (before, after) = (&before["payload"], &after["payload"]);
        // 起動 1 つぶんの履歴が外れる。revision と次に配る ID は変わらない。
        let depth = |payload: &Value, key: &str| payload[key].as_array().expect("history").len();
        assert_eq!(depth(after, "undo"), depth(before, "undo") - 1, "{at}");
        assert_eq!(depth(after, "redo"), depth(before, "redo"), "{at}");
        assert_eq!(after["revision"], before["revision"], "{at}");
        assert_eq!(after["next_id"], before["next_id"], "{at}");

        // 開いた直後は何も鳴っておらず、Undo / Redo をどれだけしても鳴り出さない。どの Undo も何かを変える。
        let mut session = decode(&fixture.text).expect("decode");
        assert_eq!(session.runtime(), &aoto_core::Runtime::default(), "{at}");
        while session.dispatch(&Command::Redo).is_ok() {}
        let mut previous = session.project().clone();
        while session.dispatch(&Command::Undo).is_ok() {
            assert_eq!(session.runtime().playing(), [], "{at}");
            assert_ne!(
                session.project(),
                &previous,
                "{at}: 何も変えない Undo が残っています"
            );
            previous = session.project().clone();
        }
    }
}

/// 版 2 のプロジェクト 1 つ。トラックは 1 つで、`playing` は再生中のシーン番号 (止まっていれば null)。
fn v2_project(tempo: f64, name: &str, playing: Value) -> Value {
    json!({"tempo": tempo, "scenes": [], "tracks": [{
        "id": 1, "name": name, "gain_db": 0.0, "drive_db": 0.0, "instrument": "saw",
        "distortion": "fold", "crush_bits": 0, "crush_rate_hz": 0.0, "filter": "off",
        "cutoff_hz": 1000.0, "resonance": 0.0, "clips": [], "playing": playing,
    }]})
}

fn v2_file(undo: Value, project: Value, redo: Value, revision: u64) -> String {
    json!({
        "format": FORMAT,
        "version": 2,
        "payload": {"project": project, "undo": undo, "redo": redo, "revision": revision, "next_id": 2},
    })
    .to_string()
}

/// (テンポ, トラック名)。
fn state(project: &aoto_core::Project) -> (f64, String) {
    (project.tempo, project.tracks[0].name.clone())
}

// 独立レビュー (#77): それまでの例は `playing` がすべて null で、起動・停止の記録が実際に消えるところを見ていなかった。
#[test]
fn launches_on_both_sides_of_the_cursor_leave_the_history_and_only_edits_remain() {
    // 版 2 での操作: テンポ 111 → 174.5 に編集 → 起動 (いま) → [取り消した] 停止 → [取り消した] テンポ 144 に編集。
    let file = v2_file(
        json!([
            v2_project(111.0, "A", json!(null)),
            v2_project(174.5, "A", json!(null))
        ]),
        v2_project(174.5, "A", json!(1)),
        // redo は、末尾がいまの状態の隣。
        json!([
            v2_project(144.0, "A", json!(null)),
            v2_project(174.5, "A", json!(null))
        ]),
        37,
    );
    let mut session = decode(&file).expect("decode");
    assert_eq!(aoto_file::validation::validate(&session), Ok(()));
    // 起動と停止の 1 つずつが外れて、Undo / Redo の深さは 2 / 2 から 1 / 1 になる。revision は変わらない。
    assert_eq!(
        (
            session.undo_depth(),
            session.redo_history().len(),
            session.revision().get()
        ),
        (1, 1, 37)
    );
    assert_eq!(state(session.project()), (174.5, "A".to_owned()));
    let mut walked = Vec::new();
    for command in [Command::Undo, Command::Redo, Command::Redo] {
        session.dispatch(&command).expect("history");
        assert_eq!(session.runtime().playing(), [], "{command:?}");
        walked.push((session.project().tempo, session.revision().get()));
    }
    assert_eq!(walked, [(111.0, 38), (174.5, 39), (144.0, 40)]);
    assert_eq!((session.undo_depth(), session.redo_history().len()), (2, 0));
    assert!(session.dispatch(&Command::Redo).is_err());
}

#[test]
fn equal_states_that_are_not_neighbours_stay_in_the_history() {
    // 履歴 (古い順): A → A (起動) → B → A | B (いま) | A (起動したまま編集) → B → B (停止)。
    // 隣り合う同じ中身だけが 1 つになる。A → B → A → B の行き来は、同じ中身が離れて並ぶだけなので残る。
    let file = v2_file(
        json!([
            v2_project(120.0, "A", json!(null)),
            v2_project(120.0, "A", json!(1)),
            v2_project(120.0, "B", json!(1)),
            v2_project(120.0, "A", json!(null)),
        ]),
        v2_project(120.0, "B", json!(null)),
        json!([
            v2_project(120.0, "B", json!(null)),
            v2_project(120.0, "B", json!(1)),
            v2_project(120.0, "A", json!(1)),
        ]),
        12,
    );
    let mut session = decode(&file).expect("decode");
    assert_eq!(aoto_file::validation::validate(&session), Ok(()));
    let names = |history: &[aoto_core::Project]| -> Vec<String> {
        history.iter().map(|project| state(project).1).collect()
    };
    assert_eq!(names(session.undo_history()), ["A", "B", "A"]);
    assert_eq!(state(session.project()).1, "B");
    assert_eq!(names(session.redo_history()), ["B", "A"]);
    assert_eq!(session.revision().get(), 12);

    // 端から端までたどると、1 つ進むごとに中身が変わる (何も変えない Undo / Redo は残っていない)。
    while session.dispatch(&Command::Undo).is_ok() {}
    let mut walked = vec![state(session.project()).1];
    while session.dispatch(&Command::Redo).is_ok() {
        assert_eq!(session.runtime().playing(), []);
        walked.push(state(session.project()).1);
    }
    assert_eq!(walked, ["A", "B", "A", "B", "A", "B"]);
    assert_eq!(session.revision().get(), 12 + 3 + 5);
}

#[test]
fn dropping_playing_keeps_the_current_project_and_merges_only_equal_neighbours() {
    let track = |name: &str, playing: Value| {
        json!({
            "id": 1, "name": name, "gain_db": 0.0, "drive_db": 0.0, "instrument": "saw",
            "distortion": "fold", "crush_bits": 0, "crush_rate_hz": 0.0, "filter": "off",
            "cutoff_hz": 1000.0, "resonance": 0.0, "clips": [], "playing": playing,
        })
    };
    let project = |tempo: f64, name: &str, playing: Value| json!({"tempo": tempo, "scenes": [], "tracks": [track(name, playing)]});
    // 履歴 (古い順): A → A (停止の記録) → B → B (いま) → B (取り消した停止) → C (取り消した編集)。
    let file = json!({
        "format": FORMAT,
        "version": 2,
        "payload": {
            "project": project(120.0, "B", json!(null)),
            "undo": [
                project(120.0, "A", json!(null)),
                project(120.0, "A", json!(null)),
                project(120.0, "B", json!(null)),
            ],
            "redo": [project(130.0, "C", json!(null)), project(120.0, "B", json!(null))],
            "revision": 9,
            "next_id": 2,
        },
    });
    let migrated: Value =
        serde_json::from_str(&migrate(&file.to_string()).expect("migrate")).expect("json");
    let names = |history: &Value| -> Vec<String> {
        history
            .as_array()
            .expect("history")
            .iter()
            .map(|project| {
                project["tracks"][0]["name"]
                    .as_str()
                    .expect("name")
                    .to_owned()
            })
            .collect()
    };
    let payload = &migrated["payload"];
    assert_eq!(migrated["version"], CURRENT_VERSION);
    assert_eq!(payload["project"]["tracks"][0]["name"], "B");
    assert_eq!(names(&payload["undo"]), ["A"]);
    assert_eq!(names(&payload["redo"]), ["C"]);
    assert_eq!(
        (&payload["revision"], &payload["next_id"]),
        (&json!(9), &json!(2))
    );
    let session = decode(&file.to_string()).expect("decode");
    assert_eq!(aoto_file::validation::validate(&session), Ok(()));

    // いまの版のファイルは、同じ中身が隣り合っていても、そのまま (何も変えない編集も履歴に残る)。
    let mut session = Session::demo();
    for _ in 0..2 {
        session
            .dispatch(&Command::TempoSet { bpm: 174.0 })
            .expect("tempo");
    }
    let text = encode(&session).expect("encode");
    let value = |text: &str| serde_json::from_str::<Value>(text).expect("json");
    assert_eq!(value(&migrate(&text).expect("migrate")), value(&text));
    assert_eq!(decode(&text).expect("decode").undo_depth(), 2);
    // いまの版のファイルに `playing` があれば、知らない項目として断る (消すのは、版 2 までのファイルだけ)。
    let mut stray = value(&text);
    stray["payload"]["project"]["tracks"][0]["playing"] = json!(1);
    let error = refusal(&stray);
    assert!(
        error.contains("unknown field at /project/tracks/0/playing"),
        "{error}"
    );
    // 封筒のない裸の Session は版 0 としてすべての手順を通るが、いまの版の形なら変わらない。
    let bare = serde_json::from_str::<Value>(&text).expect("json")["payload"].to_string();
    assert_eq!(decode(&bare).expect("bare").undo_depth(), 2);
}

#[test]
fn a_file_from_before_sound_shaping_gets_the_defaults_and_keeps_its_history() {
    let early = fixtures()
        .into_iter()
        .find(|fixture| fixture.version == 0 && fixture.name == "early")
        .expect("v0-early.aoto");
    assert!(!early.text.contains("instrument"));
    let mut session = decode(&early.text).expect("decode");
    assert_eq!(
        (session.undo_depth(), session.redo_history().len()),
        // スクリプトは 14 個の編集と起動 1 つのあと、Undo を 2 回。起動は履歴に残らない (版 2 → 3 の手順が外す)。
        (13, 2)
    );
    let bass = &session.project().tracks[0];
    assert_eq!((bass.gain_db, bass.drive_db), (-3.0, 18.0));
    assert_eq!(bass.instrument, Instrument::Saw);
    assert_eq!((bass.cutoff_hz, bass.crush_bits), (1000.0, 0));
    // 履歴の中のプロジェクトも、同じように上がっている。
    session.dispatch(&Command::Redo).expect("redo");
    assert_eq!(session.project().tracks[1].name, "Acid");
    while session.dispatch(&Command::Undo).is_ok() {}
    assert_eq!(session.project(), &Project::default());
}

#[test]
fn a_file_from_a_newer_aoto_is_refused_and_left_alone() {
    let mut file = current_file();
    file["version"] = json!(CURRENT_VERSION + 1);
    // 新しい版は、封筒にもペイロードにも、ここが知らないものを持っているかもしれない。
    file["assets"] = json!([]);
    file["payload"] = json!({"something": "else"});
    let text = file.to_string();
    let path = temp("newer");
    std::fs::write(&path, &text).expect("write");

    let mut doc = Document::unsaved(Session::demo());
    doc.dispatch(&Command::TempoSet { bpm: 99.0 })
        .expect("tempo");
    let before = doc.clone();
    let error = doc.open(&path).expect_err("newer").to_string();
    assert_eq!(doc, before);
    // CLI のファイルモードが通る入口も同じ。ここで断るので、古い aoto が上書きすることはない。
    assert!(aoto_file::load_or_default(&path).is_err());
    let after = std::fs::read_to_string(&path).expect("read");
    let _ = std::fs::remove_file(&path);
    assert_eq!(after, text);

    let next = CURRENT_VERSION + 1;
    for part in [
        "aoto-file-format-newer",
        &format!("format version {next}"),
        &format!("reads up to version {CURRENT_VERSION}"),
        "saved by a newer aoto",
        "Update aoto",
    ] {
        assert!(error.contains(part), "{error:?} lacks {part:?}");
    }
    assert!(migrate(&text).is_err());
}

#[test]
fn a_broken_envelope_is_refused() {
    let with = |key: &str, value: Value| {
        let mut file = current_file();
        file[key] = value;
        file
    };
    let without = |key: &str| {
        let mut file = current_file();
        file.as_object_mut().expect("object").remove(key);
        file
    };
    for (file, expected) in [
        (with("format", json!("midi")), r#"the format is "midi""#),
        (with("format", json!(1)), "the format is 1"),
        (with("version", json!(0)), "whole number from 1, found 0"),
        (with("version", json!(-1)), "found -1"),
        (with("version", json!(1.0)), "found 1.0"),
        (with("version", json!("1")), r#"found "1""#),
        (without("version"), "found null"),
        (without("payload"), "no payload"),
        (with("payload", json!(null)), "not an aoto project"),
        (with("extra", json!(1)), "unknown field at /extra"),
        (json!([current_file()]), "expected a JSON object"),
    ] {
        let error = refusal(&file);
        assert!(error.contains(expected), "{error:?} lacks {expected:?}");
        assert!(error.contains("not an aoto project"), "{error}");
    }
    // format のないものは版 0 (裸の Session) として読むので、封筒の残りは知らない項目になる。
    let error = refusal(&without("format"));
    assert!(error.contains("not an aoto project"), "{error}");
}

#[test]
fn unknown_and_missing_fields_are_refused_in_the_current_version() {
    let pointer = "/payload/undo/0/tracks/1";
    let mut unknown = current_file();
    unknown.pointer_mut(pointer).expect("track")["pan"] = json!(0.5);
    let error = refusal(&unknown);
    assert!(
        error.contains("unknown field at /undo/0/tracks/1/pan"),
        "{error}"
    );

    let mut missing = current_file();
    let track = missing.pointer_mut(pointer).expect("track");
    track.as_object_mut().expect("object").remove("cutoff_hz");
    let error = refusal(&missing);
    assert!(
        error.contains("missing field at /undo/0/tracks/1/cutoff_hz"),
        "{error}"
    );

    // 版 0 のファイルで足りないのは、項目がまだなかった頃のファイルだから。手順が補う。
    let legacy = missing["payload"].to_string();
    let session = decode(&legacy).expect("version 0");
    assert_eq!(session.undo_history()[0].tracks[1].cutoff_hz, 1000.0);
    // 知らない項目は、版 0 でも断る。
    let error = refusal(&unknown["payload"]);
    assert!(
        error.contains("unknown field at /undo/0/tracks/1/pan"),
        "{error}"
    );
}

#[test]
fn a_field_given_twice_is_refused_at_any_depth() {
    let file = encode(&Session::default()).expect("encode");
    let version = format!(r#""version":{CURRENT_VERSION}"#);
    for (from, to) in [
        (version.as_str(), format!("{version},{version}")),
        (
            r#""tempo":120.0"#,
            r#""tempo":120.0,"tempo":120.0"#.to_owned(),
        ),
        (r#""next_id":1"#, r#""next_id":1,"next_id":1"#.to_owned()),
    ] {
        let twice = file.replace(from, &to);
        assert_ne!(twice, file);
        let error = decode(&twice).expect_err("duplicate").to_string();
        assert!(error.contains("duplicate field"), "{error}");
        assert!(migrate(&twice).is_err());
    }
}

/// プロジェクトの中のすべての ID (シーン、トラック、クリップ、ノート)。
fn ids(project: &Project) -> Vec<u64> {
    let mut all: Vec<u64> = project.scenes.iter().map(|scene| scene.id.get()).collect();
    for track in &project.tracks {
        all.push(track.id.get());
        for clip in track.clips.iter().flatten() {
            all.push(clip.id.get());
            all.extend(clip.notes.iter().map(|note| note.id.get()));
        }
    }
    all
}

#[test]
fn a_file_from_before_ids_gets_the_same_ids_every_time_and_keeps_them_through_its_history() {
    let old = fixtures()
        .into_iter()
        .find(|fixture| fixture.version == 1 && fixture.name == "history")
        .expect("v1-history.aoto");
    assert!(!old.text.contains(r#""id""#) && !old.text.contains("next_id"));
    let mut session = decode(&old.text).expect("decode");
    assert_eq!(decode(&old.text).expect("again"), session);

    // history.sh は 37 個のコマンド (最後の 2 つは undo) で、16 個のものを作る。
    let payload: Value = serde_json::from_str(&migrate(&old.text).expect("migrate")).expect("json");
    assert_eq!(payload["payload"]["revision"], 37);
    assert_eq!(payload["payload"]["next_id"], 17);

    // いまは 3 トラック。Redo の先 (track-remove 3 のあと) は 2 トラックで、残った 2 つは同じ ID のまま。
    let now: Vec<_> = session.project().tracks.iter().map(|t| t.id).collect();
    let removed: Vec<_> = session.redo_history()[0]
        .tracks
        .iter()
        .map(|t| t.id)
        .collect();
    assert_eq!(now.len(), 3);
    assert_eq!(removed, now[..2]);

    // 履歴をどこまで戻っても、ID は重ならず、同じものは同じ ID。新しく作るものは、どれとも重ならない。
    let mut seen: BTreeMap<u64, String> = BTreeMap::new();
    let mut check = |project: &Project| {
        let all = ids(project);
        let unique: std::collections::BTreeSet<_> = all.iter().collect();
        assert_eq!(unique.len(), all.len(), "{all:?}");
        for track in &project.tracks {
            let name = seen
                .entry(track.id.get())
                .or_insert_with(|| track.name.clone());
            // history.sh がトラックの名前を変えるのは 1 度 (Bass → Reese)。
            assert!(
                *name == track.name || (name.as_str(), track.name.as_str()) == ("Reese", "Bass"),
                "id {} は {name} だったのに、{} になりました",
                track.id,
                track.name
            );
        }
        for scene in &project.scenes {
            let name = seen
                .entry(scene.id.get())
                .or_insert_with(|| scene.name.clone());
            assert_eq!(*name, scene.name);
        }
    };
    check(session.project());
    while session.dispatch(&Command::Redo).is_ok() {
        check(session.project());
    }
    while session.dispatch(&Command::Undo).is_ok() {
        check(session.project());
    }
    assert_eq!(session.project(), &Project::default());
    session
        .dispatch(&Command::SceneAdd {
            name: "New".to_owned(),
        })
        .expect("add");
    assert_eq!(session.project().scenes[0].id.get(), 17);
}

#[test]
fn a_bare_session_that_already_has_ids_keeps_them() {
    // 封筒のない JSON は版 0 として、すべての手順を通る。すでに ID を持つものには、振り直さない。
    let mut session = Session::demo();
    session
        .dispatch(&Command::TrackRemove { track: 1.into() })
        .expect("remove");
    session.dispatch(&Command::Undo).expect("undo");
    let bare = serde_json::to_string(&session).expect("serialize");
    assert_eq!(decode(&bare).expect("decode"), session);
}

/// ID と revision ができる前 (版 1) のファイルにする: すべての `id` と、`revision`・`next_id` を取り除く。
fn before_ids(session: &Session) -> String {
    fn strip(value: &mut Value) {
        match value {
            Value::Object(fields) => {
                fields.remove("id");
                fields.values_mut().for_each(strip);
            }
            Value::Array(items) => items.iter_mut().for_each(strip),
            _ => {}
        }
    }
    let mut payload = serde_json::to_value(session).expect("serialize");
    strip(&mut payload);
    let fields = payload.as_object_mut().expect("object");
    fields.remove("revision");
    fields.remove("next_id");
    json!({"format": FORMAT, "version": 1, "payload": payload}).to_string()
}

/// コマンド列を版 2 で実行したセッションと、それを版 1 の形にして読み直した (ID を振り直した) セッション。
fn real_and_migrated(commands: &[Value]) -> (Session, Session) {
    let mut real = Session::default();
    for command in commands {
        let command: Command = serde_json::from_value(command.clone()).expect("command");
        real.dispatch(&command)
            .unwrap_or_else(|e| panic!("{command:?}: {e}"));
    }
    let migrated = decode(&before_ids(&real)).expect("decode");
    assert_eq!(aoto_file::validation::validate(&migrated), Ok(()));
    (real, migrated)
}

/// 直前の状態 (Undo で戻る先) にあった ID。
fn ids_before(session: &Session) -> Vec<u64> {
    ids(session.undo_history().last().expect("history"))
}

// 独立レビュー (#68): 同じ名前で置き換えたクリップが、置き換える前のクリップと同じ ID になり、
// Undo のあと「新しいクリップの ID」で指したコマンドが、古いクリップのノートを消した。
#[test]
fn a_clip_replaced_under_the_same_name_gets_a_fresh_id_when_migrated() {
    let (real, mut migrated) = real_and_migrated(&[
        json!({"type": "scene_add", "name": "A"}),
        json!({"type": "track_add", "name": "T"}),
        json!({"type": "clip_set", "track": 1, "scene": 1, "name": "C"}),
        json!({"type": "note_add", "track": 1, "scene": 1, "pitch": 60, "start": 0.0, "length": 1.0}),
        json!({"type": "clip_set", "track": 1, "scene": 1, "name": "C"}),
    ]);
    let clip = |session: &Session| {
        session.project().tracks[0].clips[0]
            .as_ref()
            .expect("clip")
            .id
    };
    assert!(!ids_before(&real).contains(&clip(&real).get()));
    let replaced = clip(&migrated);
    assert!(
        !ids_before(&migrated).contains(&replaced.get()),
        "置き換えたクリップが、置き換える前のクリップの ID {replaced} を引き継ぎました。\
         同じものだと証明できない遷移では、新しい ID を振ってください (v1_to_v2.rs の先頭の規則)"
    );
    // ID まで、版 2 が配ったものと同じ。
    assert_eq!(migrated, real);

    // Undo で古いクリップに戻っても、新しいクリップの ID は古いクリップを指さない。
    migrated.dispatch(&Command::Undo).expect("undo");
    let track = migrated.project().tracks[0].id;
    let clear = Command::NotesClear {
        track: track.into(),
        scene: replaced.into(),
    };
    assert!(migrated.dispatch(&clear).is_err());
    let notes = &migrated.project().tracks[0].clips[0]
        .as_ref()
        .expect("clip")
        .notes;
    assert_eq!(notes.len(), 1);
}

#[test]
fn a_clip_that_may_have_been_replaced_gets_a_fresh_id_when_migrated() {
    // notes-clear の結果 (空で既定の長さ) は、同じ名前での clip-set の結果と区別できない。
    let (real, migrated) = real_and_migrated(&[
        json!({"type": "scene_add", "name": "A"}),
        json!({"type": "track_add", "name": "T"}),
        json!({"type": "clip_set", "track": 1, "scene": 1, "name": "C"}),
        json!({"type": "note_add", "track": 1, "scene": 1, "pitch": 60, "start": 0.0, "length": 1.0}),
        json!({"type": "notes_clear", "track": 1, "scene": 1}),
    ]);
    let clip = |session: &Session| {
        session.project().tracks[0].clips[0]
            .as_ref()
            .expect("clip")
            .id
            .get()
    };
    assert!(
        ids_before(&real).contains(&clip(&real)),
        "本物は同じクリップ"
    );
    assert!(
        !ids_before(&migrated).contains(&clip(&migrated)),
        "証明できないので新しい ID"
    );

    // 何も変えないコマンド (止まっているトラックの track-stop) のあとの空のクリップも、
    // 同じ名前での clip-set と区別できない。
    let (_, migrated) = real_and_migrated(&[
        json!({"type": "scene_add", "name": "A"}),
        json!({"type": "track_add", "name": "T"}),
        json!({"type": "clip_set", "track": 1, "scene": 1, "name": "C"}),
        json!({"type": "track_stop", "track": 1}),
    ]);
    assert!(!ids_before(&migrated).contains(&clip(&migrated)));

    // ほかの場所が変わっていれば、このクリップには触れていないと分かる。空でないクリップは置き換えの結果ではない。
    let (real, migrated) = real_and_migrated(&[
        json!({"type": "scene_add", "name": "A"}),
        json!({"type": "track_add", "name": "T"}),
        json!({"type": "clip_set", "track": 1, "scene": 1, "name": "C"}),
        json!({"type": "tempo_set", "bpm": 140.0}),
        json!({"type": "note_add", "track": 1, "scene": 1, "pitch": 60, "start": 0.0, "length": 1.0}),
        json!({"type": "note_move", "track": 1, "scene": 1, "note": 1, "pitch": 62, "start": 1.0}),
    ]);
    assert_eq!(migrated, real);
}

// 独立レビュー (#68): 中身が等しいものの片方を消したとき、残ったのがどちらかは分からない。
#[test]
fn survivors_among_equal_siblings_get_fresh_ids_when_migrated() {
    // 同じ名前 (中身が等しい) のトラック 3 つから、先頭を消す。
    let (real, migrated) = real_and_migrated(&[
        json!({"type": "track_add", "name": "Same"}),
        json!({"type": "track_add", "name": "Same"}),
        json!({"type": "track_add", "name": "Other"}),
        json!({"type": "track_add", "name": "Same"}),
        json!({"type": "track_remove", "track": 1}),
    ]);
    let tracks = |session: &Session| -> Vec<(String, u64)> {
        let tracks = session.project().tracks.iter();
        tracks.map(|t| (t.name.clone(), t.id.get())).collect()
    };
    assert_eq!(
        tracks(&real),
        [
            ("Same".to_owned(), 2),
            ("Other".to_owned(), 3),
            ("Same".to_owned(), 4)
        ]
    );
    let before = ids_before(&migrated);
    for (name, id) in tracks(&migrated) {
        assert_eq!(
            before.contains(&id),
            name == "Other",
            "{name} (id {id}): 中身が等しいものの一部が消えたとき、残ったものは新しい ID。ほかは同じ ID のまま"
        );
    }

    // 同じ中身のノート 2 つから、先頭を消す。残ったノートは、消されたノートの ID を名乗らない。
    let (real, migrated) = real_and_migrated(&[
        json!({"type": "scene_add", "name": "A"}),
        json!({"type": "track_add", "name": "T"}),
        json!({"type": "clip_set", "track": 1, "scene": 1, "name": "C"}),
        json!({"type": "note_add", "track": 1, "scene": 1, "pitch": 60, "start": 0.0, "length": 1.0}),
        json!({"type": "note_add", "track": 1, "scene": 1, "pitch": 60, "start": 0.0, "length": 1.0}),
        json!({"type": "note_add", "track": 1, "scene": 1, "pitch": 72, "start": 2.0, "length": 1.0}),
        json!({"type": "note_remove", "track": 1, "scene": 1, "note": 1}),
    ]);
    let notes = |session: &Session| -> Vec<(u8, u64)> {
        let clip = session.project().tracks[0].clips[0].as_ref().expect("clip");
        clip.notes.iter().map(|n| (n.pitch, n.id.get())).collect()
    };
    assert_eq!(notes(&real), [(60, 5), (72, 6)]);
    let before = ids_before(&migrated);
    for (pitch, id) in notes(&migrated) {
        assert_eq!(before.contains(&id), pitch == 72, "pitch {pitch} (id {id})");
    }

    // 中身が違えば、どれが残ったかは決まる。ID まで本物と同じ。
    let (real, migrated) = real_and_migrated(&[
        json!({"type": "track_add", "name": "A"}),
        json!({"type": "track_add", "name": "B"}),
        json!({"type": "track_add", "name": "C"}),
        json!({"type": "track_remove", "track": 2}),
        json!({"type": "track_remove", "track": 1}),
    ]);
    assert_eq!(migrated, real);
}
