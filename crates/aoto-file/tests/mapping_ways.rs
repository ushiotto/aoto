//! 値の、CC の別の送り方を読む割り当ての、プロジェクトファイルの形 (版 54)。

#![cfg(test)]

#[path = "common/contents.rs"]
mod contents;
#[path = "common/opening.rs"]
mod opening;

use aoto_cases::stored::fixture;
use aoto_core::{Command, MapControl, Project};
use contents::{json_of, without_history};
use opening::opens;
use serde_json::{json, Value};

fn sample() -> Value {
    serde_json::from_str(&fixture("v54-ways.aoto")).expect("json")
}

fn controls(project: &Project) -> Vec<MapControl> {
    let mappings = project.mappings.iter();
    mappings.map(|own| own.source.control).collect()
}

/// いまのものも、取り消したものも、やり直すものも、保存して開いて、そのまま。どの送り方も、どこかにある。
#[test]
fn every_way_and_its_history_survive_saving_and_opening() {
    let mut session = opens(&sample()).expect("open");
    while session.dispatch(&Command::Redo).is_ok() {}
    let mut states = vec![session.project().clone()];
    while session.dispatch(&Command::Undo).is_ok() {
        states.push(session.project().clone());
    }
    let seen: Vec<MapControl> = states.iter().flat_map(controls).collect();
    for control in [
        MapControl::Cc14(7),
        MapControl::Cc14(0),
        MapControl::CcTwos(16),
        MapControl::CcSign(17),
        MapControl::CcOffset(18),
    ] {
        assert!(seen.contains(&control), "{control:?}");
    }
    let mut back = opens(&json_of(&session)).expect("open");
    for wanted in states.iter().rev().skip(1) {
        back.dispatch(&Command::Redo).expect("redo");
        assert_eq!(back.project(), wanted);
    }
}

/// 新しい送り方が、いまの状態・Undo・Redo のどれか 1 つにだけあっても、版 53 とは名乗れない。
#[test]
fn an_older_version_reads_only_plain_controls() {
    let plain: Value = serde_json::from_str(&fixture("v53-macro_lines.aoto")).expect("json");
    opens(&plain).expect("a file of version 53");
    let sample = sample();
    for at in ["project", "history/undo", "history/redo"] {
        let at = format!("/payload/{at}");
        let mut file = plain.clone();
        *file.pointer_mut(&at).expect("a place") = sample.pointer(&at).expect("a part").clone();
        let error = opens(&file).expect_err(&at);
        assert!(error.contains("a 14-bit control"), "{at}: {error}");
    }
}

/// 送り方の 1 つずつが断られる。ふつうの CC とノートは、版 53 のまま読める。
#[test]
fn each_way_alone_is_refused_in_an_older_version() {
    let with = |control: Value| {
        let mut file = without_history(&sample());
        file["version"] = json!(53);
        let mappings = file
            .pointer_mut("/payload/project/mappings")
            .expect("mappings");
        let first = mappings[0].clone();
        *mappings = json!([first]);
        mappings[0]["source"]["control"] = control;
        opens(&file)
    };
    with(json!({ "cc": 7 })).expect("a plain control");
    for way in ["cc14", "cc_twos", "cc_sign", "cc_offset"] {
        let error = with(json!({ way: 7 })).expect_err(way);
        assert!(error.contains("a 14-bit control"), "{way}: {error}");
    }
}
