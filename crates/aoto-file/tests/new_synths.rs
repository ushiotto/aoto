//! ウェーブテーブル (版 42 から) とアナログ (版 43 から) の音源のある、プロジェクトファイルの形 (#48)。

#![cfg(test)]

use std::path::Path;

use aoto_core::{Command, Session};
use aoto_file::format::decode;
use serde_json::{json, Value};

fn dir() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures")
}

fn fixture(name: &str) -> String {
    std::fs::read_to_string(dir().join(name)).expect(name)
}

fn json_of(text: &str) -> Value {
    serde_json::from_str(text).expect("json")
}

fn opens(file: &Value) -> Result<Session, String> {
    let session = decode(&file.to_string()).map_err(|error| error.to_string())?;
    aoto_file::validation::validate(&session).map_err(|error| error.to_string())?;
    Ok(session)
}

/// シンセ 1 つ: 入った版、名前、設定の頭と数、断る値。
struct Added {
    version: u32,
    name: &'static str,
    prefix: &'static str,
    count: usize,
    wrong: fn() -> Vec<(&'static str, Value)>,
}

const ADDED: [Added; 2] = [
    Added {
        version: 42,
        name: "wavetable",
        prefix: "wt_",
        count: 7,
        wrong: || {
            vec![
                ("wt_position", json!(1.5)),
                ("wt_warp", json!(-0.1)),
                ("wt_amount", json!(-1.01)),
                ("wt_table", json!("saw")),
                ("wt_decay_ms", json!(0)),
                ("wt_sustain", Value::Null),
            ]
        },
    },
    Added {
        version: 43,
        name: "analog",
        prefix: "an_",
        count: 17,
        wrong: || {
            vec![
                ("an_wave1", json!("square")),
                ("an_filter", json!("off")),
                ("an_semi2", json!(0.5)),
                ("an_width", json!(0.0)),
                ("an_cutoff_hz", json!(19.0)),
                ("an_resonance", json!(1.01)),
                ("an_drive_db", json!(-1.0)),
                ("an_amount", json!(97.0)),
                ("an_sustain", Value::Null),
            ]
        },
    },
];

/// 音源の、`prefix` で始まる設定を外す。外した数を返す。
fn strip(value: &mut Value, prefix: &str) -> usize {
    match value {
        Value::Object(fields) => {
            let before = fields.len();
            fields.retain(|name, _| !name.starts_with(prefix));
            let own = before - fields.len();
            let inside = fields.values_mut().map(|own| strip(own, prefix));
            own + inside.sum::<usize>()
        }
        Value::Array(items) => items.iter_mut().map(|own| strip(own, prefix)).sum(),
        _ => 0,
    }
}

/// 前の版のどの見本も開き、同じスクリプトの次の版の見本と同じものになる。違うのは、版の番号と、増えた設定の既定値だけ。
#[test]
fn files_of_the_version_before_only_gain_the_defaults() {
    for added in &ADDED {
        let (before, now) = (added.version - 1, added.version);
        let mut seen = 0;
        for entry in std::fs::read_dir(dir()).expect("fixtures") {
            let name = entry.expect("entry").file_name();
            let name = name.to_str().expect("a name").to_owned();
            let Some(rest) = name.strip_prefix(&format!("v{before}-")) else {
                continue;
            };
            let (old, new) = (fixture(&name), fixture(&format!("v{now}-{rest}")));
            let opened = |text: &str| decode(text).expect("a file");
            assert_eq!(opened(&old), opened(&new), "{name}");
            let mut new = json_of(&new);
            assert_eq!(strip(&mut new, added.prefix) % added.count, 0, "{name}");
            new["version"] = json!(before);
            assert_eq!(new, json_of(&old), "{name}");
            seen += 1;
        }
        assert!(seen > 30, "{seen}");
    }
}

/// 見本は、端から端まで Undo と Redo ができる。
#[test]
fn every_step_of_the_samples_can_be_undone_and_redone() {
    for Added { version, name, .. } in &ADDED {
        let sample = json_of(&fixture(&format!("v{version}-{name}.aoto")));
        let mut session = opens(&sample).expect("open");
        let shown = session.project().clone();
        let mut undone = 0;
        while session.dispatch(&Command::Undo).is_ok() {
            undone += 1;
        }
        assert!(undone >= 20 && session.project().tracks.is_empty());
        for _ in 0..undone {
            session.dispatch(&Command::Redo).expect("redo");
        }
        assert_eq!(*session.project(), shown);
    }
}

/// 新しいシンセは、前の版とは名乗れない。範囲の外の値と、知らない選択肢は断る。
#[test]
fn a_new_synth_needs_its_version_and_is_checked() {
    for added in &ADDED {
        let sample = json_of(&fixture(&format!("v{}-{}.aoto", added.version, added.name)));
        let told = format!("the {} synth", added.name);
        let mut old = sample.clone();
        old["version"] = json!(added.version - 1);
        assert!(opens(&old).expect_err("refused").contains(&told));
        // 設定を外して名乗っても、選んだ段が残っていれば分かる。
        strip(&mut old, added.prefix);
        let error = opens(&old).expect_err("refused");
        assert!(error.contains(&told), "{error}");
        for (key, value) in (added.wrong)() {
            let mut file = sample.clone();
            file["payload"]["project"]["tracks"][0]["devices"][0][key] = value.clone();
            assert!(opens(&file).is_err(), "{key} {value}");
        }
    }
}
