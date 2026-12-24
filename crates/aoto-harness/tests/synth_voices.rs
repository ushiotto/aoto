//! 音源の部品 (`aoto_engine::synth`) に発音を足したら、決まりを確かめるテストにも足してあることを検査する。
//!
//! 発音 (`impl Voice for ...`) は音声スレッドで動き、プールが使い回す。確保をしないこと、
//! ブロックの切り方で出力が変わらないことは、発音ごとに確かめるしかない。

#![cfg(test)]

use std::fs;
use std::path::PathBuf;

/// 発音ごとに名前が載っていなければならないテストと、そこで確かめていること。
const REQUIRED: [(&str, &str); 2] = [
    (
        "tests/synth_realtime.rs",
        "メモリ確保をしないこと (`pool_never_allocates` に渡す)",
    ),
    (
        "tests/synth_pool.rs",
        "ブロックの切り方で出力が変わらないこと (`assert_partition_invariant` に渡す)",
    ),
];

fn engine() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../aoto-engine")
}

/// `src/synth/` の中で `Voice` を実装している型の名前。
fn voices() -> Vec<String> {
    let mut names = Vec::new();
    for entry in fs::read_dir(engine().join("src/synth")).expect("src/synth") {
        let source = fs::read_to_string(entry.expect("entry").path()).expect("source");
        for line in source.lines() {
            if let Some(rest) = line.strip_prefix("impl Voice for ") {
                let name: String = rest
                    .chars()
                    .take_while(|c| c.is_alphanumeric() || *c == '_')
                    .collect();
                names.push(name);
            }
        }
    }
    names.sort();
    names
}

#[test]
fn every_voice_is_covered_by_the_realtime_and_partition_tests() {
    let voices = voices();
    assert!(
        voices.len() >= 5,
        "src/synth から発音が見つからない ({voices:?})。`impl Voice for 型名` の書き方が変わったのなら、このテストの探し方を直す"
    );
    for (path, what) in REQUIRED {
        let test = fs::read_to_string(engine().join(path)).expect(path);
        for voice in &voices {
            assert!(
                test.contains(&format!("{voice}::new")),
                "発音 `{voice}` が crates/aoto-engine/{path} に載っていません。このテストは {what} を確かめます。`{voice}` も同じように足してください"
            );
        }
    }
}
