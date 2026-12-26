//! 版 6 で増えたもの (トラックのストリップとマスター) の、版 5 からの補い方と、断り方。
//! 上げたファイルの音が 1 ビットも変わらないことは `aoto-harness/tests/migrated_audio.rs`。

#![cfg(test)]

use aoto_core::{Command, Master, Session, Strip};
use aoto_file::format::decode;
use serde_json::{json, Value};

const V5: &str = include_str!("fixtures/v5-history.aoto");
const V6: &str = include_str!("fixtures/v6-mixer.aoto");

/// `text` の `pointer` の場所の値を `edit` したもの。
fn edited(text: &str, pointer: &str, edit: impl FnOnce(&mut Value)) -> String {
    let mut file: Value = serde_json::from_str(text).expect("json");
    edit(file.pointer_mut(pointer).expect(pointer));
    file.to_string()
}

fn refusal(text: &str) -> String {
    decode(text).expect_err("must be refused").to_string()
}

/// いまのトラックにも、履歴の中のトラック (Undo・Redo で戻ってくるもの) にも、版 5 と同じ音の値が入る。
#[test]
fn a_version_5_file_gets_a_neutral_strip_on_every_track_including_those_in_the_history() {
    let mut session: Session = decode(V5).expect("decode");
    let neutral = |session: &Session| {
        let project = session.project();
        assert_eq!(project.master, Master::default());
        for track in &project.tracks {
            let strip = Strip {
                volume_db: 0.0,
                pan: 0.0,
                muted: false,
                soloed: false,
                armed: false,
                monitor: aoto_core::Monitor::Off,
            };
            assert_eq!(track.strip, strip, "{}", track.name);
        }
        project.tracks.len()
    };
    let mut counts = vec![neutral(&session)];
    while session.dispatch(&Command::Undo).is_ok() {
        counts.push(neutral(&session));
    }
    while session.dispatch(&Command::Redo).is_ok() {
        counts.push(neutral(&session));
    }
    assert!(counts.contains(&0) && counts.contains(&3), "{counts:?}");
}

/// 版 5 と書いてあるのに版 6 の形が入っているファイルは、既定値で上書きせずに断る。
#[test]
fn a_version_5_file_that_already_holds_mixer_state_is_refused_and_not_overwritten() {
    let strip =
        json!({"volume_db": -6.0, "pan": 0.0, "muted": true, "soloed": false, "armed": false});
    let at_project = edited(V5, "/payload/project", |project| {
        project["master"] = json!({"volume_db": -3.0});
    });
    assert!(refusal(&at_project).contains("/project/master"));
    let at_track = edited(V5, "/payload/project/tracks/1", |track| {
        track["strip"] = strip.clone();
    });
    assert!(refusal(&at_track).contains("/project/tracks/1/strip"));
    let in_history = edited(V5, "/payload/history/undo/3/changes/0/value", |track| {
        track["strip"] = strip;
    });
    assert!(refusal(&in_history).contains("/history/undo/3/changes/0/value/strip"));
    let change = edited(V5, "/payload/history/undo/3/changes/0", |change| {
        *change = json!({"type": "master_volume", "before": 0.0, "after": -3.0});
    });
    assert!(refusal(&change).contains("master_volume"));
}

/// `text` をファイルとして開く (中身の検査まで通す)。断られた理由。
fn refused_file(name: &str, text: &str) -> String {
    let file = format!("aoto-file-mixer-{name}-{}.aoto", std::process::id());
    let path = std::env::temp_dir().join(file);
    std::fs::write(&path, text).expect("write");
    let result = aoto_file::load(&path);
    let _ = std::fs::remove_file(&path);
    result.expect_err("must be refused").to_string()
}

/// コマンドでは作れない値は、いまの版のファイルに書いてあっても断る。足りない項目を既定値で補わない。
#[test]
fn a_mixer_value_no_command_can_make_is_refused() {
    let strip = "/payload/project/tracks/0/strip";
    for (pointer, field, value, reason) in [
        (strip, "volume_db", json!(6.5), "between -70 and 6 dB"),
        (strip, "volume_db", json!(-70.5), "between -70 and 6 dB"),
        (strip, "pan", json!(1.01), "between -1 and 1"),
        (strip, "muted", json!(1), "boolean"),
        (
            "/payload/project/master",
            "volume_db",
            json!(7.0),
            "between -70 and 6 dB",
        ),
    ] {
        let text = edited(V6, pointer, |target| target[field] = value.clone());
        let error = refused_file(field, &text);
        assert!(
            error.contains(reason),
            "{pointer}/{field} = {value}: {error}"
        );
    }
    let missing = edited(V6, strip, |strip| {
        strip.as_object_mut().expect("strip").remove("soloed");
    });
    assert!(refused_file("missing", &missing).contains("soloed"));
}
