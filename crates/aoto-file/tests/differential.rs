//! 版 4 までのファイルを、版 4 を最後に読み書きした aoto (`10aa0b8`) と同じように受け付け、同じように断ること。
//!
//! 版 4 → 5 の手順は履歴を作り直すので、作り直したあとの検査だけでは、版 4 の aoto が断っていたファイルを通してしまう
//! (独立レビュー #85: 前とあとが同じ値の `track_settings` は、範囲の外でも、その時点の状態と違っていても消えた。
//! 版 5 の形の中身に版 4 と書いたファイルも読めた)。ここでは、見本と、見本を 1 か所ずつ書き換えたファイル ([`cases`]) を
//! いまの aoto で開き、版 4 の aoto の答え (`tests/fixtures/v4-verdicts.tsv`) と比べる。
//!
//! # 答えの作り方
//!
//! 版 4 の aoto は、もう `main` にはないが、コミットから作り直せる。場合を足した・変えたときは、答えも作り直す:
//!
//! ```sh
//! git worktree add /tmp/aoto-v4 10aa0b8 && (cd /tmp/aoto-v4 && cargo build -p aoto-cli)
//! AOTO_DIFFERENTIAL_DUMP=/tmp/aoto-cases cargo test -p aoto-file --test differential
//! AOTO=/tmp/aoto-v4/target/debug/aoto CASES=/tmp/aoto-cases sh crates/aoto-file/tests/fixtures/verdicts.sh
//! ```
//!
//! `verdicts.sh` は、場合ごとに版 4 の aoto の `show` を実行して、開けたかどうかを書く。**手で書き換えない。**

#![cfg(test)]

use std::collections::BTreeMap;
use std::path::PathBuf;

use serde_json::{json, Value};

const MAX_COUNTER: u64 = (1 << 53) - 1;

fn fixture(name: &str) -> Value {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(format!("{name}.aoto"));
    let text = std::fs::read_to_string(path).expect("fixture");
    serde_json::from_str(&text).expect("json")
}

/// 版 4 の音作りの項目ごとに: 範囲の外の値、範囲の中の別の値。
fn field_values() -> Vec<(&'static str, Value, Value)> {
    vec![
        ("name", json!(7), json!("Other")),
        ("gain_db", json!(99.0), json!(1.25)),
        ("drive_db", json!(-1.0), json!(7.5)),
        ("crush_bits", json!(17), json!(3)),
        ("crush_rate_hz", json!(10.0), json!(1234.5)),
        ("cutoff_hz", json!(-1.0), json!(555.5)),
        ("resonance", json!(2.0), json!(0.25)),
        ("instrument", json!("piano"), json!("hat")),
        ("distortion", json!("soft"), json!("clip")),
        ("filter", json!("notch"), json!("highpass")),
    ]
}

/// 見本 `name` (版 4) を 1 か所ずつ書き換えたファイル。
fn mutations(name: &str, out: &mut Vec<(String, String)>) {
    let file = fixture(name);
    let mut add =
        |case: String, file: &Value| out.push((format!("{name}.{case}"), file.to_string()));

    // 履歴の `track_settings` の、前とあと。同じ値にする (違いがないので、版 5 の変更にならない) / 片方だけ変える。
    for side in ["undo", "redo"] {
        let entries = file["payload"]["history"][side]
            .as_array()
            .expect("entries");
        for (entry_index, entry) in entries.iter().enumerate() {
            let changes = entry["changes"].as_array().expect("changes");
            for (change_index, change) in changes.iter().enumerate() {
                if change["type"] != "track_settings" {
                    continue;
                }
                let at = format!("/payload/history/{side}/{entry_index}/changes/{change_index}");
                for (field, outside, inside) in field_values() {
                    for (kind, value) in [("outside", &outside), ("inside", &inside)] {
                        for sides in [&["before", "after"][..], &["before"], &["after"]] {
                            let mut edited = file.clone();
                            for side in sides {
                                let pointer = format!("{at}/{side}/{field}");
                                *edited.pointer_mut(&pointer).expect("field") = value.clone();
                            }
                            let sides = sides.join("+");
                            let case = format!("{side}{entry_index}.{field}.{kind}.{sides}");
                            add(case, &edited);
                        }
                    }
                }
                // 設定値に、版 4 にない項目。項目が足りない。
                let mut extra = file.clone();
                extra.pointer_mut(&at).expect("change")["before"]["pan"] = json!(0.5);
                add(format!("{side}{entry_index}.unknown-field"), &extra);
                let mut missing = file.clone();
                let settings = missing.pointer_mut(&format!("{at}/after")).expect("after");
                settings
                    .as_object_mut()
                    .expect("settings")
                    .remove("cutoff_hz");
                add(format!("{side}{entry_index}.missing-field"), &missing);
                // 別のトラックを指す。
                for track in [0, 2, 9] {
                    let mut moved = file.clone();
                    moved.pointer_mut(&at).expect("change")["track"] = json!(track);
                    add(format!("{side}{entry_index}.track-{track}"), &moved);
                }
            }
        }
    }

    // いまのプロジェクトのトラックの値。
    for (field, outside, inside) in field_values() {
        for (kind, value) in [("outside", outside), ("inside", inside)] {
            let mut edited = file.clone();
            edited["payload"]["project"]["tracks"][0][field] = value;
            add(format!("project.{field}.{kind}"), &edited);
        }
    }

    // 次に配る ID と revision。
    let counters = [
        ("zero", 0),
        ("too-small", 5),
        ("below-the-limit", MAX_COUNTER - 1),
        ("at-the-limit", MAX_COUNTER),
        ("after-the-limit", MAX_COUNTER + 1),
        ("past-the-limit", MAX_COUNTER + 2),
        ("u64-max", u64::MAX),
    ];
    for (case, value) in counters {
        let mut edited = file.clone();
        edited["payload"]["next_id"] = json!(value);
        add(format!("next-id.{case}"), &edited);
        let mut edited = file.clone();
        edited["payload"]["revision"] = json!(value);
        add(format!("revision.{case}"), &edited);
    }

    // 版の番号だけを書き換える。封筒を外す。
    for version in 1..=3 {
        let mut relabelled = file.clone();
        relabelled["version"] = json!(version);
        add(format!("as-version-{version}"), &relabelled);
    }
    add("bare".to_owned(), &file["payload"]);
}

