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

/// proptest が、テストのファイル `source` の種を探す場所 (`SourceParallel`)。上へたどって最初に `lib.rs` か `main.rs` のあるフォルダの、
/// 隣の `proptest-regressions` に、同じ形で並ぶ。`root` までのどこにもなければ (`tests/x.rs`)、テストの隣の `x.proptest-regressions`。
fn place(root: &Path, source: &Path) -> PathBuf {
    let above = source.ancestors().skip(1);
    let mut above = above.take_while(|dir| dir.starts_with(root));
    let top = above.find(|dir| dir.join("lib.rs").is_file() || dir.join("main.rs").is_file());
    match top.and_then(|top| Some((top.parent()?, source.strip_prefix(top).ok()?))) {
        Some((beside, own)) => beside.join(FOLDER).join(own).with_extension("txt"),
        None => source.with_extension(FOLDER),
    }
}

/// `seeds` を読むつもりのテストになりうるファイル。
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

/// ランダムなテストのあるファイルか。
fn tries(source: &Path) -> bool {
    std::fs::read_to_string(source).is_ok_and(|text| {
        text.lines().any(|line| {
            line.trim_start()
                .trim_start_matches("proptest::")
                .starts_with("proptest!")
        })
    })
}

/// その種が読まれないなら、そのわけ。
fn lost(root: &Path, seeds: &Path) -> Option<String> {
    let sources = sources(seeds);
    let mut tried = sources.iter().filter(|source| tries(source)).peekable();
    let short = |path: &Path| {
        path.strip_prefix(root)
            .unwrap_or(path)
            .display()
            .to_string()
    };
    let Some(first) = tried.peek().map(|source| place(root, source)) else {
        return Some(format!("{}: 読むテストがない", short(seeds)));
    };
    let read = tried.any(|source| place(root, source) == seeds);
    (!read).then(|| format!("{}: 正しい場所は {}", short(seeds), short(&first)))
}

/// `main.rs` のあるフォルダのテストの隣に置いた種は、読まれない: 並びのフォルダを指して落ちる。
#[test]
fn seeds_beside_a_test_that_looks_elsewhere_are_lost() {
    let folder = aoto_cases::Folder::new("stored-failures");
    let root: &Path = folder.as_ref();
    let write = |path: &str, text: &str| {
        let path = root.join(path);
        std::fs::create_dir_all(path.parent().expect("a folder")).expect("a folder");
        std::fs::write(&path, text).expect("write");
        path
    };
    write("a/tests/durable/main.rs", "mod journal;");
    let random = format!("{}! {{}}", "proptest");
    write("a/tests/durable/journal.rs", &random);
    write("a/tests/alone.rs", &random);
    let beside = write("a/tests/durable/journal.proptest-regressions", "cc 1");
    let why = lost(root, &beside).expect("lost");
    assert!(
        why.ends_with("a/tests/proptest-regressions/journal.txt"),
        "{why}"
    );
    for read in [
        "a/tests/proptest-regressions/journal.txt",
        "a/tests/alone.proptest-regressions",
    ] {
        assert_eq!(lost(root, &write(read, "cc 1")), None, "{read}");
    }
    for unread in [
        "a/tests/proptest-regressions/alone.txt",
        "a/tests/gone.proptest-regressions",
    ] {
        assert!(lost(root, &write(unread, "cc 1")).is_some(), "{unread}");
    }
}

#[test]
fn every_stored_failure_is_still_tried() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut found = Vec::new();
    stored(&root.join("crates"), &mut found);
    stored(&root.join("apps/desktop/src-tauri"), &mut found);
    // 何も見つけない検査は、いつも通る。
    assert!(found.len() > 20, "only {} files", found.len());
    let lost: Vec<String> = found.iter().filter_map(|own| lost(&root, own)).collect();
    assert!(
        lost.is_empty(),
        "\n前に見つけた失敗の種が、試されていません:\n  {}\n\n\
         テスト (`proptest!`) を別のファイルへ動かしたら、種のファイルも、同じ形の場所へ `git mv` してください \
         (`src/a/b.rs` なら `proptest-regressions/a/b.txt`、`tests/x.rs` なら `tests/x.proptest-regressions`、\
         `main.rs` のある `tests/a/b.rs` なら `tests/proptest-regressions/b.txt`)。\n",
        lost.join("\n  ")
    );
}
