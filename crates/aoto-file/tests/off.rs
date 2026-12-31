//! オフのトラックのあるプロジェクトファイルの形 (#361)。

#![cfg(test)]

use aoto_cases::stored::fixture;
use aoto_file::format::decode;
use serde_json::{json, Value};

fn sample() -> Value {
    serde_json::from_str(&fixture("v47-off.aoto")).expect("json")
}

/// 見本を開くと、オフはオフのまま、割り当ても残る。
#[test]
fn the_sample_opens_with_its_tracks_off() {
    let session = decode(&sample().to_string()).expect("open");
    let off: Vec<bool> = session
        .project()
        .tracks
        .iter()
        .map(|track| track.strip.off)
        .collect();
    assert_eq!(off, [true, false]);
    assert_eq!(session.project().mappings.len(), 1);
}

/// オフのトラックが、いまの状態・Undo・Redo のどれか 1 つにだけあっても、版 46 とは名乗れない。
#[test]
fn an_older_version_has_no_track_that_is_off() {
    let bare = |file: &Value| {
        let text = file.to_string().replace(",\"off\":false", "");
        let text = text.replace(",\"off\":true", "");
        // 版 48 の、表にする音を選んでいないこと。
        let text = text.replace(",\"table\":null", "");
        serde_json::from_str::<Value>(&text).expect("json")
    };
    let sample = sample();
    let mut plain = bare(&sample);
    plain["version"] = json!(46);
    let project = plain["payload"]["project"].as_object_mut();
    project.expect("a project").remove("mappings");
    for side in ["undo", "redo"] {
        plain["payload"]["history"][side] = json!([]);
    }
    decode(&plain.to_string()).expect("a file of version 46");
    for at in ["project", "history/undo", "history/redo"] {
        let at = format!("/payload/{at}");
        let mut file = plain.clone();
        *file.pointer_mut(&at).expect("a place") = sample.pointer(&at).expect("a part").clone();
        let error = decode(&file.to_string()).expect_err("refused").to_string();
        assert!(error.contains("switched off"), "{at}: {error}");
    }
}
