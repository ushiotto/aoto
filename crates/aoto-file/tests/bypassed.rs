//! まるごとバイパスしたラックの、プロジェクトファイルの形 (版 52)。

#![cfg(test)]

#[path = "common/contents.rs"]
mod contents;
#[path = "common/opening.rs"]
mod opening;

use aoto_cases::stored::fixture;
use aoto_core::{Command, Project};
use contents::{json_of, without_history};
use opening::opens;
use serde_json::{json, Value};

fn sample() -> Value {
    serde_json::from_str(&fixture("v52-bypassed.aoto")).expect("json")
}

/// 切ってあるラックの数。
fn off(project: &Project) -> usize {
    let racks = project.racks().flat_map(|(_, racks)| racks);
    racks.filter(|own| own.bypassed).count()
}

/// いまのものも、取り消したものも、やり直すものも、保存して開いて、そのまま。
#[test]
fn bypassed_racks_and_their_history_survive_saving_and_opening() {
    let mut session = opens(&sample()).expect("open");
    while session.dispatch(&Command::Redo).is_ok() {}
    let mut states = vec![session.project().clone()];
    while session.dispatch(&Command::Undo).is_ok() {
        states.push(session.project().clone());
    }
    assert!(states.iter().map(off).max() > Some(1));
    let mut back = opens(&json_of(&session)).expect("open");
    for wanted in states.iter().rev().skip(1) {
        back.dispatch(&Command::Redo).expect("redo");
        assert_eq!(back.project(), wanted);
    }
}

/// 切ったラックが、いまの状態・Undo・Redo のどれか 1 つにだけあっても、版 51 とは名乗れない。どこにもなければ、版 51 のまま読める。
#[test]
fn an_older_version_has_no_bypassed_rack() {
    let plain: Value = serde_json::from_str(&fixture("v51-tempos.aoto")).expect("json");
    opens(&plain).expect("a file of version 51");
    let sample = sample();
    for at in ["project", "history/undo", "history/redo"] {
        let at = format!("/payload/{at}");
        let mut file = plain.clone();
        *file.pointer_mut(&at).expect("a place") = sample.pointer(&at).expect("a part").clone();
        let error = opens(&file).expect_err(&at);
        assert!(error.contains("a rack can be bypassed"), "{at}: {error}");
    }
}

/// デバイスのバイパスは、前からある。ラックと一緒にあっても、版 51 のまま読める。
#[test]
fn a_bypassed_device_in_a_rack_is_not_a_bypassed_rack() {
    let mut file = without_history(&sample());
    let mut racks = 0;
    for at in ["/payload/project/tracks/0", "/payload/project/master"] {
        let host = file.pointer_mut(at).expect("a host");
        for rack in host["racks"].as_array_mut().into_iter().flatten() {
            rack.as_object_mut().expect("a rack").remove("bypassed");
            racks += 1;
        }
        for device in host["devices"].as_array_mut().expect("devices") {
            if device["kind"] != "instrument" {
                device["bypassed"] = json!(true);
            }
        }
    }
    assert!(racks > 1, "{racks}");
    file["version"] = json!(51);
    let session = opens(&file).expect("a file of version 51");
    assert_eq!(off(session.project()), 0);
}
