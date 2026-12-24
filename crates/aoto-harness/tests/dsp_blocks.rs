//! エフェクトの部品 (`aoto_engine::dsp`) が、どれも 3 つの検査の対象になっていることを検査する。
//!
//! 部品は音声スレッドで動くので、「メモリ確保をしない」「ブロックの切り方で出力が変わらない・出力が有限」
//! 「約束した音になっている」を、型ごとにテストで確かめる。新しい型を足したのにテストを足し忘れると、ここが落ちる。

#![cfg(test)]

use std::collections::BTreeSet;
use std::fs;
use std::path::PathBuf;

/// 部品のテスト。どのファイルも、`src/dsp/` の公開の型すべてを名前で使っていなければならない。
const GUARDS: [(&str, &str); 3] = [
    (
        "dsp_realtime.rs",
        "処理と設定変更を `assert_no_alloc` の中で呼ぶテストを足してください",
    ),
    (
        "dsp_properties.rs",
        "`check` / `check_processor` で、ブロックの切り方と有限性の性質テストを足してください",
    ),
    (
        "dsp_contract.rs",
        "その型が約束する音 (応答・時間・範囲) を数値で確かめるテストを足してください",
    ),
];

fn engine() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../aoto-engine")
}

/// `source` に、識別子として `name` が現れるか (ほかの名前の一部としてではなく)。
fn mentions(source: &str, name: &str) -> bool {
    source
        .split(|c: char| !(c.is_alphanumeric() || c == '_'))
        .any(|word| word == name)
}

/// `src/dsp/` で `pub struct` として宣言された型の名前。
fn public_types() -> BTreeSet<String> {
    let mut names = BTreeSet::new();
    for entry in fs::read_dir(engine().join("src/dsp")).expect("crates/aoto-engine/src/dsp") {
        let path = entry.expect("entry").path();
        let source = fs::read_to_string(&path).expect("read source");
        for line in source.lines() {
            if let Some(rest) = line.strip_prefix("pub struct ") {
                let name: String = rest
                    .chars()
                    .take_while(|c| c.is_alphanumeric() || *c == '_')
                    .collect();
                names.insert(name);
            }
        }
    }
    names
}

#[test]
fn every_dsp_block_is_covered_by_all_three_guards() {
    let types = public_types();
    assert!(
        types.contains("Biquad") && types.len() >= 14,
        "crates/aoto-engine/src/dsp から型を読み取れていません: {types:?}"
    );
    let mut problems = Vec::new();
    for (file, fix) in GUARDS {
        let path = engine().join("tests").join(file);
        let source =
            fs::read_to_string(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
        for name in &types {
            if !mentions(&source, name) {
                problems.push(format!(
                    "aoto_engine::dsp::{name} が crates/aoto-engine/tests/{file} に出てきません。{fix}"
                ));
            }
        }
    }
    assert!(problems.is_empty(), "\n{}", problems.join("\n"));
}
