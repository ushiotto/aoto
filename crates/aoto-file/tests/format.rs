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
    let mut session = Session::new(Project::demo());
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

#[test]
fn fixtures_with_the_same_name_hold_the_same_session_in_every_version() {
    let mut by_name: BTreeMap<String, Vec<(PathBuf, Session)>> = BTreeMap::new();
    for fixture in fixtures() {
        let session = decode(&fixture.text).expect("decode");
        by_name
            .entry(fixture.name)
            .or_default()
            .push((fixture.path, session));
    }
    assert!(by_name.values().any(|versions| versions.len() > 1));
    for versions in by_name.values() {
        let (first_path, first) = &versions[0];
        for (path, session) in versions {
            assert_eq!(
                session,
                first,
                "{} と {} は同じコマンド列から作ったのに、読んだ結果が違います。\
                 手順 (src/migrations/) が中身を変えています",
                path.display(),
                first_path.display()
            );
        }
    }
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
        (14, 2)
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

    let mut doc = Document::unsaved(Session::new(Project::demo()));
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
    let mut session = Session::new(Project::demo());
    session
        .dispatch(&Command::TrackRemove { track: 1.into() })
        .expect("remove");
    session.dispatch(&Command::Undo).expect("undo");
    let bare = serde_json::to_string(&session).expect("serialize");
    assert_eq!(decode(&bare).expect("decode"), session);
}
