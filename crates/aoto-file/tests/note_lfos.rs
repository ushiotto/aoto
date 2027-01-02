//! ノートの頭から始まる LFO の、プロジェクトファイルの形 (版 56)。

#![cfg(test)]

#[path = "common/contents.rs"]
mod contents;
#[path = "common/opening.rs"]
mod opening;

use aoto_cases::stored::fixture;
use aoto_core::{Command, LfoStart, Project};
use contents::{json_of, without_history};
use opening::opens;
use serde_json::{json, Value};

fn sample() -> Value {
    serde_json::from_str(&fixture("v56-note_lfos.aoto")).expect("json")
}

fn starts(project: &Project) -> Vec<LfoStart> {
    let lfos = project.tracks.iter().flat_map(|own| &own.lfos);
    lfos.map(|own| own.start).collect()
}

/// いまのものも、取り消したものも、やり直すものも、保存して開いて、そのまま。
#[test]
fn note_lfos_and_their_history_survive_saving_and_opening() {
    let mut session = opens(&sample()).expect("open");
    assert_eq!(
        starts(session.project()),
        [LfoStart::Note, LfoStart::Note, LfoStart::Track]
    );
    while session.dispatch(&Command::Redo).is_ok() {}
    let mut states = vec![session.project().clone()];
    while session.dispatch(&Command::Undo).is_ok() {
        states.push(session.project().clone());
    }
    let mut back = opens(&json_of(&session)).expect("open");
    for wanted in states.iter().rev().skip(1) {
        back.dispatch(&Command::Redo).expect("redo");
        assert_eq!(back.project(), wanted);
    }
}

/// いまの状態・Undo・Redo のどれか 1 つにだけあっても、版 55 とは名乗れない。`start` のない LFO と、ノートや配置の `start` は、読める。
#[test]
fn an_older_version_has_no_such_lfo() {
    let sample = sample();
    let mut plain = without_history(&sample);
    plain["version"] = json!(55);
    let lfos = "/payload/project/tracks/0/lfos";
    let with = plain.pointer(lfos).expect("lfos").clone();
    for lfo in plain
        .pointer_mut(lfos)
        .and_then(Value::as_array_mut)
        .expect("a list")
    {
        lfo.as_object_mut().expect("fields").remove("start");
    }
    let session = opens(&plain).expect("a file of version 55");
    assert_eq!(starts(session.project()), [LfoStart::Track; 3]);
    let mut files = vec![("project", plain.clone())];
    *files[0].1.pointer_mut(lfos).expect("lfos") = with;
    for side in ["undo", "redo"] {
        let mut file = plain.clone();
        let at = format!("/payload/history/{side}");
        *file.pointer_mut(&at).expect("a side") = sample.pointer(&at).expect("a side").clone();
        files.push((side, file));
    }
    for (what, file) in files {
        let error = opens(&file).expect_err(what);
        assert!(
            error.contains("an LFO has the field \"start\""),
            "{what}: {error}"
        );
    }
}
