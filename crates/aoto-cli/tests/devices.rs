//! デバイスの数の上限を、実際のバイナリで確かめる。
//!
//! 上限は `aoto_core::MAX_DEVICES_PER_TRACK` の 1 か所で決まる: コマンドの検査も、エラーの文も、エンジンが用意する
//! 置き場の数 (`aoto-engine` の `chain`) も、この定数から作る。ここでは、CLI がその数まで挿せて、次の 1 つを、
//! いくつまでかを書いて断ることを見る。

#![cfg(test)]

use std::path::PathBuf;
use std::process::{Command, Output};

use aoto_core::{MAX_DEVICES_PER_TRACK, MAX_EFFECTS_PER_TRACK};

fn aoto(project: &PathBuf, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_aoto"))
        .arg("--project")
        .arg(project)
        .args(args)
        .output()
        .expect("run aoto")
}

#[test]
fn a_track_takes_devices_up_to_the_limit_and_the_refusal_says_how_many() {
    let directory = std::env::temp_dir().join(format!("aoto-cli-devices-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&directory);
    std::fs::create_dir_all(&directory).expect("directory");
    let project = directory.join("song.aoto");
    let ok = |args: &[&str]| {
        let output = aoto(&project, args);
        let err = String::from_utf8_lossy(&output.stderr);
        assert!(output.status.success(), "aoto {args:?}\n{err}");
        String::from_utf8_lossy(&output.stdout).into_owned()
    };
    ok(&["track-add", "Bass"]);
    // 新しいトラックは、音源とエフェクト 4 つ。そこから、上限まで挿す。
    for _ in 5..MAX_DEVICES_PER_TRACK {
        ok(&["device-insert", "1", "2", "gain"]);
    }
    let view: serde_json::Value = serde_json::from_str(&ok(&["show"])).expect("json");
    let devices = view["tracks"][0]["devices"].as_array();
    assert_eq!(devices.map(Vec::len), Some(MAX_DEVICES_PER_TRACK));
    let before = std::fs::read(&project).expect("read");

    let refused = aoto(&project, &["device-insert", "1", "2", "gain"]);
    assert!(!refused.status.success(), "上限を超えて挿せました");
    let error = String::from_utf8_lossy(&refused.stderr);
    let limit = format!(
        "a chain holds at most {MAX_EFFECTS_PER_TRACK} note devices and effects \
         ({MAX_DEVICES_PER_TRACK} devices with the instrument of a track)"
    );
    assert!(error.contains(&limit), "{error}");
    assert_eq!((MAX_DEVICES_PER_TRACK, MAX_EFFECTS_PER_TRACK), (16, 15));
    assert_eq!(
        std::fs::read(&project).expect("read"),
        before,
        "断ったのに、ファイルが変わっています"
    );
    let _ = std::fs::remove_dir_all(&directory);
}