/// 比べるファイル: (名前, 中身)。
fn cases() -> Vec<(String, String)> {
    let mut out = Vec::new();
    for version in 0..=4 {
        for name in ["early", "history"] {
            let name = format!("v{version}-{name}");
            out.push((name.clone(), fixture(&name).to_string()));
        }
    }
    mutations("v4-early", &mut out);
    mutations("v4-history", &mut out);
    // 版 5 の中身に、古い版の番号を書く。封筒を外す。
    for name in ["v5-early", "v5-history"] {
        let file = fixture(name);
        for version in 1..=4 {
            let mut relabelled = file.clone();
            relabelled["version"] = json!(version);
            out.push((
                format!("{name}.as-version-{version}"),
                relabelled.to_string(),
            ));
        }
        out.push((format!("{name}.bare"), file["payload"].to_string()));
    }
    out
}

/// 版 4 の aoto の答え: 名前 → 開けたか。
fn verdicts() -> BTreeMap<String, bool> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/v4-verdicts.tsv");
    let text = std::fs::read_to_string(path).expect("verdicts");
    text.lines()
        .map(|line| {
            let (name, verdict) = line.split_once('\t').expect("name<TAB>verdict");
            let accepted = match verdict.split('\t').next() {
                Some("accepted") => true,
                Some("refused") => false,
                other => panic!("{name}: {other:?}"),
            };
            (name.to_owned(), accepted)
        })
        .collect()
}

fn open(name: &str, text: &str) -> Result<aoto_core::Session, String> {
    let path = std::env::temp_dir().join(format!(
        "aoto-file-differential-{}-{name}.aoto",
        std::process::id()
    ));
    std::fs::write(&path, text).expect("write");
    let result = aoto_file::load(&path).map_err(|error| error.to_string());
    let _ = std::fs::remove_file(&path);
    result
}

#[test]
fn files_up_to_version_4_are_accepted_and_refused_exactly_as_version_4_did() {
    let cases = cases();
    if let Some(directory) = std::env::var_os("AOTO_DIFFERENTIAL_DUMP") {
        let directory = PathBuf::from(directory);
        std::fs::create_dir_all(&directory).expect("directory");
        for (name, text) in &cases {
            std::fs::write(directory.join(format!("{name}.aoto")), text).expect("write");
        }
    }
    let verdicts = verdicts();
    let names: Vec<&String> = cases.iter().map(|(name, _)| name).collect();
    let recorded: Vec<&String> = verdicts.keys().collect();
    let mut sorted = names.clone();
    sorted.sort();
    assert!(
        sorted == recorded,
        "場合の一覧と、版 4 の aoto の答え (tests/fixtures/v4-verdicts.tsv) が合いません。\
         答えを作り直してください (このファイルの先頭の手順)。手では書き換えません"
    );

    let mut differing = Vec::new();
    let (mut accepted, mut refused) = (0, 0);
    for (name, text) in &cases {
        let expected = verdicts[name];
        match (open(name, text), expected) {
            (Ok(_), true) => accepted += 1,
            (Err(_), false) => refused += 1,
            (Ok(_), false) => differing.push(format!("{name}: 版 4 は断ったのに、開けました")),
            (Err(error), true) => {
                differing.push(format!("{name}: 版 4 は開けたのに、断りました: {error}"));
            }
        }
    }
    assert!(differing.is_empty(), "{}", differing.join("\n"));
    // 場合が、どちらかに偏っていないこと (書き換えが的を外して、全部が同じ答えになっていないこと)。
    assert!(accepted >= 30 && refused >= 300, "{accepted} / {refused}");
}
