//! 1,024 拍より長い音のクリップの、プロジェクトファイルの形 (版 55)。

#![cfg(test)]

#[path = "common/contents.rs"]
mod contents;
#[path = "common/opening.rs"]
mod opening;

use aoto_cases::stored::fixture;
use aoto_core::{Command, Project, Track};
use contents::{json_of, without_history};
use opening::opens;
use serde_json::{json, Value};

fn sample() -> Value {
    serde_json::from_str(&fixture("v55-long_clips.aoto")).expect("json")
}

/// クリップの長さと、線の点の、いちばん遠いもの。
fn furthest(project: &Project) -> (f64, f64) {
    let clips = || project.tracks.iter().flat_map(Track::every_clip);
    let lines = clips().flat_map(|own| &own.envelopes);
    let beats = lines.flat_map(|own| own.points.iter().map(|point| point.beat));
    (
        clips().map(|own| own.length_beats).fold(0.0, f64::max),
        beats.fold(0.0, f64::max),
    )
}

/// いまのものも、取り消したものも、やり直すものも、保存して開いて、そのまま。上限までの長さと点が、どこかにある。
#[test]
fn long_clips_and_their_history_survive_saving_and_opening() {
    let mut session = opens(&sample()).expect("open");
    while session.dispatch(&Command::Redo).is_ok() {}
    let mut states = vec![session.project().clone()];
    while session.dispatch(&Command::Undo).is_ok() {
        states.push(session.project().clone());
    }
    assert!(states
        .iter()
        .any(|own| furthest(own) == (16_384.0, 16_384.0)));
    let mut back = opens(&json_of(&session)).expect("open");
    for wanted in states.iter().rev().skip(1) {
        back.dispatch(&Command::Redo).expect("redo");
        assert_eq!(back.project(), wanted);
    }
}

/// 長いものが、いまの状態・Undo・Redo のどれか 1 つにだけあっても、版 54 とは名乗れない。
#[test]
fn an_older_version_reads_only_short_clips() {
    let plain: Value = serde_json::from_str(&fixture("v54-ways.aoto")).expect("json");
    opens(&plain).expect("a file of version 54");
    let sample = sample();
    for at in ["project", "history/undo", "history/redo"] {
        let at = format!("/payload/{at}");
        let mut file = plain.clone();
        *file.pointer_mut(&at).expect("a place") = sample.pointer(&at).expect("a part").clone();
        let error = opens(&file).expect_err(&at);
        assert!(error.contains("longer than 1024 beats"), "{at}: {error}");
    }
}

/// 長さだけ、線の点だけ、履歴の長さの変更だけ、線の変更だけでも断られる。1,024 拍ちょうどと、曲の線の遠い点は、版 54 のまま読める。
#[test]
fn each_long_thing_alone_is_refused_in_an_older_version() {
    let point = |beat: f64| json!([{ "beat": beat, "value": 0.5, "shape": "hold" }]);
    let line = |beat: f64| json!({ "target": { "type": "track_mix", "param": "pan" }, "points": point(beat) });
    let with = |length: f64, own: f64, song: f64| {
        let mut file = without_history(&sample());
        file["version"] = json!(54);
        let track = file
            .pointer_mut("/payload/project/tracks/0")
            .expect("track");
        track.as_object_mut().expect("fields").remove("song");
        track["lines"] = json!([line(song)]);
        track["clips"][0]["length_beats"] = json!(length);
        track["clips"][0]["envelopes"] = json!([line(own)]);
        file
    };
    let short = with(1_024.0, 1_024.0, 5_000.0);
    opens(&short).expect("as long as it could be");
    let steps = |change: Value| {
        let mut file = short.clone();
        file["payload"]["history"]["undo"] = json!([{ "position": 1, "changes": [change] }]);
        file
    };
    let clip = short
        .pointer("/payload/project/tracks/0/clips/0/id")
        .expect("id")
        .clone();
    let length = json!({ "type": "clip_length", "track": 1, "scene": 1, "before": 1_025.0, "after": 1_024.0 });
    let target = line(0.0)["target"].clone();
    let drawn = json!({ "type": "envelope", "clip_id": clip, "target": target, "before": line(1_025.0), "after": line(1_024.0) });
    for (what, file) in [
        ("length", with(1_025.0, 0.0, 0.0)),
        ("point", with(4.0, 1_025.0, 0.0)),
        ("step of a length", steps(length)),
        ("step of a line", steps(drawn)),
    ] {
        let error = opens(&file).expect_err(what);
        assert!(error.contains("longer than 1024 beats"), "{what}: {error}");
    }
}
