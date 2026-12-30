//! マスターのデバイスチェーン (`project.master.devices`) を持つプロジェクトファイルの形。

#![cfg(test)]

use std::path::Path;

use aoto_core::{Command, Device, DeviceKind, Host, Session};
use aoto_file::format::{decode, encode};
use serde_json::{json, Value};

fn fixture(name: &str) -> String {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    std::fs::read_to_string(dir.join(name)).expect("fixture")
}

fn edited(text: &str, at: &str, edit: impl FnOnce(&mut Value)) -> String {
    let mut file: Value = serde_json::from_str(text).expect("json");
    edit(file.pointer_mut(at).expect("the place to edit"));
    file.to_string()
}

fn refusal(text: &str) -> String {
    match decode(text) {
        Err(error) => error.to_string(),
        Ok(session) => aoto_file::validation::validate(&session)
            .expect_err("the file was accepted")
            .to_string(),
    }
}

const MASTER: &str = "/payload/project/master";

/// 版 17 の見本は、版の番号と、マスターの空のチェーンのほかは何も変わらずに版 18 になる。
#[test]
fn a_version_17_file_only_gains_an_empty_chain_on_the_master() {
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
        "clips",
    ] {
        let old = fixture(&format!("v17-{name}.aoto"));
        let new = fixture(&format!("v18-{name}.aoto"));
        let mut expected: Value = serde_json::from_str(&old).expect("json");
        expected["version"] = json!(18);
        expected["payload"]["project"]["master"]["devices"] = json!([]);
        assert_eq!(expected, serde_json::from_str::<Value>(&new).expect("json"));
        assert_eq!(
            decode(&old).expect("17"),
            decode(&new).expect("18"),
            "{name}"
        );
    }
}

#[test]
fn a_version_17_file_that_already_holds_a_device_on_the_master_is_refused() {
    let current = fixture("v18-master.aoto");
    let relabelled = |text: &str| edited(text, "/version", |version| *version = json!(17));
    assert!(refusal(&relabelled(&current)).contains("/project/master/devices"));
    // いまのチェーンがなくても、割り当てか履歴がマスターのデバイスを指していれば同じ。
    let gone = edited(&current, MASTER, |master| {
        master.as_object_mut().expect("object").remove("devices");
    });
    let what = "which that version does not have";
    assert!(refusal(&relabelled(&gone)).contains(what));
    let unmapped = edited(&gone, "/payload/project", |project| {
        project.as_object_mut().expect("object").remove("mappings");
    });
    let error = refusal(&relabelled(&unmapped));
    assert!(
        error.contains(what) && error.contains("/history/"),
        "{error}"
    );
}

/// 見本は、開いて保存すると同じになり、履歴の端まで行って戻っても同じ状態になる。
#[test]
fn the_devices_on_the_master_and_their_history_survive_the_file() {
    let mut session: Session = decode(&fixture("v18-master.aoto")).expect("decode");
    let again = decode(&encode(&session).expect("encode")).expect("decode again");
    assert_eq!(session, again);
    let project = session.project().clone();
    let kinds: Vec<_> = project.master.devices.iter().map(Device::kind).collect();
    assert_eq!(
        kinds,
        [
            DeviceKind::Eq,
            DeviceKind::Compressor,
            DeviceKind::Limiter,
            DeviceKind::Gain
        ]
    );
    assert_eq!(project.mappings.len(), 1);
    let mut steps = 0;
    while session.dispatch(&Command::Undo).is_ok() {
        steps += 1;
    }
    assert_eq!(session.project().master.devices, []);
    for _ in 0..steps {
        session.dispatch(&Command::Redo).expect("redo");
    }
    assert_eq!(session.project(), &project);
    // 新しい ID は、マスターのデバイスとも重ならない。
    let insert = Command::DeviceInsert {
        track: Host::Master,
        position: 1,
        kind: DeviceKind::Gain,
        chain: None,
    };
    session.dispatch(&insert).expect("insert");
    let new = session.project().master.devices[0].id;
    assert!(project.master.devices.iter().all(|own| own.id != new));
}

/// 手で書き換えたファイルの、コマンドでは作れないマスターは断る。
#[test]
fn a_file_with_an_impossible_master_is_refused() {
    let text = fixture("v18-master.aoto");
    let at = |place: &str| format!("{MASTER}/devices{place}");
    // 範囲の外の値、使われている ID、まだ配っていない ID、鍵の相手。
    let file: Value = serde_json::from_str(&text).expect("json");
    let track = file["payload"]["project"]["tracks"][0]["id"].clone();
    for (place, value) in [
        ("/2/lim_ceiling_db", json!(1000.0)),
        ("/2/id", track),
        ("/2/id", json!(999_999)),
        ("/2/id", json!(0)),
        ("/1/key", json!(999_999)),
        ("/2/kind", json!("instrument")),
        ("/2/surprise", json!(1)),
    ] {
        let broken = edited(
            &text,
            &at(place.rsplit_once('/').expect("a field").0),
            |own| {
                own[place.rsplit_once('/').expect("a field").1] = value.clone();
            },
        );
        assert_ne!(refusal(&broken), "", "{place} = {value}");
    }
    // 音源は、マスターに入れない。
    let now = fixture("v43-master.aoto");
    let own: Value = serde_json::from_str(&now).expect("json");
    let source = own["payload"]["project"]["tracks"][0]["devices"][0].clone();
    let sourced = edited(&now, &at(""), |all| *all = json!([source]));
    assert!(refusal(&sourced).contains("only a track has an instrument"));
    // 2 度書かれたデバイスと、多すぎるチェーン。
    let twice = edited(&text, &at(""), |all| {
        let copy = all[0].clone();
        all.as_array_mut().expect("array").push(copy);
    });
    assert_ne!(refusal(&twice), "");
    let crowded = edited(&text, &at(""), |all| {
        let copy = all[2].clone();
        *all = Value::Array(vec![copy; 100_000]);
    });
    assert_ne!(refusal(&crowded), "");
    let missing = edited(&text, MASTER, |master| {
        master.as_object_mut().expect("object").remove("devices");
    });
    assert!(refusal(&missing).contains("devices"));
    // 割り当てと履歴が、もうないデバイスを指す。
    let gone = edited(&text, &at(""), |all| *all = json!([]));
    assert_ne!(refusal(&gone), "");
}

/// 版 17 と書いたファイルの Redo に、`"master"` を別の綴りで隠しても、開かない。
#[test]
fn a_change_of_the_master_cannot_hide_behind_another_spelling() {
    let mut session = Session::default();
    let limiter = Command::DeviceInsert {
        track: Host::Master,
        position: 1,
        kind: DeviceKind::Limiter,
        chain: None,
    };
    session.dispatch(&limiter).expect("insert");
    session.dispatch(&Command::Undo).expect("undo");
    let text = encode(&session).expect("encode");
    let old = edited(&text, "/version", |version| *version = json!(17));
    let old = edited(&old, MASTER, |master| {
        master.as_object_mut().expect("object").remove("devices");
    });
    assert!(refusal(&old).contains("on the master"));
    let at = "/payload/history/redo/0/changes/0/track";
    let hidden = edited(&old, at, |track| *track = json!({"master": null}));
    assert!(decode(&hidden).is_err());
}
