//! ランダムなテストが前に見つけた失敗 (`proptest-regressions`) が、いまも試されていること。
//!
//! proptest は、失敗の種を、テストの書いてあるファイルの場所から探す。テストを別のファイルへ動かすと、種は置き去りになり、
//! 何も言わずに使われなくなる。

#![cfg(test)]

use std::path::{Path, PathBuf};

const FOLDER: &str = "proptest-regressions";

/// `dir` の下の、種のファイル。
fn stored(dir: &Path, found: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).expect("a folder") {
        let path = entry.expect("an entry").path();
        let name = path.file_name().unwrap_or_default();
        if path.is_dir() {
            if name != "target" && name != "node_modules" {
                stored(&path, found);
            }
        } else if path.extension().is_some_and(|own| own == FOLDER)
            || path.extension().is_some_and(|own| own == "txt")
                && path.iter().any(|part| part == FOLDER)
        {
            found.push(path);
        }
    }
}

/// `seeds` を読むテストの場所になりうるファイル。proptest の `SourceParallel` の裏返し: `lib.rs` か `main.rs` のあるフォルダの隣の
/// `proptest-regressions` に、同じ形で並ぶ。どちらもなければ (`tests/x.rs`)、テストの隣の `x.proptest-regressions`。
fn sources(seeds: &Path) -> Vec<PathBuf> {
    if seeds.extension().is_some_and(|own| own == FOLDER) {
        return vec![seeds.with_extension("rs")];
    }
    let folder = seeds.ancestors().find(|own| own.ends_with(FOLDER));
    let folder = folder.expect("inside the folder of the seeds");
    let own = seeds.strip_prefix(folder).expect("inside");
    let beside = std::fs::read_dir(folder.parent().expect("a crate")).expect("a folder");
    let roots = beside.map(|entry| entry.expect("an entry").path());
    let roots = roots.filter(|dir| dir.join("lib.rs").is_file() || dir.join("main.rs").is_file());
    roots
        .map(|dir| dir.join(own).with_extension("rs"))
        .collect()
}

/// その種を読むテストがあるか。
fn is_read(seeds: &Path) -> bool {
    sources(seeds).iter().any(|source| {
        std::fs::read_to_string(source).is_ok_and(|text| {
            text.lines().any(|line| {
                line.trim_start()
                    .trim_start_matches("proptest::")
                    .starts_with("proptest!")
            })
        })
    })
}

#[test]
fn every_stored_failure_is_still_tried() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut found = Vec::new();
    stored(&root.join("crates"), &mut found);
    stored(&root.join("apps/desktop/src-tauri"), &mut found);
    // 何も見つけない検査は、いつも通る。
    assert!(found.len() > 20, "only {} files", found.len());
    let lost: Vec<String> = found
        .iter()
        .filter(|seeds| !is_read(seeds))
        .map(|seeds| {
            seeds
                .strip_prefix(&root)
                .unwrap_or(seeds)
                .display()
                .to_string()
        })
        .collect();
    assert!(
        lost.is_empty(),
        "\n前に見つけた失敗の種を、読むテストがありません:\n  {}\n\n\
         テスト (`proptest!`) を別のファイルへ動かしたら、種のファイルも、同じ形の場所へ `git mv` してください \
         (`src/a/b.rs` なら `proptest-regressions/a/b.txt`、`tests/x.rs` なら `tests/x.proptest-regressions`)。\n",
        lost.join("\n  ")
    );
}
