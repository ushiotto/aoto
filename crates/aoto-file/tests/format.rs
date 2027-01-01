//! プロジェクトファイルの版: 封筒、古い版からの読み取り、新しい版の拒否。
//! 見本 (`tests/fixtures/`) は、それぞれの版の aoto が実際に保存したファイル。

#![cfg(test)]

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use aoto_cases::stored::{every, fixture, folder, stored, Stored, WHOLE};
use aoto_core::{Command, DeviceKind, DeviceSettings, Instrument, ParamId, Project, Session};
use aoto_file::format::{decode, encode, migrate, FORMAT};
use aoto_file::CURRENT_VERSION;
use serde_json::{json, Value};

/// 見本 1 つ。ファイル名は `v<版>-<名前>.aoto`。
struct Fixture {
    version: u64,
    name: String,
    path: PathBuf,
    text: String,
}

/// 置いてある見本のすべて。
fn fixtures() -> Vec<Fixture> {
    let of = |own: Stored| Fixture {
        path: folder().join(own.file()),
        version: own.version,
        name: own.name,
        text: own.text,
    };
    stored().into_iter().map(of).collect()
}

fn temp(name: &str) -> aoto_cases::Held {
    aoto_cases::Folder::new(&format!("format-{name}")).holding("song.aoto")
}

/// Undo で戻れる状態 (古い順) と、Redo で進める状態 (すぐやり直すものが末尾)。履歴は変更の並びなので、
/// 写しの上で実際に取り消し・やり直しをして集める。
fn states(session: &Session) -> (Vec<Project>, Vec<Project>) {
    let mut walker = session.clone();
    let mut undo = Vec::new();
    while walker.dispatch(&Command::Undo).is_ok() {
        undo.push(walker.project().clone());
    }
    undo.reverse();
    let mut walker = session.clone();
    let mut redo = Vec::new();
    while walker.dispatch(&Command::Redo).is_ok() {
        redo.push(walker.project().clone());
    }
    redo.reverse();
    (undo, redo)
}

/// デバイスができる前 (版 4 まで) の形にする: トラックの `devices` を、トラックの音作りの項目に戻す。
/// JSON のどこにあるトラックにも効く。デバイスの ID は消える (版 4 までのファイルにはない)。
/// チェーンが、版 4 までのトラックと同じ並び (音源、歪み、クラッシャー、フィルター、音量。バイパスなし) であること。
fn before_devices(mut value: Value) -> Value {
    fn walk(value: &mut Value) {
        match value {
            Value::Object(fields) => {
                // 役割・出力の先・センドは、版 11 から。どれも、上げたときに入る値のままであること。
                if fields.contains_key("clips") {
                    let added = ["role", "output", "sends"].map(|field| fields.remove(field));
                    assert_eq!(json!(added), json!(["track", null, []]));
                }
                // 起動の設定は、版 9 から。プロジェクトと、クリップにある。
                if let Some(launch) = fields.remove("launch") {
                    let defaults = if fields.contains_key("tempo") {
                        json!(aoto_core::LaunchSettings::default())
                    } else {
                        json!(aoto_core::ClipLaunchSettings::default())
                    };
                    assert_eq!(
                        launch, defaults,
                        "版 7 までの形には、既定の設定しか書けません"
                    );
                }
                // トランスポートの設定は、版 7 から (版 6 までのプロジェクトにはない)。上げると、既定の設定が入る。
                if fields.contains_key("tempo") {
                    if let Some(transport) = fields.remove("transport") {
                        assert_eq!(
                            transport,
                            json!(aoto_core::TransportSettings::default()),
                            "版 6 までの形には、既定の設定しか書けません"
                        );
                    }
                }
                // 途中の拍子の変化は、版 49 から。
                if let Some(signatures) = fields.remove("signatures") {
                    assert_eq!(signatures, json!([]));
                }
                // 途中のテンポの変化は、版 51 から。
                if let Some(tempos) = fields.remove("tempos") {
                    assert_eq!(tempos, json!([]));
                }
                // 版 6 で足したもの。値を変えていないこと (古いファイルが持てない編集は、使わない)。
                if let Some(strip) = fields.remove("strip") {
                    assert_eq!(strip, json!(aoto_core::Strip::default()));
                }
                if let Some(master) = fields.remove("master") {
                    assert_eq!(master, json!(aoto_core::Master::default()));
                }
                if let Some(Value::Array(devices)) = fields.remove("devices") {
                    let kinds: Vec<&Value> = devices.iter().map(|device| &device["kind"]).collect();
                    assert_eq!(kinds, ["instrument", "drive", "crush", "filter", "gain"]);
                    // サンプラーの設定は版 13 から、FM の設定は版 39 から、ウェーブテーブルの設定は版 42 から、アナログの設定は版 43 から。上げると、既定の設定が入る。
                    let sampler = json!(DeviceSettings::default_of(DeviceKind::Instrument));
                    let is_added = |key: &str| {
                        ["sample", "table"].contains(&key)
                            || ["smp_", "fm_", "wt_", "an_"]
                                .iter()
                                .any(|own| key.starts_with(own))
                    };
                    for device in devices {
                        assert_eq!(device["bypassed"], false);
                        let Value::Object(device) = device else {
                            panic!("a device is an object")
                        };
                        let own = |key: &String| {
                            !["id", "bypassed", "kind"].contains(&key.as_str()) && !is_added(key)
                        };
                        for (key, value) in device.iter().filter(|(key, _)| is_added(key)) {
                            assert_eq!(
                                value, &sampler[key],
                                "版 12 までの形には、既定の設定しか書けません"
                            );
                        }
                        fields.extend(device.into_iter().filter(|(key, _)| own(key)));
                    }
                }
                fields.values_mut().for_each(walk);
            }
            Value::Array(items) => items.iter_mut().for_each(walk),
            _ => {}
        }
    }
    walk(&mut value);
    value
}

/// JSON の中の、デバイスの ID。
fn device_ids(value: &Value) -> std::collections::BTreeSet<u64> {
    let mut found = std::collections::BTreeSet::new();
    match value {
        Value::Object(fields) => {
            for (key, field) in fields {
                if let ("devices", Value::Array(devices)) = (key.as_str(), field) {
                    found.extend(devices.iter().filter_map(|device| device["id"].as_u64()));
                }
                found.extend(device_ids(field));
            }
        }
        Value::Array(items) => items.iter().for_each(|item| found.extend(device_ids(item))),
        _ => {}
    }
    found
}

