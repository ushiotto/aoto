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

/// WAV の見出しを書いてよいファイルと、その理由。
const HEADERS: &[(&str, &str)] = &[
    ("crates/aoto-audiofile/src/writer.rs", "製品の書き手"),
    ("crates/aoto-cases/src/wav.rs", "テストの音声ファイル"),
    (
        "crates/aoto-harness/tests/golden_audio.rs",
        "比べるために残してある、前の書き出し",
    ),
];

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// `line` が、WAV の見出しを書くか。読んで確かめるだけの `RIFF` は数えない。
fn writes_a_header(line: &str) -> bool {
    !line.trim_start().starts_with("//") && line.contains("WAVEfmt")
}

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

/// `found` に当たる行のある場所が、`allowed` だけか。違えば、`instead` (どう書けばよいか) を言って落ちる。
fn only_in(allowed: &[(&str, &str)], found: fn(&str) -> bool, instead: &str) {
    let root = root();
    let mut files = Vec::new();
    for dir in ["crates", "apps/desktop/src-tauri"] {
        rust_files(&root, Path::new(dir), &mut files);
    }
    let mut wrong = Vec::new();
    let mut used = Vec::new();
    for file in files {
        let text = std::fs::read_to_string(root.join(&file)).expect("a source file");
        let file = file.to_string_lossy().into_owned();
        // このファイルにあるのは、探すものの見本。
        if file == "crates/aoto-harness/tests/test_tools.rs" {
            continue;
        }
        let lines = (1..).zip(text.lines());
        for (number, _) in lines.filter(|(_, line)| found(line)) {
            if allowed.iter().any(|(own, _)| *own == file) {
                used.push(file.clone());
            } else {
                wrong.push(format!("{file}:{number}"));
            }
        }
    }
    assert!(
        wrong.is_empty(),
        "\n決まった場所の外にあります:\n  {}\n\n{instead}\n\
         ほかの場所にも要るなら、理由をつけて crates/aoto-harness/tests/test_tools.rs の表に足してください。\n",
        wrong.join("\n  ")
    );
    for (own, _) in allowed {
        assert!(
            used.iter().any(|file| file == own),
            "{own} には、もうありません。表から消してください"
        );
    }
}

#[test]
fn stand_ins_for_the_disk_are_made_in_one_place() {
    only_in(
        DISKS,
        implements_files,
        "テストの身代わりは、`aoto_props::files!(名前);` と `impl aoto_props::Over for 名前` で作ってください。\
         変えたい操作だけを書けば、残りは本物のディスクが行います。",
    );
}

#[test]
fn the_header_of_a_wav_is_written_in_one_place() {
    only_in(
        HEADERS,
        writes_a_header,
        "テストの音声ファイルは、`aoto_cases::wav(Shape::MONO, &data)` で作ってください。",
    );
}

/// clippy は、いちばん近い `clippy.toml` だけを読む。1 つに書き忘れると、そのクレートだけ検査が抜ける。
#[test]
fn every_crate_makes_the_folders_of_its_tests_in_one_place() {
    let root = root();
    let mut configs = vec![root.join("clippy.toml")];
    let crates = std::fs::read_dir(root.join("crates")).expect("the crates");
    let crates = crates.map(|own| own.expect("an entry").path());
    let own = crates.chain([root.join("apps/desktop/src-tauri")]);
    configs.extend(
        own.map(|own| own.join("clippy.toml"))
            .filter(|own| own.exists()),
    );
    assert!(configs.len() > 5, "{configs:?}");
    for config in configs {
        let text = std::fs::read_to_string(&config).expect("clippy.toml");
        let banned = text.lines().map(str::trim_start);
        let mut banned = banned.filter(|line| !line.starts_with('#'));
        assert!(
            banned.any(|line| line.contains("\"std::env::temp_dir\"")),
            "{}: disallowed-methods に std::env::temp_dir がありません。ルートの clippy.toml から写してください",
            config.display()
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
