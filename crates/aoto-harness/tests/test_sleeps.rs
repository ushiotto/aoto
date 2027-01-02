//! アプリのテストで、決まった時間だけ眠るところ。
//!
//! 「これだけ待てば済んでいるはず」は、混んだ計算機では外れる: 試し聞きのテスト 2 つは、50 ミリ秒を待ってから確かめていて、
//! 忙しい仕事を 16 並べると、ほとんどいつも落ちた。待つなら、起きたことを尋ねながら待つ。
//!
//! 見るのは `apps/desktop/src-tauri/src` の、名前に `tests` の付くファイルとフォルダ。

#![cfg(test)]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

const SOURCES: &str = "apps/desktop/src-tauri/src";

/// 眠ってよいところ: ファイルと、その数と、眠っても結果が混みかたで変わらないわけ。
const SLEEPS: &[(&str, usize, &str)] = &[
    (
        "audio_tests/real_device.rs",
        1,
        "本物のデバイスを鳴らす (ふだんは走らない)",
    ),
    (
        "deck_tests.rs",
        4,
        "送る速さと、鳴らすブロックの長さ。遅れても、順番は同じ",
    ),
    ("job_tests.rs", 1, "起きたことを尋ねる間"),
    ("previews_tests.rs", 1, "起きたことを尋ねる間 (`Rig::wait`)"),
    (
        "recorder_tests.rs",
        2,
        "仕事を尋ねる間と、録音の時計を本物より速く進めないため",
    ),
    ("saving_tests.rs", 1, "頼み続ける間"),
    (
        "seeing_tests.rs",
        1,
        "まだ終わらないことを見る。長くても短くても、落ちるのは本当に終わったときだけ",
    ),
];

/// `found` (ファイルと、眠る数) の、表に合わないところ。
fn complaints(found: &BTreeMap<String, usize>, allowed: &[(&str, usize, &str)]) -> Vec<String> {
    let most = |file: &str| {
        allowed
            .iter()
            .find(|own| own.0 == file)
            .map_or(0, |own| own.1)
    };
    let more = found.iter().filter_map(|(file, count)| {
        let most = most(file);
        (*count > most).then(|| {
            format!(
                "{file}: 眠るところが {count} (表では {most})。決まった時間を待たずに、起きたことを尋ねながら待ってください \
                 (例: previews_tests.rs の `Rig::wait`)。眠っても結果が変わらないなら、表にわけを書いてください"
            )
        })
    });
    let fewer = allowed.iter().filter_map(|(file, most, _)| {
        let count = found.get(*file).copied().unwrap_or(0);
        (count < *most)
            .then(|| format!("{file}: 眠るところが {count} に減ったので、表も下げてください"))
    });
    more.chain(fewer).collect()
}

/// `dir` の下の、テストのファイルの、眠る数。名前は、`root` から。
fn measure(root: &Path, dir: &Path, found: &mut BTreeMap<String, usize>) {
    for entry in std::fs::read_dir(root.join(dir)).expect("a folder") {
        let name = dir.join(entry.expect("an entry").file_name());
        let path = root.join(&name);
        let shown = name.to_string_lossy().into_owned();
        if path.is_dir() {
            measure(root, &name, found);
        } else if shown.contains("tests") && name.extension().is_some_and(|own| own == "rs") {
            let text = std::fs::read_to_string(&path).expect("a source file");
            found.insert(shown, sleeps(&text));
        }
    }
}

fn sleeps(text: &str) -> usize {
    let code = text
        .lines()
        .filter(|line| !line.trim_start().starts_with("//"));
    code.map(|line| line.matches("sleep(").count()).sum()
}

#[test]
fn the_tests_of_the_app_wait_for_what_happened_and_not_for_a_time() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(SOURCES);
    let mut found = BTreeMap::new();
    measure(&root, Path::new(""), &mut found);
    // 何も見つけない検査は、いつも通る。
    assert!(found.len() > 30, "only {} files", found.len());
    let wrong = complaints(&found, SLEEPS);
    assert_eq!(
        wrong.len(),
        0,
        "\n{SOURCES} のテストの眠りかたが、表に合いません:\n  {}\n\n\
         表は crates/aoto-harness/tests/test_sleeps.rs の SLEEPS です。\n",
        wrong.join("\n  ")
    );
}

#[test]
fn a_new_sleep_is_told_and_so_is_one_that_went() {
    let told = |count: usize| {
        let found = BTreeMap::from([("own_tests.rs".to_owned(), count)]);
        complaints(&found, &[("own_tests.rs", 1, "")]).join("")
    };
    assert_eq!(told(1), "");
    assert!(told(2).contains("眠るところが 2 (表では 1)"));
    assert!(told(0).contains("表も下げて"));
    assert_eq!(
        sleeps("// sleep(1)\n    std::thread::sleep(REST);\nthread::sleep(A); sleep(B)"),
        3
    );
}
