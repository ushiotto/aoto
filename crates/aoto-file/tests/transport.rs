//! 版 7 (トランスポートの設定) の検査: 版 6 のファイルを上げた結果、設定の検査、再生の状態がファイルに入らないこと。
//!
//! どの版の見本も読めて、同じ名前の見本が同じ `Session` になることは `tests/format.rs` が、すべての見本について確かめる
//! (版 7 の見本 `v7-early` / `v7-history` と、トランスポートの設定を変えた履歴を持つ `v7-transport` も入る)。

#![cfg(test)]

use std::path::Path;

use aoto_core::{Command, Session, TimeSignature, TransportSettings};
use aoto_file::format::{decode, encode, migrate};
use aoto_file::validation::validate;
use aoto_file::CURRENT_VERSION;
use serde_json::{json, Value};

fn fixture(name: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name);
    std::fs::read_to_string(path).expect("read fixture")
}

fn json_of(text: &str) -> Value {
    serde_json::from_str(text).expect("json")
}

#[test]
fn a_version_6_file_gets_the_default_transport_and_nothing_else_changes() {
    for name in ["early", "history", "mixer"] {
        let old = fixture(&format!("v6-{name}.aoto"));
        let migrated = json_of(&migrate(&old).expect("migrate"));
        let mut expected = json_of(&old);
        expected["version"] = json!(CURRENT_VERSION);
        expected["payload"]["project"]["transport"] = json!(TransportSettings::default());
        assert_eq!(migrated, expected, "{name}");
        // 読んで保存し直すと、版 7 の aoto が同じスクリプトで作ったファイルと、版の番号のほかは 1 バイトも違わない。
        let real = fixture(&format!("v7-{name}.aoto"));
        let saved = encode(&decode(&old).expect("decode")).expect("encode");
        let current = format!(r#""version":{CURRENT_VERSION},"#);
        assert_eq!(
            saved,
            real.trim_end().replacen(r#""version":7,"#, &current, 1),
            "{name}"
        );
        // 上げた結果は、もう一度通しても変わらない。
        assert_eq!(
            migrate(&migrate(&old).expect("once")).expect("twice"),
            migrate(&old).expect("once")
        );
        let session = decode(&old).expect("decode");
        assert_eq!(session.project().transport, TransportSettings::default());
        assert_eq!(validate(&session), Ok(()));
    }
}

#[test]
fn a_version_6_file_that_already_carries_transport_is_refused() {
    let current = json_of(&fixture("v7-transport.aoto"));
    // 版 7 の中身に、版 6 と書いたもの: プロジェクトに設定がある。
    let mut relabelled = current.clone();
    relabelled["version"] = json!(6);
    let error = decode(&relabelled.to_string())
        .expect_err("accepted")
        .to_string();
    assert!(
        error.contains("unknown field at /project/transport"),
        "{error}"
    );
    // プロジェクトの設定だけを外しても、履歴に設定の変更が残っている。
    relabelled["payload"]["project"]
        .as_object_mut()
        .expect("project")
        .remove("transport");
    let error = decode(&relabelled.to_string())
        .expect_err("accepted")
        .to_string();
    assert!(
        error.contains("version 6 has no transport change"),
        "{error}"
    );
}

#[test]
fn the_history_of_transport_edits_survives_a_save_and_walks_the_same_states() {
    let mut session = decode(&fixture("v7-transport.aoto")).expect("decode");
    assert_eq!(validate(&session), Ok(()));
    let transport = session.project().transport;
    assert_eq!(
        transport.time_signature,
        TimeSignature::new(7, 8).expect("7/8")
    );
    assert!(transport.loop_range.enabled && transport.punch.enabled);
    assert_eq!(
        (transport.loop_range.start, transport.loop_range.end),
        (3.5, 8.75)
    );
    assert_eq!(transport.metronome.count_in_bars, 2);

    // Redo 2 つ (拍子を 3/4 に、ループを切る)、Undo で 1 つずつ戻る。
    session.dispatch(&Command::Redo).expect("redo");
    session.dispatch(&Command::Redo).expect("redo");
    assert_eq!(
        session.project().transport.time_signature,
        TimeSignature::new(3, 4).expect("3/4")
    );
    assert!(!session.project().transport.loop_range.enabled);
    let reloaded = decode(&encode(&session).expect("encode")).expect("decode");
    assert_eq!(reloaded.project(), session.project());
    let mut steps = 0;
    while session.dispatch(&Command::Undo).is_ok() {
        steps += 1;
    }
    assert_eq!(steps, 15);
    assert_eq!(session.project().transport, TransportSettings::default());
}

#[test]
fn a_transport_no_command_could_have_set_is_refused() {
    let file = json_of(&fixture("v7-early.aoto"));
    let with = |pointer: &str, value: Value| {
        let mut file = file.clone();
        *file
            .pointer_mut(&format!("/payload/project/transport{pointer}"))
            .expect("pointer") = value;
        // 形は `decode` が、値は `validate` が見る (ファイルを開く経路は、どちらも通す)。
        let session = decode(&file.to_string()).map_err(|error| error.to_string())?;
        validate(&session).map_err(|error| error.to_string())
    };
    assert_eq!(with("/loop/end", json!(8.0)), Ok(()));
    for (pointer, value) in [
        ("/time_signature/denominator", json!(3)),
        ("/time_signature/numerator", json!(0)),
        ("/time_signature/numerator", json!(65)),
        // 終わりが始まり以下、短すぎる、曲の長さの上限より先、数でない。
        ("/loop/end", json!(0.0)),
        ("/loop/end", json!(0.125)),
        ("/loop/end", json!(1_000_000.5)),
        ("/loop/start", json!(-1.0)),
        ("/loop/start", json!(null)),
        ("/punch/end", json!(0.0)),
        ("/punch/start", json!(4.0)),
        ("/metronome/level_db", json!(6.5)),
        ("/metronome/level_db", json!(-61.0)),
        ("/metronome/count_in_bars", json!(5)),
        ("/metronome/enabled", json!(1)),
    ] {
        assert!(
            with(pointer, value.clone()).is_err(),
            "{pointer} = {value} を受け付けました"
        );
    }
    // 知らない項目、足りない項目。
    let mut extra = file.clone();
    extra["payload"]["project"]["transport"]["playing"] = json!(true);
    assert!(decode(&extra.to_string()).is_err());
    let mut missing = file.clone();
    missing["payload"]["project"]["transport"]
        .as_object_mut()
        .expect("transport")
        .remove("punch");
    assert!(decode(&missing.to_string()).is_err());
    let mut none = file;
    none["payload"]["project"]
        .as_object_mut()
        .expect("project")
        .remove("transport");
    assert!(decode(&none.to_string()).is_err());
}

#[test]
fn the_state_of_the_transport_never_reaches_the_file() {
    let mut session = Session::demo();
    session
        .dispatch(&Command::CountInSet { bars: 1 })
        .expect("count-in");
    let before = encode(&session).expect("encode");
    for command in [
        Command::TransportStart,
        Command::TransportSeek {
            position: "5:3:17".parse().expect("position"),
        },
        Command::SceneLaunch { scene: 2.into() },
        Command::TransportStop,
        Command::TransportStart,
    ] {
        session.dispatch(&command).expect("runtime command");
    }
    assert!(session.runtime().transport().playing());
    assert_eq!(encode(&session).expect("encode"), before);
    for word in [
        "playing",
        "starts",
        "seeks",
        "stops",
        "counted_in",
        "launch",
        "launches",
    ] {
        assert!(!before.contains(&format!("\"{word}\"")), "{word}");
    }
    // 読んだセッションは、止まっていて、頭にいる。
    let loaded = decode(&before).expect("decode");
    assert_eq!(loaded.runtime(), &aoto_core::Runtime::default());
}
