//! ラックのマクロを動かす線の、プロジェクトファイルの形 (版 53)。

#![cfg(test)]

#[path = "common/contents.rs"]
mod contents;
#[path = "common/opening.rs"]
mod opening;

use aoto_cases::stored::fixture;
use aoto_core::{Command, Envelope, LineTarget, Project};
use contents::{json_of, without_history};
use opening::opens;
use serde_json::{json, Value};

fn sample() -> Value {
    serde_json::from_str(&fixture("v53-macro_lines.aoto")).expect("json")
}

/// マクロを動かす線の数: クリップのものと、曲 (マスターを含む) のもの。
fn moving(project: &Project) -> [usize; 2] {
    let clips = project.tracks.iter().flat_map(aoto_core::Track::every_clip);
    let of_clips = clips.flat_map(|own| &own.envelopes);
    let is_macro = |own: &&Envelope| matches!(own.target, LineTarget::Macro { .. });
    let song = project.song_lines().map(|(_, line)| line);
    [
        of_clips.filter(is_macro).count(),
        song.filter(is_macro).count(),
    ]
}

/// いまのものも、取り消したものも、やり直すものも、保存して開いて、そのまま。
#[test]
fn lines_of_macros_and_their_history_survive_saving_and_opening() {
    let mut session = opens(&sample()).expect("open");
    while session.dispatch(&Command::Redo).is_ok() {}
    let mut states = vec![session.project().clone()];
    while session.dispatch(&Command::Undo).is_ok() {
        states.push(session.project().clone());
    }
    let most = |at: usize| states.iter().map(|own| moving(own)[at]).max();
    assert!(most(0) > Some(1) && most(1) > Some(2));
    let mut back = opens(&json_of(&session)).expect("open");
    for wanted in states.iter().rev().skip(1) {
        back.dispatch(&Command::Redo).expect("redo");
        assert_eq!(back.project(), wanted);
    }
}

/// マクロの線が、いまの状態・Undo・Redo のどれか 1 つにだけあっても、版 52 とは名乗れない。
#[test]
fn an_older_version_has_no_line_of_a_macro() {
    let plain: Value = serde_json::from_str(&fixture("v52-bypassed.aoto")).expect("json");
    opens(&plain).expect("a file of version 52");
    let sample = sample();
    for at in ["project", "history/undo", "history/redo"] {
        let at = format!("/payload/{at}");
        let mut file = plain.clone();
        *file.pointer_mut(&at).expect("a place") = sample.pointer(&at).expect("a part").clone();
        let error = opens(&file).expect_err(&at);
        assert!(error.contains("a line that moves a macro"), "{at}: {error}");
    }
}

/// コントローラーの割り当ての先のマクロは、前からある。線がなければ、版 52 のまま読める。
#[test]
fn a_controller_on_a_macro_is_not_a_line() {
    let mut file = without_history(&sample());
    let project = file.pointer_mut("/payload/project").expect("a project");
    assert_eq!(project["mappings"][0]["target"]["type"], json!("macro"));
    // 線がなければ、項目ごと書かない。
    let bare = |host: &mut Value, lines: &str| {
        host.as_object_mut().expect("an object").remove(lines);
    };
    bare(&mut project["master"], "lines");
    for track in project["tracks"].as_array_mut().expect("tracks") {
        bare(track, "lines");
        for clip in track["clips"].as_array_mut().expect("clips") {
            if clip.is_object() {
                bare(clip, "envelopes");
            }
        }
    }
    file["version"] = json!(52);
    let session = opens(&file).expect("a file of version 52");
    assert_eq!(moving(session.project()), [0, 0]);
    assert_eq!(session.project().mappings.len(), 1);
}

/// マクロのない線は、壊れたファイル: 読み飛ばさない。
#[test]
fn a_line_of_a_macro_that_is_not_there_is_refused() {
    let mut file = without_history(&sample());
    let line = file
        .pointer_mut("/payload/project/tracks/0/lines/0/target/macro")
        .expect("a line");
    *line = json!(9_999);
    opens(&file).expect_err("no such macro");
}
