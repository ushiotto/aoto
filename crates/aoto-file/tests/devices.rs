//! デバイスチェーンとパラメータが、ファイルを通っても変わらないこと。
//!
//! - どのパラメータも、設定 → Undo → Redo → 保存 → 開く、で同じバイトに戻る。パラメータの一覧 (`ParamId::all`) を回すので、
//!   パラメータを足したら、ここは何も書かなくても検査する。
//! - 版 4 のファイル (トラックが音作りの項目を持っていた) は、エンジンが加工していた順のチェーンになる。
//!   履歴の `track_settings` は、違っていた項目ごとの変更になる。版 4 にない項目は、断る。
//!
//! 版 4 の見本を上げた音が前と 1 ビットも違わないことは、`aoto-harness/tests/legacy_audio.rs` が確かめる。

#![cfg(test)]

use aoto_core::{Command, DeviceKind, DeviceSettings, ParamId, ParamValue, Range, Session};
use aoto_file::format::{decode, encode, migrate};
use aoto_file::CURRENT_VERSION;
use serde_json::{json, Value};

/// `param` の、既定値でも `avoid` でもない値を 2 つ。
fn two_other_values(param: ParamId, avoid: ParamValue) -> [ParamValue; 2] {
    let descriptor = param.descriptor();
    let candidates: Vec<ParamValue> = match descriptor.range {
        Range::Number {
            min, max, integer, ..
        } => {
            let step = if integer { 1.0 } else { (max - min) / 7.0 };
            [min, min + step, max - step, max]
                .into_iter()
                .map(ParamValue::Number)
                .collect()
        }
        Range::Choice { choices } => choices.iter().chain(choices).copied().collect(),
    };
    let mut others = candidates
        .into_iter()
        .filter(|value| *value != descriptor.default && *value != avoid);
    let first = others.next().expect("a value");
    [first, others.find(|value| *value != first).unwrap_or(first)]
}

/// ファイルの中身から、revision (Undo / Redo でも進む、変更の通し番号) を除いたもの。
fn but_for_revision(text: &str) -> String {
    let mut file: Value = serde_json::from_str(text).expect("json");
    let payload = file["payload"].as_object_mut().expect("payload");
    assert!(payload.remove("revision").is_some());
    file.to_string()
}

