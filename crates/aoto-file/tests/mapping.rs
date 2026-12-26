//! MIDI の割り当て (`mappings`) を持つプロジェクトファイルの形。

#![cfg(test)]

use std::path::Path;

use aoto_core::{Command, Session};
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

/// 割り当てを使わないプロジェクトは、版の番号のほかは 1 バイトも変わらずに保存し直される。
#[test]
fn a_version_15_file_is_saved_back_with_nothing_changed_but_the_version() {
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
    ] {
        let old = fixture(&format!("v15-{name}.aoto"));
        let new = fixture(&format!("v16-{name}.aoto"));
        let expected = old.replacen("\"version\":15", "\"version\":16", 1);
        assert_eq!(new.trim_end(), expected.trim_end(), "{name}");
        // あとの版が足す項目は、どちらにも同じように入る。
        let resaved = |text: &str| encode(&decode(text).expect("decode")).expect("encode");
        let saved = resaved(&old);
        assert_eq!(saved, resaved(&new), "{name}");
        assert!(!saved.contains("\"mappings\""));
    }
}

#[test]
fn a_version_15_file_that_already_holds_mappings_is_refused() {
    let current = fixture("v16-mapping.aoto");
    let relabelled = |text: &str| edited(text, "/version", |version| *version = json!(15));
    assert!(refusal(&relabelled(&current)).contains("/project/mappings"));
    // 表がなくても、履歴に割り当ての変更があれば同じ。
    let history_only = edited(&current, "/payload/project", |project| {
        project.as_object_mut().expect("object").remove("mappings");
    });
    let error = refusal(&relabelled(&history_only));
    assert!(
        error.contains("which that version does not have"),
        "{error}"
    );
}

/// 見本は、開いて保存すると同じになり、履歴の端まで行って戻っても同じ割り当てになる。
#[test]
fn the_mappings_and_their_history_survive_the_file() {
    let text = fixture("v16-mapping.aoto");
    let mut session: Session = decode(&text).expect("decode");
    let (mappings, tracks) = (
        session.project().mappings.clone(),
        session.project().tracks.len(),
    );
    assert!(mappings.len() > 4);
    let again = decode(&encode(&session).expect("encode")).expect("decode again");
    assert_eq!(session, again);

    // 指していたトラックを消すところ (Redo) は、そこを指す割り当ても一緒に消す。
    session.dispatch(&Command::Redo).expect("redo");
    assert_eq!(session.project().tracks.len(), tracks - 1);
    assert!(session.project().mappings.len() < mappings.len());
    session.dispatch(&Command::Undo).expect("undo");
    assert_eq!(session.project().mappings, mappings);
    let mut steps = 0;
    while session.dispatch(&Command::Undo).is_ok() {
        steps += 1;
    }
    assert_eq!(session.project().mappings, []);
    for _ in 0..steps {
        session.dispatch(&Command::Redo).expect("redo");
    }
    assert_eq!(session.project().mappings, mappings);
}

/// 手で書き換えたファイルの、ありえない割り当ては断る。
#[test]
fn a_file_with_an_impossible_mapping_is_refused() {
    let text = fixture("v16-mapping.aoto");
    let first = "/payload/project/mappings/0";
    for (at, value) in [
        ("source/channel", json!(17)),
        ("source/control", json!({"cc": 120})),
        ("source/control", json!({"note": 36})),
        ("source/input", json!("")),
        ("target/track", json!(999_999)),
        ("range", json!(null)),
        ("range/to", json!(1000.0)),
        ("id", json!(1)),
    ] {
        let broken = edited(&text, &format!("{first}/{at}"), |field| *field = value);
        assert_ne!(refusal(&broken), "", "{at}");
    }
    let twice = edited(&text, "/payload/project/mappings", |all| {
        let mut copy = all[0].clone();
        copy["id"] = json!(999);
        all.as_array_mut().expect("array").push(copy);
    });
    assert_ne!(refusal(&twice), "");
}