/// 2 つのセッションが、ID の振り方を除いて同じ (プロジェクト・履歴・revision・次に配る ID) こと。
///
/// 版 4 までのファイルを上げると、デバイスの ID はほかの ID のあとに配られる。版 5 からの aoto は、トラックのすぐあとに配る。
/// だから「本物と ID まで同じ」は成り立たず、「ID の指すものの対応が同じ」を確かめる。
#[track_caller]
fn assert_same_but_for_ids(migrated: &Session, real: &Session) {
    assert_eq!(
        renumbered(&as_written(migrated)),
        renumbered(&as_written(real)),
        "ID の振り方を除いても、本物と違います"
    );
}

/// [`states`] を、デバイスができる前の形の JSON で。
fn states_before_devices(session: &Session) -> (Vec<Value>, Vec<Value>) {
    let (undo, redo) = super_states(session);
    let old = |states: Vec<Value>| states.into_iter().map(before_devices).collect();
    (old(undo), old(redo))
}

/// 版 3 の形のペイロード: 履歴が、プロジェクトの写しの並び (`undo` / `redo`) になっていて、トラックにデバイスがない。
fn snapshot_payload(session: &Session) -> Value {
    let (undo, redo) = states_before_devices(session);
    let mut payload = before_devices(as_written(session));
    let fields = payload.as_object_mut().expect("object");
    fields.remove("history");
    fields.insert("undo".to_owned(), json!(undo));
    fields.insert("redo".to_owned(), json!(redo));
    payload
}

fn undo_states(session: &Session) -> Vec<Project> {
    states(session).0
}

