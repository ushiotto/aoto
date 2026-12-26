//! 入力の音を聞くことにしたトラックを持つプロジェクトファイルの形。

#![cfg(test)]

use std::path::Path;

use aoto_core::{Command, Monitor, Session};
use aoto_file::format::{decode, encode};
use aoto_file::validation::validate;
use serde_json::{json, Value};

fn fixture(name: &str) -> String {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    std::fs::read_to_string(dir.join(name)).expect("fixture")
}

fn monitors(session: &Session) -> Vec<Monitor> {
    let tracks = session.project().tracks.iter();
    tracks.map(|track| track.strip.monitor).collect()
}

/// 前の版のファイルは、番号と、どのストリップにも足した `off` のほかは変わらない。
#[test]
fn a_version_22_file_only_gains_monitoring_that_is_off() {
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
    ];
    for name in names {
        let old = fixture(&format!("v22-{name}.aoto"));
        let new = fixture(&format!("v23-{name}.aoto"));
        let session = decode(&old).expect("22");
        assert_eq!(session, decode(&new).expect("23"), "{name}");
        assert!(monitors(&session).iter().all(|it| *it == Monitor::Off));
        let stripped = new.replace(",\"monitor\":\"off\"", "");
        let mut stripped: Value = serde_json::from_str(&stripped).expect("json");
        stripped["version"] = json!(22);
        assert_eq!(
            stripped,
            serde_json::from_str::<Value>(&old).expect("json"),
            "{name}"
        );
    }
}

/// 選んだものは、保存しても、履歴の端まで行って戻っても同じ。前の版と書いてあるファイルは断る。
#[test]
fn a_monitored_track_and_its_history_survive_the_file_and_an_older_number_is_refused() {
    let text = fixture("v23-monitor.aoto");
    let mut session: Session = decode(&text).expect("decode");
    let again = decode(&encode(&session).expect("encode")).expect("decode again");
    assert_eq!(session, again);
    assert_eq!(
        monitors(&session),
        [Monitor::Off, Monitor::Auto, Monitor::In]
    );
    let project = session.project().clone();
    session.dispatch(&Command::Undo).expect("undo");
    assert_eq!(monitors(&session).last(), Some(&Monitor::In));
    assert_eq!(monitors(&session).len(), 4);
    let mut steps = 1;
    while session.dispatch(&Command::Undo).is_ok() {
        steps += 1;
    }
    for _ in 0..steps {
        session.dispatch(&Command::Redo).expect("redo");
    }
    assert_eq!(session.project(), &project);
    let mut older: Value = serde_json::from_str(&text).expect("json");
    older["version"] = json!(22);
    let error = decode(&older.to_string()).expect_err("版 22 にはない形");
    assert!(error.to_string().contains("monitors an input"), "{error}");
}

/// 音源のあるトラックに書いてあれば、断る: 聞けるのは、オーディオトラックだけ。
#[test]
fn a_file_that_monitors_an_instrument_track_is_refused() {
    let mut file: Value = serde_json::from_str(&fixture("v23-monitor.aoto")).expect("json");
    let strips = |value: &mut Value, to: &str| {
        let project = value.pointer_mut("/payload/project").expect("the project");
        project["tracks"][0]["strip"]["monitor"] = json!(to);
    };
    strips(&mut file, "off");
    let check = |file: &Value| validate(&decode(&file.to_string()).expect("the form is right"));
    check(&file).expect("as it was");
    strips(&mut file, "in");
    let error = check(&file).expect_err("Keys has no input");
    assert!(
        error.to_string().contains("cannot monitor an input"),
        "{error}"
    );
}

/// 知らない設定は、`off` に読み替えずに断る。ないのも同じ。
#[test]
fn an_unknown_or_a_missing_setting_is_refused() {
    let text = fixture("v23-monitor.aoto");
    for (from, to) in [
        ("\"monitor\":\"auto\"", "\"monitor\":\"always\""),
        ("\"monitor\":\"auto\"", "\"monitor\":true"),
        (",\"monitor\":\"auto\"", ""),
    ] {
        let broken = text.replacen(from, to, 1);
        assert_ne!(broken, text);
        assert!(decode(&broken).is_err(), "{from} -> {to}");
    }
}
