//! 版 12 (フォローアクション) の検査: 版 11 のファイルが、版の番号のほかは変わらないこと、履歴、値と行き先の決まりに反するファイル。
//! 手順そのものは `src/migrations/v11_to_v12.rs` のテスト、見本どうしの一致は `tests/format.rs`。

#![cfg(test)]

use std::path::Path;

use aoto_core::{Command, FollowDeed, FollowUnit, Session};
use aoto_file::format::{decode, encode};
use aoto_file::validation::validate;
use serde_json::{json, Value};

fn fixture(name: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name);
    std::fs::read_to_string(path).expect("read fixture")
}

/// 開いて検査まで通すか、断った理由。
fn open(file: &Value) -> Result<Session, String> {
    let session = decode(&file.to_string()).map_err(|error| error.to_string())?;
    validate(&session).map_err(|error| error.to_string())?;
    Ok(session)
}

#[test]
fn a_version_11_file_is_saved_back_with_nothing_changed_but_the_version() {
    for name in [
        "early",
        "history",
        "mixer",
        "transport",
        "devices",
        "launch",
        "assets",
        "routing",
    ] {
        let old = fixture(&format!("v11-{name}.aoto"));
        let expected = old.replacen("\"version\":11", "\"version\":12", 1);
        assert_ne!(old, expected);
        let relabelled = decode(&expected).expect("version 12");
        let session = decode(&old).expect("decode");
        assert_eq!(validate(&session), Ok(()));
        let clips = session.project().tracks.iter().flat_map(|t| &t.clips);
        assert!(clips.flatten().all(|clip| clip.launch.follow.is_none()));
        // あとの版で変わるもの (版の番号も) は、どちらにも同じように入る。
        assert_eq!(
            encode(&session).expect("encode"),
            encode(&relabelled).expect("encode"),
            "{name}"
        );
        assert_eq!(fixture(&format!("v12-{name}.aoto")), expected, "{name}");
    }
}

/// 版 11 と書いてあるのにフォローアクションを持つファイルは、断る (黙って捨てない)。
#[test]
fn a_version_11_file_with_a_follow_action_in_it_is_not_opened() {
    let mut file: Value = serde_json::from_str(&fixture("v12-follow.aoto")).expect("json");
    assert!(open(&file).is_ok());
    file["version"] = json!(11);
    let error = open(&file).expect_err("refused");
    assert!(error.contains("/clips/0/launch/follow"), "{error}");
}

#[test]
fn the_history_of_follow_actions_survives_a_save() {
    let mut session = decode(&fixture("v12-follow.aoto")).expect("decode");
    assert_eq!(validate(&session), Ok(()));
    let follow = |session: &Session, scene: usize| {
        let clip = session.project().tracks[0].clips[scene - 1].as_ref();
        clip.expect("a clip").launch.follow
    };
    // 見本は、クリップ 3 を消して戻したところ。クリップ 2 は、クリップ 3 を名指ししている。
    let third = session.project().tracks[0].clips[2].as_ref().expect("clip");
    let named = follow(&session, 2).expect("a follow action");
    assert_eq!(named.a, FollowDeed::Clip { clip: third.id });
    assert_eq!((named.count, named.unit), (2, FollowUnit::Loops));
    assert_eq!((named.chance_a, named.chance_b), (60, 40));
    assert_eq!(follow(&session, 1).map(|own| own.count), Some(4));
    assert_eq!(follow(&session, 3).map(|own| own.chance_b), Some(5));

    // どの段も、書いて読んで同じ (再生の状態は、書かれない)。
    let mut states = Vec::new();
    while session.dispatch(&Command::Redo).is_ok() {}
    loop {
        let written = encode(&session).expect("encode");
        let read = decode(&written).expect("decode");
        assert_eq!(read.project(), session.project());
        assert_eq!(encode(&read).expect("encode"), written);
        states.push(session.project().clone());
        if session.dispatch(&Command::Undo).is_err() {
            break;
        }
    }
    let had = |scene: usize| {
        let of = |project: &aoto_core::Project| {
            let clip = project.tracks.first()?.clips.get(scene)?.as_ref()?;
            Some(clip.launch.follow.is_some())
        };
        states.iter().filter_map(of).collect::<Vec<bool>>()
    };
    assert!(had(0).contains(&true) && had(0).contains(&false));
    for state in states.iter().rev().skip(1) {
        session.dispatch(&Command::Redo).expect("redo");
        assert_eq!(session.project(), state);
    }
}

/// 範囲の外の値と、同じトラックにいないクリップを指すものは、開かない。
#[test]
fn a_file_that_breaks_the_rules_of_a_follow_action_is_refused() {
    let mut file: Value = serde_json::from_str(&fixture("v12-follow.aoto")).expect("json");
    // 履歴との食い違いで断られないように、いまの状態だけのファイルにする。
    file["payload"]["history"] = json!({"base": 1, "undo": [], "redo": [], "next_position": 2});
    assert!(open(&file).is_ok());
    let at = "/payload/project/tracks/0/clips/1/launch/follow";
    let good = file.pointer(at).cloned().expect("a follow action");
    let track = file["payload"]["project"]["tracks"][0]["id"].clone();
    let with = |field: &str, value: Value| {
        let mut file = file.clone();
        file.pointer_mut(at).expect("follow")[field] = value;
        open(&file).map(|_| ())
    };
    assert_eq!(with("count", good["count"].clone()), Ok(()));
    let clip = |id: Value| json!({"type": "clip", "clip": id});
    assert!(good["a"]["clip"].is_u64(), "{good}");
    for (field, value, says) in [
        ("count", json!(0), "after 1 to 1024"),
        ("count", json!(1025), "after 1 to 1024"),
        ("count", json!(1.5), "expected u16"),
        ("unit", json!("ticks"), "unknown variant"),
        ("chance_a", json!(101), "must be 0 to 100"),
        ("chance_b", json!(-1), "expected u8"),
        ("a", json!({"type": "sideways"}), "unknown variant"),
        ("a", clip(json!(999)), "not on this track"),
        ("a", clip(track), "not on this track"),
        ("extra", json!(1), "unknown field"),
    ] {
        let error = with(field, value).expect_err(says);
        assert!(error.contains(says), "{field}: {error}");
    }
    let mut never = file.clone();
    never.pointer_mut(at).expect("follow")["chance_a"] = json!(0);
    never.pointer_mut(at).expect("follow")["chance_b"] = json!(0);
    assert!(open(&never).is_err());
}