#[test]
fn every_parameter_survives_set_undo_redo_save_and_open_byte_for_byte() {
    let mut checked = 0;
    // ドラムのパッドだけの値は、`pads.rs` の見本と、`format.rs` の性質テストが見る。
    let of_devices = |param: &ParamId| param.descriptor().pads != aoto_core::PadUse::Only;
    for param in ParamId::all().filter(of_devices) {
        let mut session = Session::demo();
        if !aoto_core::LEGACY_CHAIN.contains(&param.device()) {
            session
                .dispatch(&Command::DeviceInsert {
                    track: 2.into(),
                    position: match param.device().part() {
                        aoto_core::ChainPart::Notes => 1,
                        _ => 3,
                    },
                    kind: param.device(),
                    chain: None,
                })
                .expect("insert");
        }
        // 2 番めのトラックの、そのパラメータを持つデバイス。
        let (index, device) = session.project().tracks[1]
            .devices
            .iter()
            .enumerate()
            .find(|(_, device)| device.kind() == param.device())
            .map(|(index, device)| (index, *device))
            .expect("the track holds the device");
        let before = device.settings.get(param).expect("its own parameter");
        let [value, next] = two_other_values(param, before);
        let set = |value| Command::DeviceSetParam {
            track: 2.into(),
            device: format!("id:{}", json!(device.id)).parse().expect("id"),
            param,
            value,
        };
        let stored = |session: &Session| {
            session.project().tracks[1].devices[index]
                .settings
                .get(param)
        };

        session.dispatch(&set(value)).expect("set");
        let after_set = encode(&session).expect("encode");
        session.dispatch(&Command::Undo).expect("undo");
        assert_eq!(stored(&session), Some(before), "{param}: Undo");
        session.dispatch(&Command::Redo).expect("redo");
        assert_eq!(stored(&session), Some(value), "{param}: Redo");
        // Undo → Redo のあとは、設定した直後と同じ (revision だけは、Undo と Redo のぶん進んでいる)。
        let saved = encode(&session).expect("encode");
        assert_eq!(
            but_for_revision(&saved),
            but_for_revision(&after_set),
            "{param}"
        );

        // 保存して開く (ファイルを通す)。
        let path = std::env::temp_dir().join(format!(
            "aoto-param-{}-{}.aoto",
            param.name(),
            std::process::id()
        ));
        aoto_file::save(&path, &session, aoto_file::Belief::Unchecked).expect("save");
        let text = std::fs::read_to_string(&path).expect("read");
        let opened = aoto_file::load(&path);
        let _ = std::fs::remove_file(&path);
        let mut opened = opened.unwrap_or_else(|error| panic!("{param}: {error}"));
        assert_eq!(text, saved, "{param}: 保存したバイト");
        assert_eq!(opened, session, "{param}");
        assert_eq!(
            encode(&opened).expect("encode"),
            saved,
            "{param}: 開いて保存し直したバイト"
        );
        assert!(
            text.contains(r#""type":"param""#) && text.contains(param.name()),
            "{param}: 履歴に、パラメータの変更として入っていない"
        );

        // 開いたあとも、同じ履歴をたどる: Undo で前の値、Redo であとの値、続けて編集できる。
        opened.dispatch(&Command::Undo).expect("undo");
        assert_eq!(stored(&opened), Some(before), "{param}: 開いたあとの Undo");
        opened.dispatch(&Command::Redo).expect("redo");
        let again = encode(&opened).expect("encode");
        assert_eq!(
            but_for_revision(&again),
            but_for_revision(&saved),
            "{param}"
        );
        opened.dispatch(&set(next)).expect("set again");
        assert_eq!(stored(&opened), Some(next));
        assert_eq!(
            decode(&encode(&opened).expect("encode")).expect("decode"),
            opened
        );
        checked += 1;
    }
    assert_eq!(checked, ParamId::all().filter(of_devices).count());
    assert!(checked >= 35);
}

/// 版 4 のトラックの設定値 (名前と、音作りの 9 項目)。
fn v4_settings(name: &str, gain_db: f64, drive_db: f64) -> Value {
    json!({
        "name": name,
        "gain_db": gain_db,
        "drive_db": drive_db,
        "instrument": "kick",
        "distortion": "clip",
        "crush_bits": 6,
        "crush_rate_hz": 8000.5,
        "filter": "bandpass",
        "cutoff_hz": 432.1,
        "resonance": 0.3,
    })
}

fn v4_track(id: u64, settings: &Value) -> Value {
    let mut track = settings.clone();
    track["id"] = json!(id);
    track["clips"] = json!([]);
    track
}

/// 版 4 のファイル: トラック 1 つ。履歴は、トラックを足す → 名前と音量を変える → 何も変えない設定、Redo に歪みの変更。
fn v4_file() -> Value {
    let start = v4_settings("Bass", 0.0, 0.0);
    let now = v4_settings("Sub", -3.5, 0.0);
    let later = v4_settings("Sub", -3.5, 12.0);
    let settings = |before: &Value, after: &Value| json!({"type": "track_settings", "track": 1, "before": before, "after": after});
    json!({
        "format": "aoto-project",
        "version": 4,
        "payload": {
            "project": {"tempo": 120.0, "tracks": [v4_track(1, &now)], "scenes": []},
            "history": {
                "base": 0,
                "undo": [
                    {"position": 1, "changes": [
                        {"type": "track_added", "track": 1, "value": v4_track(1, &start)}
                    ]},
                    {"position": 2, "changes": [settings(&start, &now)]},
                    {"position": 3, "changes": [settings(&now, &now)]},
                ],
                "redo": [
                    {"position": 4, "changes": [settings(&now, &later)]},
                ],
                "next_position": 5,
            },
            "revision": 3,
            "next_id": 2,
        },
    })
}

fn migrated(file: &Value) -> Result<Value, String> {
    let text = migrate(&file.to_string()).map_err(|error| error.to_string())?;
    // 上げたものは、いまの aoto が読めて、検査を通る。
    let session = decode(&text).map_err(|error| error.to_string())?;
    aoto_file::validation::validate(&session).map_err(|error| error.to_string())?;
    Ok(serde_json::from_str(&text).expect("json"))
}

#[test]
fn a_version_4_track_becomes_a_chain_in_the_order_the_engine_applied_its_fields() {
    let file = migrated(&v4_file()).expect("migrate");
    assert_eq!(file["version"], CURRENT_VERSION);
    let payload = &file["payload"];
    // デバイスの ID は、`next_id` (2) から 5 つ。すでにある ID (トラックの 1) は動かない。
    let chain = |gain_db: f64, drive_db: f64| {
        // 版 13 の手順が足す、サンプラーの既定の設定。
        let mut source = json!(DeviceSettings::default_of(DeviceKind::Instrument));
        source["id"] = json!(2);
        source["bypassed"] = json!(false);
        source["instrument"] = json!("kick");
        json!([
            source,
            {"id": 3, "bypassed": false, "kind": "drive", "drive_db": drive_db, "distortion": "clip"},
            {"id": 4, "bypassed": false, "kind": "crush", "crush_bits": 6, "crush_rate_hz": 8000.5},
            {"id": 5, "bypassed": false, "kind": "filter", "filter": "bandpass", "cutoff_hz": 432.1, "resonance": 0.3},
            {"id": 6, "bypassed": false, "kind": "gain", "gain_db": gain_db},
        ])
    };
    // 版 6 の手順が足す、何もしないストリップ。
    let strip = json!(aoto_core::Strip::default());
    assert_eq!(
        payload["project"]["tracks"],
        json!([{"id": 1, "name": "Sub", "role": "track", "output": null, "sends": [], "devices": chain(-3.5, 0.0), "strip": strip, "clips": []}])
    );
    assert_eq!(payload["next_id"], 7);
    assert_eq!(payload["revision"], 3);
    let kinds: Vec<&str> = aoto_core::LEGACY_CHAIN
        .iter()
        .map(|kind| kind.name())
        .collect();
    assert_eq!(kinds, ["instrument", "drive", "crush", "filter", "gain"]);

    let history = &payload["history"];
    // 履歴の中の同じトラックは、同じデバイスの ID を持つ (Undo で消えて Redo で戻っても、同じデバイス)。
    assert_eq!(
        history["undo"][0],
        json!({"position": 1, "changes": [{
            "type": "track_added",
            "track": 1,
            "value": {"id": 1, "name": "Bass", "role": "track", "output": null, "sends": [], "devices": chain(0.0, 0.0), "strip": strip, "clips": []},
        }]})
    );
    // 丸ごとの写しは、違っていた項目ごとの変更になる (名前、それからデバイスの順)。
    // パラメータの変更は、トラックとデバイスを ID で指す (トラック 1 の、音量のデバイス 6)。
    assert_eq!(
        history["undo"][1],
        json!({"position": 2, "changes": [
            {"type": "track_name", "track": 1, "before": "Bass", "after": "Sub"},
            {"type": "param", "track_id": 1, "device_id": 6, "param": "gain_db", "before": 0.0, "after": -3.5},
        ]})
    );
    // 何も違わない設定は、段を消さずに、同じ名前への変更にする。
    assert_eq!(
        history["undo"][2],
        json!({"position": 3, "changes": [
            {"type": "track_name", "track": 1, "before": "Sub", "after": "Sub"},
        ]})
    );
    assert_eq!(
        history["redo"],
        json!([{"position": 4, "changes": [
            {"type": "param", "track_id": 1, "device_id": 3, "param": "drive_db", "before": 0.0, "after": 12.0},
        ]}])
    );
    assert_eq!(history["next_position"], 5);

    // 開いたセッションは、履歴を端から端まで歩ける。
    let mut session = decode(&migrate(&v4_file().to_string()).expect("migrate")).expect("decode");
    let gain = |session: &Session| {
        session
            .project()
            .tracks
            .first()
            .map(|t| t.number(ParamId::GainDb))
    };
    assert_eq!(gain(&session), Some(Some(-3.5)));
    session.dispatch(&Command::Redo).expect("redo");
    assert_eq!(
        session.project().tracks[0].number(ParamId::DriveDb),
        Some(12.0)
    );
    for _ in 0..3 {
        session.dispatch(&Command::Undo).expect("undo");
    }
    assert_eq!(session.project().tracks[0].name, "Bass");
    assert_eq!(gain(&session), Some(Some(0.0)));
    session.dispatch(&Command::Undo).expect("undo");
    assert_eq!(session.project().tracks.len(), 0);
    session.dispatch(&Command::Redo).expect("redo");
    let ids: Vec<Value> = session.project().tracks[0]
        .devices
        .iter()
        .map(|device| json!(device.id))
        .collect();
    assert_eq!(ids, [json!(2), json!(3), json!(4), json!(5), json!(6)]);
}

/// 版 4 にない項目は、`track_settings` を項目ごとの変更に割る前に断る (割ったあとでは、黙って消えてしまう)。
#[test]
fn a_field_version_4_does_not_have_is_refused_before_the_settings_are_split() {
    for (side, field) in [("before", "pan"), ("after", "pan"), ("after", "devices")] {
        let mut file = v4_file();
        file["payload"]["history"]["undo"][1]["changes"][0][side][field] = json!(0.5);
        let error = migrated(&file).expect_err("an unknown field");
        assert!(error.contains(field), "{side}.{field}: {error}");
    }
    let mut file = v4_file();
    file["payload"]["history"]["undo"][1]["changes"][0]["extra"] = json!(true);
    let error = migrated(&file).expect_err("an unknown field");
    assert!(error.contains("extra"), "{error}");

    // トラックそのものの知らない項目も、項目が足りないトラックも、断る。
    let mut file = v4_file();
    file["payload"]["project"]["tracks"][0]["pan"] = json!(0.5);
    let error = migrated(&file).expect_err("an unknown field");
    assert!(error.contains("pan"), "{error}");
    let mut file = v4_file();
    file["payload"]["project"]["tracks"][0]
        .as_object_mut()
        .expect("track")
        .remove("cutoff_hz");
    assert!(migrated(&file).is_err());

    // 範囲の外の値は、版 4 の aoto と同じ文で断る (場所つき)。
    let mut file = v4_file();
    file["payload"]["project"]["tracks"][0]["gain_db"] = json!(99.0);
    let error = migrated(&file).expect_err("out of range");
    assert!(
        error.contains("current project: track 1: invalid value: gain must be")
            && error.contains("99"),
        "{error}"
    );
}

/// `migrated` が断った理由 (どこかで panic すれば、テストが落ちる)。
fn refusal(file: &Value) -> String {
    migrated(file).expect_err("the file was accepted")
}

// 独立レビュー (#85): `track_settings` は、違っていた項目だけを変更にする。前とあとが同じ項目は、範囲の外の値でも、
// その時点の状態と違っていても、変更にならずに消えた (版 4 の aoto は、どちらも断っていた)。
// 版 5 の形の中身に版 4 と書いたファイルも、手順が「もう版 5 の形」と見て素通ししていた。
#[test]
fn a_version_4_history_is_checked_as_version_4_before_it_is_rewritten() {
    migrated(&v4_file()).expect("the untouched file loads");
    // 段 3 は、何も変えない設定 (前もあとも、いまの値)。その前とあとを、同じ値に書き換える。
    let both = |field: &str, value: Value| {
        let mut file = v4_file();
        let change = &mut file["payload"]["history"]["undo"][2]["changes"][0];
        change["before"][field] = value.clone();
        change["after"][field] = value;
        file
    };
    // 範囲の外の値でも、範囲の中の値でも、その時点の状態 (432.1 Hz) と違えば断る。
    let mismatch = "undo history entry 3: the history does not fit the project: \
                    the settings of track 1 are not the ones that were recorded";
    for cutoff_hz in [-1.0, 500.0] {
        let error = refusal(&both("cutoff_hz", json!(cutoff_hz)));
        assert!(error.contains(mismatch), "{cutoff_hz}: {error}");
    }
    // 名前だけが違っていても同じ (名前は、版 5 でも変更になるが、前提を見るのは版 4 の検査)。
    let error = refusal(&both("name", json!("Other")));
    assert!(error.contains(mismatch), "{error}");

    // いまの版のファイルに、古い版の番号を書く。封筒を外す (版 0 と名乗ることになる)。
    let current = migrate(&v4_file().to_string()).expect("migrate");
    let mut relabelled: Value = serde_json::from_str(&current).expect("json");
    assert_eq!(relabelled["version"], CURRENT_VERSION);
    decode(&relabelled.to_string()).expect("the file loads as its own version");
    // 版 7 と版 8 は入れない: 新しい種類のデバイスも音声ファイルの参照もなければ、版 7 から 9 の中身は同じ形
    // (`tests/new_kinds.rs`、`tests/assets.rs`)。
    for version in 1..7 {
        relabelled["version"] = json!(version);
        let error = decode(&relabelled.to_string())
            .expect_err("a current payload under an older version")
            .to_string();
        // 版 4 までは、トラックの形が違う。版 5 はマスターを、版 6 はトランスポートの設定を、版 7 は起動の設定を持たない。
        let expected = match version {
            5 => "/project/master",
            6 => "unknown field at /project/transport",
            7 => "unknown field at /project/launch",
            _ => "it does not have the shape of that version",
        };
        assert!(error.contains(expected), "{version}: {error}");
    }
    let bare = relabelled["payload"].to_string();
    assert!(decode(&bare).is_err(), "封筒のない、版 5 の形の中身");
    // 版 4 のファイルに古い版の番号を書いたものと、封筒を外したものは、前から読めた (手順は、新しい形の部分を触らない)。
    let mut older = v4_file();
    older["version"] = json!(2);
    migrated(&older).expect("a version 4 payload under an older version");
    migrated(&v4_file()["payload"]).expect("a bare version 4 payload");
}

// 独立レビュー (#85): デバイスの ID を `next_id` から配るとき、足し算があふれて panic した (`next_id` が u64 の上限)。
// `next_id` が上限いっぱいのファイル (版 4 の aoto は開けた) は、配ったあとの `next_id` が上限を超えるので断っていた。
#[test]
fn a_version_4_file_gets_its_device_ids_without_overflow_even_when_its_ids_are_used_up() {
    const LIMIT: u64 = aoto_core::MAX_COUNTER + 1;
    let with_next_id = |next_id: u64| {
        let mut file = v4_file();
        file["payload"]["next_id"] = json!(next_id);
        file
    };
    let device_ids = |file: &Value| -> Vec<u64> {
        let devices = file["payload"]["project"]["tracks"][0]["devices"].as_array();
        let ids = devices
            .expect("devices")
            .iter()
            .map(|device| device["id"].as_u64());
        ids.collect::<Option<_>>().expect("ids")
    };
    // (次に配る ID, 手順のあとの次に配る ID, デバイスの ID)。トラックは 1 つ (ID 1) で、デバイスは 5 つ。
    let unused = vec![2, 3, 4, 5, 6];
    let cases = [
        // 続けて配れる。ちょうど上限まで。
        (2, 7, vec![2, 3, 4, 5, 6]),
        (LIMIT - 5, LIMIT, (LIMIT - 5..LIMIT).collect()),
        // 1 つ足りない、上限の 1 つ前 (2^53 - 1)、上限: ファイルのどこにも現れない ID を、小さいほうから。`next_id` は進まない。
        (LIMIT - 4, LIMIT - 4, unused.clone()),
        (LIMIT - 1, LIMIT - 1, unused.clone()),
        (LIMIT, LIMIT, unused),
    ];
    for (next_id, after, expected) in cases {
        let file =
            migrated(&with_next_id(next_id)).unwrap_or_else(|error| panic!("{next_id}: {error}"));
        assert_eq!(file["payload"]["next_id"], json!(after), "{next_id}");
        assert_eq!(device_ids(&file), expected, "{next_id}");
        // 履歴を端から端まで歩ける。トラックが Undo で消えて Redo で戻っても、同じデバイス。
        let mut session = decode(&file.to_string()).expect("decode");
        session.dispatch(&Command::Redo).expect("redo");
        while session.undo_depth() > 0 {
            session.dispatch(&Command::Undo).expect("undo");
        }
        while session.redo_depth() > 0 {
            session.dispatch(&Command::Redo).expect("redo");
        }
        let ids: Vec<Value> = session.project().tracks[0]
            .devices
            .iter()
            .map(|device| json!(device.id))
            .collect();
        assert_eq!(json!(ids), json!(expected), "{next_id}");
    }
    // 上限を超える `next_id` は、版 4 の aoto と同じに、ふつうのエラーで断る (panic しない、あふれない)。
    for next_id in [LIMIT + 1, u64::MAX - 5, u64::MAX] {
        let error = refusal(&with_next_id(next_id));
        assert!(
            error.contains(&format!(
                "the next id is {next_id}, but it must be between 1 and {LIMIT}"
            )),
            "{next_id}: {error}"
        );
    }
    // ファイルにある ID は、配らない: 履歴の中にだけある ID も、よける。
    let mut file = with_next_id(LIMIT);
    let ghost = v4_track(3, &v4_settings("Ghost", 0.0, 0.0));
    let payload = &mut file["payload"];
    payload["history"]["redo"] = json!([
        {"position": 4, "changes": [{"type": "track_added", "track": 2, "value": ghost}]},
    ]);
    let file = migrated(&file).expect("migrate");
    assert_eq!(device_ids(&file), [2, 4, 5, 6, 7]);
    let ghost = &file["payload"]["history"]["redo"][0]["changes"][0]["value"]["devices"];
    let ids: Vec<Option<u64>> = ghost
        .as_array()
        .expect("devices")
        .iter()
        .map(|d| d["id"].as_u64())
        .collect();
    assert_eq!(ids, [Some(8), Some(9), Some(10), Some(11), Some(12)]);
}
