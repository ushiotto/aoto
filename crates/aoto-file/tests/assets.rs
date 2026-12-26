//! 音声ファイルの表 (`assets`) を持つプロジェクトファイルの形。
//!
//! ファイルにはパスが書かれない (名前は中身の指紋から決まる) ので、フォルダの外を指すものは書きようがない。

#![cfg(test)]

use std::path::Path;

use aoto_core::{Command, Session};
use aoto_file::format::{decode, encode, CURRENT_VERSION};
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

/// 音声ファイルを使わないプロジェクトは、版の番号のほかは 1 バイトも変わらずに保存し直される。
#[test]
fn a_version_9_file_is_saved_back_with_nothing_changed_but_the_version() {
    for name in [
        "early",
        "history",
        "mixer",
        "transport",
        "devices",
        "launch",
    ] {
        let old = fixture(&format!("v9-{name}.aoto"));
        let new = fixture(&format!("v10-{name}.aoto"));
        let expected = old.replacen("\"version\":9", "\"version\":10", 1);
        assert_eq!(new.trim_end(), expected.trim_end(), "{name}");
        // あとの版が足す項目は、どちらにも同じように入る。
        let resaved = |text: &str| encode(&decode(text).expect("decode")).expect("encode");
        let saved = resaved(&old);
        assert_eq!(saved, resaved(&new), "{name}");
        assert!(!saved.contains("\"assets\""));
    }
}

#[test]
fn a_version_9_file_that_already_holds_assets_is_refused() {
    let current = fixture("v10-assets.aoto");
    let relabelled = |text: &str| edited(text, "/version", |version| *version = json!(9));
    assert!(refusal(&relabelled(&current)).contains("/project/assets"));
    // 表がなくても、履歴にアセットの変更があれば同じ。
    let history_only = edited(&current, "/payload/project", |project| {
        project.as_object_mut().expect("object").remove("assets");
    });
    let error = refusal(&relabelled(&history_only));
    assert!(
        error.contains("which that version does not have"),
        "{error}"
    );
}

#[test]
fn the_history_of_asset_edits_survives_a_save_and_returns_the_same_ids() {
    let mut session = decode(&fixture("v10-assets.aoto")).expect("decode");
    let shown = |session: &Session| serde_json::to_value(&session.project().assets).expect("json");
    let now = shown(&session);
    let mut states = vec![now.clone()];
    while session.dispatch(&Command::Undo).is_ok() {
        states.push(shown(&session));
    }
    let sizes: Vec<_> = states
        .iter()
        .map(|state| state.as_array().map(Vec::len))
        .collect();
    assert_eq!(sizes, [2, 3, 3, 2, 1, 0, 0].map(Some));
    // 同じ道を戻れば、ID まで同じ。その先 (足す・替える・消す) にも進める。
    for state in states.iter().rev().skip(1) {
        session.dispatch(&Command::Redo).expect("redo");
        assert_eq!(&shown(&session), state);
    }
    while session.dispatch(&Command::Redo).is_ok() {}
    assert_eq!(shown(&session).as_array().map(Vec::len), Some(2));
    assert_ne!(shown(&session), now);
}

/// 書き換えられたファイルの表。フォルダの外を指す書き方は、どれも知らない項目か、指紋の形でないもの。
#[test]
fn a_hostile_asset_table_is_refused() {
    let text = fixture(&format!("v{CURRENT_VERSION}-assets.aoto"));
    let asset = "/payload/project/assets/0";
    for (key, value) in [
        ("path", json!("../../secret.wav")),
        ("path", json!("/etc/passwd")),
        ("file", json!("x.wav")),
    ] {
        let error = refusal(&edited(&text, asset, |asset| asset[key] = value));
        assert!(error.contains(key), "{error}");
    }
    let sha = format!("{asset}/source/content/sha256");
    let upper = "A".repeat(64);
    for digest in ["../../../secret", "", "00", upper.as_str(), &"/".repeat(64)] {
        let bad = edited(&text, &sha, |value| *value = json!(digest));
        refusal(&bad);
    }
    // 範囲の外の値、同じ ID が 2 つ。履歴と合わないからではなく、その値だから断る (履歴は空にしておく)。
    let bare = edited(&text, "/payload/history", |history| {
        *history = json!({"base": 9, "undo": [], "redo": [], "next_position": 10});
    });
    let session = decode(&bare).expect("decode");
    assert_eq!(aoto_file::validation::validate(&session), Ok(()));
    for (at, value, problem) in [
        ("source/channels", json!(0), "1 to 2 channels"),
        ("source/channels", json!(3), "1 to 2 channels"),
        ("source/sample_rate", json!(1), "sample rate"),
        ("source/frames", json!(0), "cannot hold 0 frames"),
        ("source/frames", json!(4823), "cannot hold 4823 frames"),
        ("source/content/bytes", json!(u64::MAX), "bytes, not"),
        ("source/name", json!("x".repeat(256)), "asset name"),
        ("id", json!(8), "8"),
    ] {
        let error = refusal(&edited(&bare, &format!("{asset}/{at}"), |field| {
            *field = value;
        }));
        assert!(error.contains(problem), "{at}: {error}");
    }
    // もとのファイルは、そのまま読めて、同じに書ける。
    let session = decode(&text).expect("decode");
    assert_eq!(aoto_file::validation::validate(&session), Ok(()));
    assert_eq!(encode(&session).expect("encode"), text.trim_end());
}
