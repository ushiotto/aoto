//! 版 9 (起動の設定) の検査: 版 8 のファイルを上げた結果、設定の検査、依頼がファイルに入らないこと。
//! 手順そのものは `src/migrations/v8_to_v9.rs` のテスト、見本どうしの一致は `tests/format.rs`。

#![cfg(test)]

use std::path::Path;

use aoto_core::{
    ClipLaunchSettings, Command, EmptySlots, LaunchMode, LaunchQuantize, LaunchSettings, Session,
};
use aoto_file::format::{decode, encode, CURRENT_VERSION};
use aoto_file::validation::validate;
use serde_json::{json, Value};

fn fixture(name: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name);
    std::fs::read_to_string(path).expect("read fixture")
}

fn clip(session: &Session) -> ClipLaunchSettings {
    let clip = session.project().tracks[0].clips[0].as_ref();
    clip.expect("a clip").launch
}

/// 版 8 のファイルを読んで保存し直すと、版 9 の aoto が同じスクリプトで作ったファイルと、版の番号のほかは 1 バイトも違わない
/// (版 9 のあとの版は、この見本の中身を変えていない。`tests/assets.rs`)。
#[test]
fn a_version_8_file_becomes_what_version_9_writes() {
    for name in ["early", "history", "mixer", "transport", "devices"] {
        let old = decode(&fixture(&format!("v8-{name}.aoto"))).expect("decode");
        assert_eq!(validate(&old), Ok(()));
        assert_eq!(old.project().launch, LaunchSettings::default());
        let real = fixture(&format!("v9-{name}.aoto"));
        let version = format!("\"version\":{CURRENT_VERSION}");
        let real = real.trim_end().replacen("\"version\":9", &version, 1);
        assert_eq!(encode(&old).expect("encode"), real, "{name}");
    }
}

#[test]
fn the_history_of_launch_settings_survives_a_save() {
    let mut session = decode(&fixture("v9-launch.aoto")).expect("decode");
    assert_eq!(validate(&session), Ok(()));
    let settings = LaunchSettings {
        quantize: LaunchQuantize::FourBars,
        empty_slots: EmptySlots::Leave,
    };
    assert_eq!(session.project().launch, settings);
    let quarter = ClipLaunchSettings {
        mode: LaunchMode::Toggle,
        quantize: Some(LaunchQuantize::Quarter),
        follow: None,
    };
    assert_eq!(clip(&session), quarter);
    session.dispatch(&Command::Redo).expect("redo");
    session.dispatch(&Command::Redo).expect("redo");
    assert_eq!(clip(&session).quantize, None);
    assert_eq!(session.project().launch.quantize, LaunchQuantize::Half);
    let reloaded = decode(&encode(&session).expect("encode")).expect("decode");
    assert_eq!(reloaded.project(), session.project());
    while session.dispatch(&Command::Undo).is_ok() {}
    assert_eq!(session.project().launch, LaunchSettings::default());
}

#[test]
fn a_launch_setting_that_does_not_exist_is_refused() {
    let file: Value = serde_json::from_str(&fixture("v9-launch.aoto")).expect("json");
    for (pointer, value) in [
        ("/project/launch/quantize", json!("three_bars")),
        ("/project/launch/quantize", json!(null)),
        ("/project/launch/empty_slots", json!(true)),
        ("/project/launch", json!({"quantize": "bar"})),
        ("/project/tracks/0/clips/0/launch/mode", json!("gate")),
        ("/project/tracks/0/clips/0/launch", json!(null)),
    ] {
        let mut file = file.clone();
        *file
            .pointer_mut(&format!("/payload{pointer}"))
            .expect(pointer) = value;
        assert!(decode(&file.to_string()).is_err(), "{pointer}");
    }
}

/// 待っている依頼も、鳴っているクリップも、ファイルには残らない。
#[test]
fn queued_launches_never_reach_the_file() {
    let mut session = decode(&fixture("v9-launch.aoto")).expect("decode");
    let before = encode(&session).expect("encode");
    let launch = Command::ClipLaunch {
        track: 1.into(),
        scene: 1.into(),
    };
    for command in [&launch, &Command::TransportStart, &launch, &launch] {
        session.dispatch(command).expect("a playback command");
    }
    assert_ne!(session.runtime().requests(), []);
    assert_eq!(encode(&session).expect("encode"), before);
}
