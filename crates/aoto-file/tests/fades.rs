//! 曲の配置のフェード (版 46 から) のある、プロジェクトファイルの形 (#305)。

#![cfg(test)]

#[path = "common/opening.rs"]
mod opening;

use aoto_cases::stored::fixture;
use aoto_file::format::CURRENT_VERSION;
use opening::opens;
use serde_json::{json, Value};

const PARTS: [&str; 3] = ["project", "history/undo", "history/redo"];

fn sample() -> Value {
    serde_json::from_str(&fixture("v46-fades.aoto")).expect("json")
}

/// `value` の中の、フェードの項目すべてに `act` をする。
fn each_fade(value: &mut Value, act: &mut dyn FnMut(&mut serde_json::Map<String, Value>)) {
    match value {
        Value::Object(fields) => {
            if fields.contains_key("fade_in") || fields.contains_key("fade_out") {
                act(fields);
            }
            fields.values_mut().for_each(|own| each_fade(own, act));
        }
        Value::Array(items) => items.iter_mut().for_each(|own| each_fade(own, act)),
        _ => {}
    }
}

fn fades(file: &mut Value, part: &str) -> usize {
    let mut count = 0;
    let own = file.pointer_mut(&format!("/payload/{part}")).expect("part");
    each_fade(own, &mut |_| count += 1);
    count
}

/// 見本には、いまの状態にも、Undo と Redo にも、フェードがある。
#[test]
fn the_sample_holds_fades_in_the_state_and_on_both_sides_of_the_history() {
    let mut sample = sample();
    assert!(sample["version"].as_u64().expect("a version") <= CURRENT_VERSION);
    opens(&sample).expect("opens");
    for part in PARTS {
        assert!(fades(&mut sample, part) > 0, "{part}");
    }
}

/// どこか 1 か所にだけフェードが残っていても、版 45 とは名乗れない。
#[test]
fn a_fade_anywhere_needs_version_46() {
    for kept in PARTS {
        let mut file = sample();
        for part in PARTS.iter().filter(|part| **part != kept) {
            let own = file.pointer_mut(&format!("/payload/{part}")).expect("part");
            each_fade(own, &mut |fields| {
                fields.remove("fade_in");
                fields.remove("fade_out");
            });
        }
        file["version"] = json!(45);
        let error = opens(&file).expect_err("ない形");
        assert!(error.contains("has a fade"), "{kept}: {error}");
    }
}

/// 入りきらない長さ、ちょうどの tick ではない長さ、負の長さ、ノートの配置のフェードは読まない。
#[test]
fn a_fade_that_does_not_fit_is_refused() {
    let spoiled = |to: Value| {
        let mut file = sample();
        let own = file.pointer_mut("/payload/project").expect("project");
        each_fade(own, &mut |fields| {
            fields.insert("fade_in".to_owned(), to.clone());
        });
        opens(&file)
    };
    for wrong in [
        json!(1_000.0),
        json!(0.1),
        json!(-1.0),
        json!("1"),
        json!(null),
    ] {
        spoiled(wrong.clone()).expect_err(&wrong.to_string());
    }
    let mut song: Value = serde_json::from_str(&fixture("v45-split.aoto")).expect("json");
    song["version"] = json!(46);
    opens(&song).expect("as it is");
    let own = song.pointer_mut("/payload/project/tracks/0/song/0");
    own.expect("a placement")["fade_in"] = json!(0.5);
    let error = opens(&song).expect_err("notes");
    assert!(error.contains("plays a sound"), "{error}");
}