fn redo_states(session: &Session) -> Vec<Project> {
    states(session).1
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
             crates/aoto-file/tests/fixtures/v{version}-<名前>.aoto として足してください \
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

/// 前の版の見本と、番号しか違わない見本は、何も確かめない: 前のものを読めば、同じところを通る
/// ([`a_version_without_a_new_file_changes_only_the_number`])。
#[test]
fn no_stored_file_repeats_the_one_before() {
    let mut before: BTreeMap<String, Stored> = BTreeMap::new();
    for own in stored() {
        let last = before.insert(own.name.clone(), own.clone());
        assert!(
            last.is_none_or(|last| last.labelled(own.version).text != own.text),
            "{} は、1 つ前の見本と番号しか違いません。足さないでください: いまの版の中身は、\
             aoto-cli/tests/stored_files.rs が、その場で作って比べます",
            own.file()
        );
    }
}

/// 中身の変わった見本のない版では、上げる手順は、番号のほかは何も変えない。
#[test]
fn a_version_without_a_new_file_changes_only_the_number() {
    let real: BTreeSet<String> = stored().iter().map(Stored::file).collect();
    let mut seen = 0;
    for own in every() {
        let next = own.labelled(own.version + 1);
        if own.version >= WHOLE || real.contains(&next.file()) {
            continue;
        }
        let [old, new] = [&own, &next].map(|own| migrate(&own.text).expect("migrate"));
        assert!(old == new, "{} の手順が、中身を変えました", own.file());
        seen += 1;
    }
    assert_eq!(seen, 597);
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
        assert!(session.redo_depth() > 0, "{at}: 見本には Redo 履歴を入れる");

        // 保存し直すと、いまの版になり、開けば同じもの。見本そのものは書き換わらない。
        let saved = temp(&format!("{}-{}", fixture.version, fixture.name));
        aoto_file::save(&saved, &session, aoto_file::Belief::Unchecked).expect("save");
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

/// デバイスがまだなかった最後の版。この版までの見本は、互いに ID まで同じ。
/// 版 5 からの aoto は、トラックを足すときにデバイスの ID も配る (トラックのすぐあとの 5 つ)。
/// 版 4 までのファイルを上げたときは、すでに配った ID を動かさずに、デバイスの ID を `next_id` から足す
/// (`migrations/v4_to_v5.rs`)。だから、版 4 までの見本と版 5 からの見本は、ID の振り方だけが違う。
const LAST_VERSION_BEFORE_DEVICES: u64 = 4;

/// 曲の配置を動かした段が、中身ごと外して置く形だった、最後の版。前の版が書いた段は書き換えないので、動かした段のある見本は、ここを
/// 境に段の形が違う。どの段でも同じ状態を通ることは、`tests/song_moved.rs` が端から端まで比べる。
const LAST_VERSION_MOVING_WHOLE_PLACEMENTS: u64 = 30;

/// 値を変えない書き換え (前と後が同じ) を、段の中に残していた、最後の版 (#329)。前の版が書いた段は書き換えないので、そういう書き換えのある
/// 見本 (音源を選び直さずにサンプルだけを替える) は、ここを境に段の中身が違う。
const LAST_VERSION_KEEPING_IDLE_CHANGES: u64 = 32;

/// ID を、JSON の中で現れた順の番号に振り直す (`next_id` はそのまま)。ID の振り方だけが違う 2 つのセッションは、同じ JSON になる。
fn renumbered(session: &Value) -> Value {
    fn walk(value: &mut Value, seen: &mut BTreeMap<u64, u64>) {
        match value {
            Value::Object(fields) => {
                for (key, field) in fields.iter_mut() {
                    match (key.as_str(), field.as_u64()) {
                        // 履歴のパラメータの変更は、トラックとデバイスを ID で指す。
                        ("id" | "track_id" | "device_id", Some(id)) => {
                            let next = seen.len() as u64 + 1;
                            *field = json!(*seen.entry(id).or_insert(next));
                        }
                        _ => walk(field, seen),
                    }
                }
            }
            Value::Array(items) => items.iter_mut().for_each(|item| walk(item, seen)),
            _ => {}
        }
    }
    let mut session = session.clone();
    walk(&mut session, &mut BTreeMap::new());
    session
}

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
    let moves = |session: &Session| {
        let json = without_revision(session).to_string();
        json.contains("\"song_moved\"")
    };
    let idles = |session: &Session| {
        let json = without_revision(session);
        ["undo", "redo"].iter().any(|side| {
            let steps = json["history"][side].as_array().expect("steps").iter();
            let mut changes = steps.flat_map(|step| step["changes"].as_array().expect("changes"));
            changes.any(|own| own.get("before").is_some() && own["before"] == own["after"])
        })
    };
    let mut names = Vec::new();
    let mut groups = Vec::new();
    for (name, mut versions) in by_name {
        if versions.last().is_some_and(|(.., newest)| moves(newest)) {
            let (old, new) = versions
                .into_iter()
                .partition(|(_, version, _)| *version <= LAST_VERSION_MOVING_WHOLE_PLACEMENTS);
            groups.push(old);
            versions = new;
            names.push(name);
        } else if versions.iter().any(|(.., session)| idles(session)) {
            let (old, new) = versions
                .into_iter()
                .partition(|(_, version, _)| *version <= LAST_VERSION_KEEPING_IDLE_CHANGES);
            groups.push(old);
            versions = new;
            assert!(!versions.iter().any(|(.., session)| idles(session)));
            names.push(name);
        }
        groups.push(versions);
    }
    assert_eq!(
        names,
        ["fades", "sampler", "signatures", "song", "split", "tempos"]
    );
    // 境より前の版のものがない名前 (`split`・`fades`・`signatures`・`tempos`) は、比べる相手がない。
    groups.retain(|versions| !versions.is_empty());
    for versions in &groups {
        // ID まで比べる相手: デバイスより前の版どうし、あとの版どうし。
        let last_like = |version: u64| {
            let before = version <= LAST_VERSION_BEFORE_DEVICES;
            let mut same_era = versions
                .iter()
                .filter(|(_, other, _)| (*other <= LAST_VERSION_BEFORE_DEVICES) == before);
            same_era.next_back().expect("fixture")
        };
        // 2 つの時期の間は、ID の振り方を除いて同じ (プロジェクト・履歴・次に配る ID)。
        let (_, _, newest) = versions.last().expect("fixture");
        for (path, version, session) in versions {
            assert_eq!(
                renumbered(&without_revision(session)),
                renumbered(&without_revision(newest)),
                "{}: 版 {version} から読んだ結果が、いまの版の見本と (ID の振り方を除いても) 違います",
                path.display()
            );
            assert_eq!(session.revision().get() - newest.revision().get(), {
                if *version <= LAST_VERSION_COUNTING_PLAYBACK {
                    LAUNCHES_IN_THE_OLD_SCRIPTS
                } else {
                    0
                }
            });
        }
        for (path, version, session) in versions {
            let (last_path, _, last) = last_like(*version);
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
        let depth = |history: &Value, key: &str| history[key].as_array().expect("history").len();
        let history = &after["history"];
        assert_eq!(depth(history, "undo"), depth(before, "undo") - 1, "{at}");
        assert_eq!(depth(history, "redo"), depth(before, "redo"), "{at}");
        assert_eq!(after["revision"], before["revision"], "{at}");
        // 次に配る ID は、あとの手順 (版 4 → 5) が配ったデバイスの ID のぶんだけ進む。
        let devices = device_ids(after).len() as u64;
        assert!(devices > 0 && devices.is_multiple_of(5), "{at}");
        assert_eq!(
            after["next_id"].as_u64(),
            before["next_id"].as_u64().map(|next| next + devices),
            "{at}"
        );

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
    (project.tempo_at_start(), project.tracks[0].name.clone())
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
            session.redo_depth(),
            session.revision().get()
        ),
        (1, 1, 37)
    );
    assert_eq!(state(session.project()), (174.5, "A".to_owned()));
    let mut walked = Vec::new();
    for command in [Command::Undo, Command::Redo, Command::Redo] {
        session.dispatch(&command).expect("history");
        assert_eq!(session.runtime().playing(), [], "{command:?}");
        walked.push((session.project().tempo_at_start(), session.revision().get()));
    }
    assert_eq!(walked, [(111.0, 38), (174.5, 39), (144.0, 40)]);
    assert_eq!((session.undo_depth(), session.redo_depth()), (2, 0));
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
    assert_eq!(names(&undo_states(&session)), ["A", "B", "A"]);
    assert_eq!(state(session.project()).1, "B");
    assert_eq!(names(&redo_states(&session)), ["B", "A"]);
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
    let names = |history: &[Project]| -> Vec<String> {
        let name = |project: &Project| project.tracks[0].name.clone();
        history.iter().map(name).collect()
    };
    let payload = &migrated["payload"];
    assert_eq!(migrated["version"], CURRENT_VERSION);
    assert_eq!(payload["project"]["tracks"][0]["name"], "B");
    assert_eq!(
        (&payload["revision"], &payload["next_id"]),
        // 次に配る ID は、トラック 1 つのデバイス 5 つぶん進む (版 4 → 5)。
        (&json!(9), &json!(7))
    );
    let session = decode(&file.to_string()).expect("decode");
    assert_eq!(names(&undo_states(&session)), ["A"]);
    assert_eq!(names(&redo_states(&session)), ["C"]);
    assert_eq!(aoto_file::validation::validate(&session), Ok(()));

    // いまの版のファイルは、同じ中身が隣り合っていても、そのまま (前の aoto は、何も変えない編集も履歴に残していた)。
    let value = |text: &str| serde_json::from_str::<Value>(text).expect("json");
    let mut session = Session::demo();
    let start = session.project().tempo_at_start();
    for bpm in [start + 1.0, start] {
        let tempo = Command::TempoSet { bpm };
        session.dispatch(&tempo).expect("tempo");
    }
    let mut written = value(&encode(&session).expect("encode"));
    let steps = &mut written["payload"]["history"]["undo"];
    steps[0]["changes"][0]["after"] = json!(start);
    steps[1]["changes"][0]["before"] = json!(start);
    let text = written.to_string();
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
    // 封筒のない裸の Session は、版 0 と名乗っている。いまの版の形の中身は、版 4 までのファイルではないので断る。
    let bare = serde_json::from_str::<Value>(&text).expect("json")["payload"].to_string();
    let error = decode(&bare).expect_err("bare").to_string();
    assert!(
        error.contains("it does not have the shape of that version"),
        "{error}"
    );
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
        (session.undo_depth(), session.redo_depth()),
        // スクリプトは 14 個の編集と起動 1 つのあと、Undo を 2 回。起動は履歴に残らない (版 2 → 3 の手順が外す)。
        (13, 2)
    );
    let bass = &session.project().tracks[0];
    let value = |param: ParamId| bass.number(param).expect("a number");
    assert_eq!(
        (value(ParamId::GainDb), value(ParamId::DriveDb)),
        (-3.0, 18.0)
    );
    assert_eq!(bass.instrument(), Instrument::Saw);
    assert_eq!(
        (value(ParamId::CutoffHz), value(ParamId::CrushBits)),
        (1000.0, 0.0)
    );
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

    let error = aoto_file::load(&path).expect_err("newer").to_string();
    // CLI のファイルモードが通る入口も同じ。ここで断るので、古い aoto が上書きすることはない。
    assert!(aoto_file::load_or_default(&path).is_err());
    let after = std::fs::read_to_string(&path).expect("read");
    let _ = std::fs::remove_file(&path);
    assert_eq!(after, text);

    let next = CURRENT_VERSION + 1;
    for part in [
        "aoto-format-newer",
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
    let pointer = "/payload/project/tracks/1";
    let mut unknown = current_file();
    unknown.pointer_mut(pointer).expect("track")["pan"] = json!(0.5);
    let error = refusal(&unknown);
    assert!(
        error.contains("unknown field at /project/tracks/1/pan"),
        "{error}"
    );

    let mut missing = current_file();
    let track = missing.pointer_mut(pointer).expect("track");
    let filter = track.pointer_mut("/devices/3").expect("filter");
    filter.as_object_mut().expect("object").remove("cutoff_hz");
    let error = refusal(&missing);
    assert!(error.contains("missing field `cutoff_hz`"), "{error}");
    // デバイスの並びそのもの、バイパス、種類がなくても断る (既定値で補わない)。
    for (inside, field) in [
        ("", "devices"),
        ("/devices/3", "bypassed"),
        ("/devices/3", "kind"),
    ] {
        let mut missing = current_file();
        let holder = missing
            .pointer_mut(&format!("{pointer}{inside}"))
            .expect("holder");
        holder.as_object_mut().expect("object").remove(field);
        let error = refusal(&missing);
        assert!(
            error.contains("missing field") && error.contains(field),
            "{field}: {error}"
        );
    }
    // デバイスの中の知らない項目、ほかの種類のデバイスの項目も断る。
    for (field, value) in [("mix", json!(0.5)), ("gain_db", json!(0.0))] {
        let mut unknown = current_file();
        unknown.pointer_mut(pointer).expect("track")["devices"][3][field] = value;
        let error = refusal(&unknown);
        assert!(
            error.contains(&format!(
                "unknown field at /project/tracks/1/devices/3/{field}"
            )),
            "{error}"
        );
    }

    // 履歴の中の変更も同じ。
    let change = "/payload/history/undo/0/changes/0";
    let mut unknown_change = current_file();
    unknown_change.pointer_mut(change).expect("change")["because"] = json!("?");
    let error = refusal(&unknown_change);
    assert!(
        error.contains("unknown field at /history/undo/0/changes/0/because"),
        "{error}"
    );
    let mut missing_change = current_file();
    let fields = missing_change.pointer_mut(change).expect("change");
    fields.as_object_mut().expect("object").remove("before");
    assert!(refusal(&missing_change).contains("not an aoto project"));
    // 版 3 までの `undo` / `redo` は、いまの版にはない項目。
    let mut old_history = current_file();
    old_history["payload"]["undo"] = json!([]);
    let error = refusal(&old_history);
    assert!(error.contains("unknown field at /undo"), "{error}");

    // 版 0 のファイルで足りないのは、項目がまだなかった頃のファイルだから。手順が補う。
    let session = decode(&current_file().to_string()).expect("current");
    let mut legacy = snapshot_payload(&session);
    let track = legacy.pointer_mut("/undo/0/tracks/1").expect("track");
    track.as_object_mut().expect("object").remove("cutoff_hz");
    let session = decode(&legacy.to_string()).expect("version 0");
    let track = &undo_states(&session)[0].tracks[1];
    assert_eq!(track.number(ParamId::CutoffHz), Some(1000.0));
    // 知らない項目は、版 0 でも断る。
    legacy.pointer_mut("/undo/0/tracks/1").expect("track")["pan"] = json!(0.5);
    let error = refusal(&legacy);
    assert!(
        error.contains("unknown field at") && error.contains("/pan"),
        "{error}"
    );
}

/// `value` の中の、文字列とオブジェクトの場所 (JSON pointer) を、番号を除いて同じ場所の、同じ文字列 (同じ種類のオブジェクト) ごとに 1 つ。
fn spelled(value: &Value, at: &str, shape: &str, found: &mut BTreeMap<(String, String), String>) {
    let mut found_here = |what: &str| {
        let key = (shape.to_owned(), what.to_owned());
        found.entry(key).or_insert_with(|| at.to_owned());
    };
    match value {
        Value::String(text) => found_here(text),
        Value::Object(fields) => {
            let kind = fields.get("type").and_then(Value::as_str);
            found_here(&format!("object {}", kind.unwrap_or_default()));
            for (key, value) in fields {
                let shape = format!("{shape}/{key}");
                spelled(value, &format!("{at}/{key}"), &shape, found);
            }
        }
        Value::Array(values) => {
            for (index, value) in values.iter().enumerate() {
                spelled(value, &format!("{at}/{index}"), shape, found);
            }
        }
        Value::Null | Value::Bool(_) | Value::Number(_) => {}
    }
}

/// `value` の、別の書き方: 名前は、その名前だけを持つオブジェクト。オブジェクトは、値の並び。
fn respelled(value: &Value) -> Value {
    match value {
        Value::Object(fields) => fields.values().cloned().collect(),
        name => json!({ name.as_str().expect("a string"): null }),
    }
}

fn assert_refused_when_respelled(file: &Value, at: &str) {
    let mut other = file.clone();
    let place = other.pointer_mut(at).expect("place");
    *place = respelled(place);
    let opened = decode(&other.to_string());
    assert!(
        opened.is_err(),
        "{at}: {}",
        file.pointer(at).expect("place")
    );
}

/// ファイルの中の名前 (列挙のどの値も) とオブジェクトの書き方は、1 つだけ。型が同じ値として読む別の書き方は、どこにあっても
/// (履歴の中でも) 断る。
#[test]
fn a_name_has_one_spelling_wherever_it_is() {
    let mut found = BTreeMap::new();
    // 名前ごとの、いちばん新しい見本を、いまの版に上げたもの。
    let all = fixtures().into_iter();
    let newest: BTreeMap<_, _> = all.map(|own| (own.name, own.text)).collect();
    for text in newest.into_values() {
        let text = migrate(&text).expect("migrate");
        let file: Value = serde_json::from_str(&text).expect("json");
        assert!(decode(&text).is_ok());
        let mut here = BTreeMap::new();
        spelled(&file["payload"], "/payload", "", &mut here);
        for (key, at) in here {
            found.entry(key).or_insert_with(|| {
                assert_refused_when_respelled(&file, &at);
                at
            });
        }
    }
    // 見本が、種類を持つどの項目も通っていること (いまのプロジェクトと、履歴の両方で)。
    let covers = |part: &str, field: &str| {
        let end = format!("/{field}");
        found
            .keys()
            .any(|(shape, _)| shape.starts_with(part) && shape.ends_with(&end))
    };
    for (part, fields) in [
        (
            "/project",
            &["role", "kind", "instrument", "quantize", "mode"][..],
        ),
        ("/history", &["role", "kind", "type", "param"][..]),
    ] {
        for field in fields {
            assert!(covers(part, field), "{part} {field}: {:?}", found.keys());
        }
    }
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

/// プロジェクトの中のすべての ID (シーン、トラック、デバイス、クリップ、ノート)。
fn ids(project: &Project) -> Vec<u64> {
    let mut all: Vec<u64> = project.scenes.iter().map(|scene| scene.id.get()).collect();
    for track in &project.tracks {
        all.push(track.id.get());
        all.extend(track.devices.iter().map(|device| device.id.get()));
        for clip in track.clips.iter().flatten() {
            all.push(clip.id.get());
            all.extend(clip.notes().iter().map(|note| note.id.get()));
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
    // そのあとに、トラック 3 つのデバイス 15 個の ID が続く (版 4 → 5)。
    let payload: Value = serde_json::from_str(&migrate(&old.text).expect("migrate")).expect("json");
    assert_eq!(payload["payload"]["revision"], 37);
    assert_eq!(payload["payload"]["next_id"], 32);
    assert_eq!(
        device_ids(&payload).into_iter().collect::<Vec<_>>(),
        (17..32).collect::<Vec<_>>()
    );

    // いまは 3 トラック。Redo の先 (track-remove 3 のあと) は 2 トラックで、残った 2 つは同じ ID のまま。
    let now: Vec<_> = session.project().tracks.iter().map(|t| t.id).collect();
    let removed: Vec<_> = redo_states(&session)[0]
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
    assert_eq!(session.project().scenes[0].id.get(), 32);
}

#[test]
fn a_bare_session_that_already_has_ids_keeps_them() {
    // 封筒のない JSON は版 0 として、すべての手順を通る。すでに ID を持つもの (版 2 から 4 の形の中身) には、振り直さない。
    for fixture in fixtures().iter().filter(|f| (2..=4).contains(&f.version)) {
        let file: Value = serde_json::from_str(&fixture.text).expect("json");
        let bare = file["payload"].to_string();
        let name = fixture.path.display();
        let session = decode(&bare).unwrap_or_else(|error| panic!("{name}: {error}"));
        assert_eq!(session, decode(&fixture.text).expect("decode"), "{name}");
    }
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
    let mut payload = snapshot_payload(session);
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
    ids(undo_states(session).last().expect("history"))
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
    // ID の指すものの対応まで、本物と同じ。
    assert_same_but_for_ids(&migrated, &real);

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
        .notes();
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
    assert_same_but_for_ids(&migrated, &real);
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
            ("Same".to_owned(), 7),
            ("Other".to_owned(), 13),
            ("Same".to_owned(), 19)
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
        clip.notes().iter().map(|n| (n.pitch, n.id.get())).collect()
    };
    assert_eq!(notes(&real), [(60, 10), (72, 11)]);
    let before = ids_before(&migrated);
    for (pitch, id) in notes(&migrated) {
        assert_eq!(before.contains(&id), pitch == 72, "pitch {pitch} (id {id})");
    }

    // 中身が違えば、どれが残ったかは決まる。ID の指すものの対応まで、本物と同じ。
    let (real, migrated) = real_and_migrated(&[
        json!({"type": "track_add", "name": "A"}),
        json!({"type": "track_add", "name": "B"}),
        json!({"type": "track_add", "name": "C"}),
        json!({"type": "track_remove", "track": 2}),
        json!({"type": "track_remove", "track": 1}),
    ]);
    assert_same_but_for_ids(&migrated, &real);
}

/// 版 3 のファイルにする: 履歴を、プロジェクトの写しの並びに書き直す。
fn version_3(payload: &Value) -> String {
    json!({"format": FORMAT, "version": 3, "payload": payload}).to_string()
}

// 監査 (#15) の「snapshot Undo」: 版 3 までのファイルは、履歴の段ごとにプロジェクトを丸ごと持っていた。
#[test]
fn a_version_3_file_keeps_its_history_on_both_sides_of_the_cursor_as_changes() {
    for fixture in fixtures() {
        if fixture.version != 3 {
            continue;
        }
        let at = fixture.path.display();
        let before: Value = serde_json::from_str(&fixture.text).expect("json");
        let before = &before["payload"];
        let session = decode(&fixture.text).expect("decode");
        // Undo / Redo でたどる状態は、版 3 のファイルに入っていた写しと同じ (デバイスを、トラックの項目に戻して比べる)。
        let (undo, redo) = states_before_devices(&session);
        assert_eq!(json!(undo), before["undo"], "{at}");
        assert_eq!(json!(redo), before["redo"], "{at}");
        assert!(!undo.is_empty() && !redo.is_empty(), "{at}");
        assert_eq!(
            before_devices(as_written(session.project())),
            before["project"],
            "{at}"
        );
        assert_eq!(json!(session.revision()), before["revision"], "{at}");
        // 写しはもう入っていない: 履歴は、元の写しの並びより小さい。
        let migrated = migrate(&fixture.text).expect("migrate");
        assert!(!migrated.contains(r#""undo":[{"tempo""#), "{at}");
        // 位置は、古い順に 0 から。いまの位置は Undo の段の数。
        let after: Value = serde_json::from_str(&migrated).expect("json");
        let history = &after["payload"]["history"];
        let copies = before["undo"].to_string().len() + before["redo"].to_string().len();
        assert!(history.to_string().len() < copies, "{at}");
        assert_eq!(history["base"], 0, "{at}");
        assert_eq!(history["undo"][0]["position"], 1, "{at}");
        assert_eq!(
            history["next_position"],
            undo.len() + redo.len() + 1,
            "{at}"
        );
    }
}

/// シーン 1 つ、トラック 2 つ (それぞれクリップとノートを持つ) のプロジェクト。ID は 1 から 9。
fn two_tracks() -> Value {
    let note = |id: u64, start: f64| json!({"id": id, "pitch": 60, "start": start, "length": 0.5, "velocity": 100});
    let track = |id: u64, name: &str, clip: Value| {
        json!({
            "id": id, "name": name, "gain_db": 0.0, "drive_db": 0.0, "instrument": "saw",
            "distortion": "fold", "crush_bits": 0, "crush_rate_hz": 0.0, "filter": "off",
            "cutoff_hz": 1000.0, "resonance": 0.0, "clips": [clip],
        })
    };
    let clip =
        |id: u64, notes: Value| json!({"id": id, "name": "c", "length_beats": 4.0, "notes": notes});
    json!({
        "tempo": 120.0,
        "scenes": [{"id": 1, "name": "S"}],
        "tracks": [
            track(2, "A", clip(4, json!([note(5, 0.0), note(6, 1.0), note(7, 2.0)]))),
            track(3, "B", clip(8, json!([note(9, 0.0)]))),
        ],
    })
}

/// 状態の並び (古い順) と、いまの状態の位置から、版 3 のファイルを作って読む。
fn open_version_3(states: &[Value], current: usize) -> Result<Session, String> {
    let redo: Vec<&Value> = states[current + 1..].iter().rev().collect();
    let file = version_3(&json!({
        "project": states[current],
        "undo": states[..current],
        "redo": redo,
        "revision": 20,
        "next_id": 40,
    }));
    let session = decode(&file).map_err(|error| error.to_string())?;
    aoto_file::validation::validate(&session).map_err(|error| error.to_string())?;
    Ok(session)
}

/// レビュー (#82) の P1: 版 3 の写しのうち、隣と違わない部分は、版 4 の変更に現れない。そこにだけある知らない項目は、
/// 項目の過不足の検査に届かずに黙って消えていた (`future` を持つファイルが開けて、保存すると `future` がなくなる)。
#[test]
fn a_field_that_version_3_does_not_have_is_refused_in_every_snapshot_before_it_can_be_dropped() {
    let base = two_tracks();
    let mut faster = base.clone();
    faster["tempo"] = json!(140.0);
    let mut slower = base.clone();
    slower["tempo"] = json!(90.0);
    let clean = [slower, base, faster];
    open_version_3(&clean, 1).expect("知らない項目がなければ開ける");
    // (状態の番号, その状態の中の場所, ファイルの中の場所)。状態 0 が undo、1 がいまの project、2 が redo。
    let places = [
        (0, "/tracks/0/clips/0", "/undo/0/tracks/0/clips/0/future"),
        (0, "", "/undo/0/future"),
        (0, "/scenes/0", "/undo/0/scenes/0/future"),
        (0, "/tracks/1", "/undo/0/tracks/1/future"),
        (
            0,
            "/tracks/0/clips/0/notes/2",
            "/undo/0/tracks/0/clips/0/notes/2/future",
        ),
        (2, "/tracks/0/clips/0", "/redo/0/tracks/0/clips/0/future"),
        (
            2,
            "/tracks/1/clips/0/notes/0",
            "/redo/0/tracks/1/clips/0/notes/0/future",
        ),
        (1, "/tracks/0/clips/0", "/project/tracks/0/clips/0/future"),
        (1, "", "/project/future"),
    ];
    for (state, inside, reported) in places {
        let mut states = clean.clone();
        states[state].pointer_mut(inside).expect("pointer")["future"] = json!(123);
        let error = open_version_3(&states, 1).expect_err("知らない項目を持つ写し");
        assert!(
            error.contains(&format!("unknown field at {reported}:")),
            "{reported}: {error}"
        );
    }
}

/// レビュー (#82) の P1: 写しの違いを値で比べると、-0.0 と 0.0 の違いが変更にならず、Undo で戻った状態が
/// 元の写しと符号だけ違っていた。
#[test]
fn a_version_3_snapshot_that_differs_only_in_the_sign_of_zero_comes_back_with_its_sign() {
    let base = two_tracks();
    let mut minus = base.clone();
    minus["tracks"][0]["gain_db"] = json!(-0.0);
    minus["tracks"][0]["clips"][0]["notes"][0]["start"] = json!(-0.0);
    let mut session = open_version_3(&[minus.clone(), base.clone()], 1).expect("open");
    // デバイスを、トラックの項目に戻して、書いたときの文字で比べる (-0.0 と 0.0 は別の文字)。
    let text = |session: &Session| before_devices(as_written(session.project())).to_string();
    let as_saved = |state: &Value| state.to_string();
    assert_eq!(text(&session), as_saved(&base));
    session.dispatch(&Command::Undo).expect("undo");
    assert_eq!(
        text(&session),
        as_saved(&minus),
        "Undo で、写しと同じバイトに戻る"
    );
    assert!(text(&session).contains(r#""gain_db":-0.0"#));
    assert!(text(&session).contains(r#""start":-0.0"#));
    session.dispatch(&Command::Redo).expect("redo");
    assert_eq!(text(&session), as_saved(&base));
}

/// レビュー (#82) の P1: 版 4 でも、いまのプロジェクトと履歴が符号だけ食い違うファイルは開かない
/// (開くと、Undo → Redo で保存したものと違うバイトになるのに「変更なし」のまま)。
#[test]
fn a_current_project_that_differs_from_its_history_only_in_the_sign_of_zero_is_refused() {
    let mut session = Session::default();
    session
        .dispatch(&Command::TrackAdd {
            name: "T".to_owned(),
        })
        .expect("track");
    let mut file: Value = serde_json::from_str(&encode(&session).expect("encode")).expect("json");
    let added = &file["payload"]["history"]["undo"][0]["changes"][0];
    assert_eq!(
        added["value"]["devices"][4]["gain_db"],
        json!(0.0),
        "{added}"
    );
    file["payload"]["project"]["tracks"][0]["devices"][4]["gain_db"] = json!(-0.0);
    let session = decode(&file.to_string()).expect("形は正しい");
    let error = aoto_file::validation::validate(&session).expect_err("符号が合わない");
    assert!(
        error.to_string().contains("undo history entry 1"),
        "{error}"
    );
}

/// コマンドでは起きない違い (手で書き換えたファイル) も、変更にできるかぎり変更にして読む。
#[test]
fn version_3_neighbours_that_no_command_produces_still_become_changes() {
    let base = two_tracks();
    let edit = |edits: &[(&str, Value)]| {
        let mut state = base.clone();
        for (pointer, value) in edits {
            *state.pointer_mut(pointer).expect("pointer") = value.clone();
        }
        state
    };
    let note = |id: u64, start: f64| json!({"id": id, "pitch": 60, "start": start, "length": 0.5, "velocity": 100});
    let swapped_tracks = json!([base["tracks"][1], base["tracks"][0]]);
    let cases: Vec<(&str, Value)> = vec![
        // いくつもの値が 1 度に変わる。
        (
            "several",
            edit(&[
                ("/tempo", json!(90.0)),
                ("/tracks/0/gain_db", json!(-6.0)),
                ("/tracks/1/name", json!("Z")),
                ("/tracks/0/clips/0/notes/1/pitch", json!(72)),
            ]),
        ),
        // ノートが消え、足され、動き、クリップが縮む。
        (
            "notes",
            edit(&[
                ("/tracks/0/clips/0/length_beats", json!(2.0)),
                (
                    "/tracks/0/clips/0/notes",
                    json!([note(5, 1.5), note(20, 0.25), note(6, 1.0), note(21, 0.0)]),
                ),
            ]),
        ),
        // クリップが伸びて、伸びたところへノートが動く。
        (
            "grow",
            edit(&[
                ("/tracks/0/clips/0/length_beats", json!(16.0)),
                ("/tracks/0/clips/0/notes/2/start", json!(12.0)),
            ]),
        ),
        // ノートの並び順が変わる (スロットの入れ替えになる)。
        (
            "note-order",
            edit(&[(
                "/tracks/0/clips/0/notes",
                json!([note(7, 2.0), note(5, 0.0), note(6, 1.0)]),
            )]),
        ),
        // クリップの名前が変わる。
        (
            "clip-name",
            edit(&[("/tracks/1/clips/0/name", json!("renamed"))]),
        ),
        // トラックの並び順が変わる (トラックとシーンを丸ごと入れ替える)。
        ("track-order", edit(&[("/tracks", swapped_tracks)])),
        // シーンの名前が変わる。
        ("scene-name", edit(&[("/scenes/0/name", json!("T"))])),
        // クリップの入ったシーンが消える。
        (
            "scene-gone",
            edit(&[
                ("/scenes", json!([])),
                ("/tracks/0/clips", json!([])),
                ("/tracks/1/clips", json!([])),
            ]),
        ),
        // シーンが先頭に足され、トラックが先頭に足される。
        (
            "in-front",
            edit(&[
                (
                    "/scenes",
                    json!([{"id": 30, "name": "First"}, {"id": 1, "name": "S"}]),
                ),
                (
                    "/tracks/0/clips",
                    json!([null, base["tracks"][0]["clips"][0]]),
                ),
                (
                    "/tracks/1/clips",
                    json!([null, base["tracks"][1]["clips"][0]]),
                ),
            ]),
        ),
    ];
    for (name, other) in cases {
        // 前から後ろへ、後ろから前へ。どちらの向きの違いも、取り消せて、やり直せる。
        for states in [[base.clone(), other.clone()], [other.clone(), base.clone()]] {
            for current in 0..states.len() {
                let session = open_version_3(&states, current)
                    .unwrap_or_else(|error| panic!("{name} / {current}: {error}"));
                let (undo, redo) = states_before_devices(&session);
                let mut walked = undo;
                walked.push(before_devices(as_written(session.project())));
                walked.extend(redo.into_iter().rev());
                assert_eq!(walked, states, "{name} / {current}");
            }
        }
    }
    // 消えた ID が戻ってくる並びは、変更にはなるが、検査が断る (版 3 の検査と同じ)。
    let gone = edit(&[("/tracks/0/clips/0/notes", json!([]))]);
    let error = open_version_3(&[base.clone(), gone, base.clone()], 2).expect_err("an id is back");
    assert!(
        error.contains("undo history entry 2:")
            && error.contains("was removed earlier in the history"),
        "{error}"
    );
    // 値がおかしい写しは、段の番号つきで断る。
    let loud = edit(&[("/tracks/0/gain_db", json!(99.0))]);
    let error = open_version_3(&[loud, base.clone()], 1).expect_err("out of range");
    assert!(
        error.contains("undo history entry 1:") && error.contains("gain must be"),
        "{error}"
    );
    // 形が合わない履歴は、触らずに残り、いまの版にない項目として断られる。
    let error = decode(&version_3(&json!({
        "project": base, "undo": [7], "redo": [], "revision": 1, "next_id": 40,
    })))
    .expect_err("not a project");
    assert!(error.to_string().contains("not an aoto project"), "{error}");
}

/// 書いて読み直した JSON。`json!` は f32 を f64 に広げた数にする (432.1 が 432.1000061035156 になる) ので、
/// ファイルから読んだ JSON と比べるときは、こちらを使う。
fn as_written<T: serde::Serialize>(value: &T) -> Value {
    serde_json::from_str(&serde_json::to_string(value).expect("serialize")).expect("json")
}

/// [`states`] を JSON で (比べる相手が JSON のとき)。
fn super_states(session: &Session) -> (Vec<Value>, Vec<Value>) {
    let (undo, redo) = states(session);
    let json = |projects: Vec<Project>| projects.iter().map(as_written).collect();
    (json(undo), json(redo))
}

/// 版 12 のファイルの音源のデバイスにないパラメータは、どれも、古い版の形にするテストが除く。足したばかりのものも。
#[test]
fn tests_of_old_versions_leave_out_every_parameter_that_their_instruments_did_not_have() {
    let old = fixture("v12-early.aoto");
    let file: Value = serde_json::from_str(&old).expect("json");
    let devices = file["payload"]["project"]["tracks"][0]["devices"].as_array();
    let instrument = devices
        .into_iter()
        .flatten()
        .find(|device| device["kind"] == "instrument")
        .expect("an instrument");
    let session = Session::demo();
    let track = &session.project().tracks[0];
    let own = track
        .devices
        .iter()
        .find(|own| own.kind() == DeviceKind::Instrument);
    for param in DeviceKind::Instrument.params() {
        let command = Command::DeviceSetParam {
            track: track.id.into(),
            device: own.expect("an instrument").id.into(),
            param: *param,
            value: track.param(*param).expect("a value"),
        };
        assert_eq!(
            aoto_core::strategies::needs_a_newer_instrument(&command),
            instrument.get(param.name()).is_none(),
            "{}",
            param.name()
        );
    }
}

proptest::proptest! {
    #![proptest_config(aoto_cases::usual(256))]

    /// どのコマンドで作ったプロジェクトでも (どの列挙のどの値も、strategies が作る)、別の書き方は断る。
    #[test]
    fn any_project_refuses_another_spelling(
        commands in proptest::collection::vec(aoto_core::strategies::any_command(), 0..40),
        picks in proptest::collection::vec(proptest::prelude::any::<proptest::sample::Index>(), 6),
    ) {
        let mut session = Session::demo();
        for command in &commands {
            let _ = session.dispatch(command);
        }
        let text = encode(&session).expect("encode");
        proptest::prop_assert!(decode(&text).is_ok());
        let file: Value = serde_json::from_str(&text).expect("json");
        let mut found = BTreeMap::new();
        spelled(&file["payload"], "/payload", "", &mut found);
        let places: Vec<_> = found.values().collect();
        for pick in picks {
            assert_refused_when_respelled(&file, pick.get(&places));
        }
    }

    /// ランダムなコマンド列の履歴を版 3 の形 (写しの並び) にして読むと、同じ状態を同じ順にたどれる。
    /// 途中の写しを抜いて、隣どうしがコマンドいくつかぶん違っていても同じ。
    #[test]
    fn a_version_3_history_of_any_commands_walks_the_same_states_after_the_migration(
        commands in proptest::collection::vec(aoto_core::strategies::any_command(), 0..40),
        dropped in proptest::collection::vec(proptest::bool::weighted(0.3), 40),
    ) {
        // 版 3 のトラックは、決まった 5 つのデバイスぶんの項目しか持てない。チェーンの並びとミキサーを変えるコマンドと、
        // 音声ファイルのコマンド (版 9 から) は使わない。
        // クリップを別のトラックへ移す編集も、その版にはなかった。
        let reshapes = |command: &Command| aoto_core::strategies::needs_pads(command) || aoto_core::strategies::needs_a_newer_instrument(command) || aoto_core::strategies::needs_audio_clips(command) || aoto_core::strategies::needs_envelopes(command) || aoto_core::strategies::needs_lfos(command) || aoto_core::strategies::needs_racks(command) || aoto_core::strategies::needs_the_song(command) || aoto_core::strategies::needs_warp(command) || matches!(
            command,
            Command::ReturnAdd { .. }
                | Command::GroupAdd { .. }
                | Command::TrackSetOutput { .. }
                | Command::SendSet { .. }
                | Command::SendSetPre { .. }
                | Command::SendRemove { .. }
                | Command::DeviceInsert { .. }
                | Command::DeviceRemove { .. }
                | Command::DeviceMove { .. }
                | Command::DeviceSetBypass { .. }
                // トランスポートの設定は、版 7 から。
                | Command::TimeSignatureSet { .. }
                // 途中の拍子の変化は、版 49 から。
                | Command::SignatureChangeSet { .. }
                | Command::SignatureChangeRemove { .. }
                | Command::SignatureChangeMove { .. }
                // 途中のテンポの変化は、版 51 から。
                | Command::TempoChangeSet { .. }
                | Command::TempoChangeRemove { .. }
                | Command::TempoChangeMove { .. }
                | Command::LoopSet { .. }
                | Command::LoopSetEnabled { .. }
                | Command::PunchSet { .. }
                | Command::PunchSetEnabled { .. }
                | Command::MetronomeSetEnabled { .. }
                | Command::MetronomeSetLevel { .. }
                | Command::CountInSet { .. }
                | Command::LaunchSetQuantize { .. }
                | Command::LaunchSetEmptySlots { .. }
                | Command::ClipSetLaunchMode { .. }
                | Command::ClipSetLaunchQuantize { .. }
                | Command::ClipSetFollow { .. }
                | Command::ClipClearFollow { .. }
                | Command::ClipMove { .. }
                | Command::TrackSetMix { .. }
                | Command::TrackSetMute { .. }
                | Command::TrackSetSolo { .. }
                | Command::TrackSetArm { .. }
                | Command::TrackSetMonitor { .. }
                | Command::TrackSetOff { .. }
                | Command::MasterSetVolume { .. }
                | Command::AssetAdd { .. }
                | Command::AssetRemove { .. }
                | Command::AssetReplace { .. }
                // MIDI の割り当ては、版 16 から。
                | Command::MappingAdd { .. }
                | Command::MappingSetSource { .. }
                | Command::MappingSetRange { .. }
                | Command::MappingRemove { .. }
                // シーンのフォローアクションは、版 38 から。
                | Command::SceneSetFollow { .. }
                | Command::SceneClearFollow { .. }
        );
        let mut session = Session::demo();
        for command in commands.iter().filter(|command| !reshapes(command)) {
            let _ = session.dispatch(command);
        }
        let mut payload = snapshot_payload(&session);
        for key in ["undo", "redo"] {
            let mut drop = dropped.iter().cycle();
            let history = payload[key].as_array_mut().expect("history");
            history.retain(|_| !*drop.next().expect("cycle"));
        }
        let migrated = decode(&version_3(&payload)).expect("decode");
        proptest::prop_assert_eq!(aoto_file::validation::validate(&migrated), Ok(()));
        // 書いたときの文字まで同じ (-0.0 と 0.0 を区別する)。
        let (undo, redo) = states_before_devices(&migrated);
        // 文字にして比べる (0 の符号まで見る)。
        let same = |walked: Vec<Value>, key: &str| {
            let (walked, saved) = (json!(walked).to_string(), payload[key].to_string());
            walked == saved
        };
        proptest::prop_assert!(same(undo, "undo"), "Undo でたどる状態が違います");
        proptest::prop_assert!(same(redo, "redo"), "Redo でたどる状態が違います");
        proptest::prop_assert_eq!(
            before_devices(as_written(migrated.project())).to_string(),
            payload["project"].to_string()
        );
        // デバイスより前からある ID (シーン・トラック・クリップ・ノート) は動かない。
        let kept = |project: &Project| -> Vec<u64> {
            let devices = device_ids(&json!(project));
            ids(project).into_iter().filter(|id| !devices.contains(id)).collect()
        };
        proptest::prop_assert_eq!(kept(migrated.project()), kept(session.project()));
        proptest::prop_assert_eq!(migrated.revision(), session.revision());
        // 上げた結果は、何度やっても同じで、保存し直しても同じ。
        let text = encode(&migrated).expect("encode");
        proptest::prop_assert_eq!(&decode(&text).expect("again"), &migrated);
    }
}
