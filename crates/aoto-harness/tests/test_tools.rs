//! テストの道具の写しを増やさない。
//!
//! 同じ道具を、テストのファイルごとに書き写すと、直すときに写しが残る (#392)。置き場を 1 つにして、ほかで書いたら、ここで落ちる。

#![cfg(test)]

use std::path::{Path, PathBuf};

/// `Files` (ディスクの操作の口) を実装してよいファイルと、その理由。
const DISKS: &[(&str, &str)] = &[
    (
        "crates/aoto-file/src/files.rs",
        "本物のディスクと、製品が使う包み",
    ),
    (
        "crates/aoto-props/src/lib.rs",
        "テストの身代わりを `Files` にする、ただ 1 つの実装 (`files!`)",
    ),
];

/// `line` が、`Files` の実装の始まりか。コメントは数えない。
fn implements_files(line: &str) -> bool {
    let line = line.trim_start();
    let named = line.split(" for ").next().unwrap_or_default();
    let own = named.rsplit([' ', ':', '>']).next();
    line.starts_with("impl") && line.contains(" for ") && own == Some("Files")
}

fn rust_files(root: &Path, dir: &Path, found: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(root.join(dir)).expect("a folder") {
        let name = dir.join(entry.expect("an entry").file_name());
        if root.join(&name).is_dir() {
            if !name.ends_with("target") {
                rust_files(root, &name, found);
            }
        } else if name.extension().is_some_and(|own| own == "rs") {
            found.push(name);
        }
    }
}

#[test]
fn stand_ins_for_the_disk_are_made_in_one_place() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut files = Vec::new();
    for dir in ["crates", "apps/desktop/src-tauri"] {
        rust_files(&root, Path::new(dir), &mut files);
    }
    let mut wrong = Vec::new();
    let mut used = Vec::new();
    for file in files {
        let text = std::fs::read_to_string(root.join(&file)).expect("a source file");
        let file = file.to_string_lossy().into_owned();
        let lines = (1..).zip(text.lines());
        for (number, _) in lines.filter(|(_, line)| implements_files(line)) {
            if DISKS.iter().any(|(own, _)| *own == file) {
                used.push(file.clone());
            } else {
                wrong.push(format!("{file}:{number}"));
            }
        }
    }
    assert!(
        wrong.is_empty(),
        "\n`Files` を、じかに実装しています:\n  {}\n\n\
         テストの身代わりは、`aoto_props::files!(名前);` と `impl aoto_props::Over for 名前` で作ってください。\
         変えたい操作だけを書けば、残りは本物のディスクが行います。\n\
         製品の包みなら、理由をつけて crates/aoto-harness/tests/test_tools.rs の DISKS に足してください。\n",
        wrong.join("\n  ")
    );
    for (own, _) in DISKS {
        assert!(
            used.iter().any(|file| file == own),
            "{own} には、もう `Files` の実装がありません。DISKS から消してください"
        );
    }
}

#[test]
fn every_way_to_write_the_implementation_is_found() {
    for found in [
        "impl Files for Slow {",
        "    impl Files for Slow {",
        "impl<F: Fn()> Files for Slow<F> {",
        "impl<A: Fn() -> std::io::Result<()>> Files for Slow<A> {",
        "impl aoto_file::Files for Slow {",
        "impl<F>Files for Slow<F>",
    ] {
        assert!(implements_files(found), "{found}");
    }
    for other in [
        "// impl Files for Slow {",
        "impl Over for Slow {",
        "impl HeldFiles for Slow {",
        "for file in Files for",
        "aoto_props::files!(Slow);",
    ] {
        assert!(!implements_files(other), "{other}");
    }
}
