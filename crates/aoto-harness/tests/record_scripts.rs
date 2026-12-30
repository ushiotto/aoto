//! 記録を書き直すスクリプト (`scripts/update-*.sh`) は、書くテストを 1 つだけ、完全な名前で選んで実行する。
//!
//! 同じバイナリのテストは並んで走る。ほかのテストも一緒に走らせると、書き直す前の記録を読んで落ちることがある (#105)。

#![cfg(test)]

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

/// 記録を書き直すときだけ立てる環境変数の、名前の始まり。
const PREFIXES: [&str; 2] = ["AOTO_UPDATE_", "AOTO_RECORD_"];

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn read(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

fn entries(dir: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(dir)
        .unwrap_or_else(|error| panic!("{}: {error}", dir.display()))
        .map(|entry| entry.expect("entry").path())
        .collect()
}

/// アプリ本体と `crates/` のクレート。
fn packages() -> Vec<PathBuf> {
    let mut found = entries(&root().join("crates"));
    found.push(root().join("apps/desktop/src-tauri"));
    found.retain(|dir| dir.join("Cargo.toml").is_file());
    found
}

fn is_record_env(name: &str) -> bool {
    PREFIXES.iter().any(|prefix| name.starts_with(prefix))
}

/// `source` が `var_os(…)` / `var(…)` で読む、記録を書き直すための環境変数。引数は、文字列か、同じファイルの定数。
fn record_envs(source: &str, file: &str) -> Vec<String> {
    ["env::var_os(", "env::var("]
        .iter()
        .flat_map(|call| source.split(call).skip(1))
        .filter_map(|rest| {
            let argument = rest.split(')').next()?.trim();
            let literal = if argument.starts_with('"') {
                argument
            } else {
                file.split(&format!("const {argument}: &str = "))
                    .nth(1)?
                    .split(';')
                    .next()?
            };
            let name = literal.trim_matches('"');
            is_record_env(name).then(|| name.to_owned())
        })
        .collect()
}

/// `dir` の中の、すべての `.rs`。フォルダの中のフォルダも見る。
fn sources(dir: &Path) -> Vec<PathBuf> {
    entries(dir)
        .into_iter()
        .flat_map(|path| {
            if path.is_dir() {
                sources(&path)
            } else if path.extension().is_some_and(|extension| extension == "rs") {
                vec![path]
            } else {
                Vec::new()
            }
        })
        .collect()
}

/// `path` (クレートのフォルダからの位置) のテストを選ぶ、`cargo test` の引数と、テストの名前の頭に付くモジュール。
///
/// `src/a/b.rs` は `a::b::`。`tests/a.rs` と `tests/a/main.rs` は、テスト `a` の根。`tests/a/b.rs` は、その中の `b::`。
fn place_of(path: &str) -> (String, String) {
    let mut parts: Vec<&str> = path.trim_end_matches(".rs").split('/').collect();
    let folder = parts.remove(0);
    let target = if folder == "tests" {
        format!(" --test {}", parts.remove(0))
    } else {
        String::new()
    };
    if matches!(parts.last(), Some(&("main" | "lib" | "mod"))) {
        parts.pop();
    }
    // 名前のうしろにも `::` が付くように、空の名前を足してつなぐ。
    if !parts.is_empty() {
        parts.push("");
    }
    (target, parts.join("::"))
}

/// 1 つのファイルの、書くテストを実行する行。`package` はクレートの名前、`path` はクレートのフォルダからの位置。
fn commands_for(package: &str, path: &str, file: &str) -> Vec<String> {
    let (target, module) = place_of(path);
    let mut commands = Vec::new();
    for test in file.split("\n#[test]\n").skip(1) {
        let body = test.split("\n}\n").next().unwrap_or(test);
        let name = body
            .split("fn ")
            .nth(1)
            .and_then(|rest| rest.split('(').next())
            .expect("a test has a name");
        for env in record_envs(body, file) {
            commands.push(format!(
                "{env}=1 cargo test -q -p {package}{target} -- --exact {module}{name}"
            ));
        }
    }
    assert_eq!(
        commands.len(),
        record_envs(file, file).len(),
        "{package}/{path}: 記録を書き直すための環境変数は、`#[test]` の関数の中で直接読んでください \
         (どのテストが書くかを、crates/aoto-harness/tests/record_scripts.rs が見分けられるように)"
    );
    commands
}

/// リポジトリの中の、記録を書くテストを実行する行すべて。
fn expected() -> BTreeSet<String> {
    let mut commands = BTreeSet::new();
    for package in packages() {
        let manifest = read(&package.join("Cargo.toml"));
        let name = manifest
            .lines()
            .find_map(|line| line.strip_prefix("name = "))
            .expect("the package name")
            .trim_matches('"');
        for folder in ["src", "tests"] {
            let folder = package.join(folder);
            if !folder.is_dir() {
                continue;
            }
            for path in sources(&folder) {
                let within = path.strip_prefix(&package).expect("inside the package");
                let within = within.to_string_lossy();
                commands.extend(commands_for(name, &within, &read(&path)));
            }
        }
    }
    commands
}

/// スクリプトの中の、記録を書き直す行 (コメントは除く)。
fn written_in(script: &str) -> impl Iterator<Item = String> + '_ {
    script
        .lines()
        .map(str::trim)
        .filter(|line| !line.starts_with('#') && PREFIXES.iter().any(|name| line.contains(name)))
        .map(str::to_owned)
}

#[test]
fn a_rewriting_run_names_exactly_the_one_test_that_writes_the_record() {
    let expected = expected();
    assert!(!expected.is_empty(), "記録を書くテストが見つかりません");
    let written: BTreeSet<String> = entries(&root().join("scripts"))
        .iter()
        .filter(|path| path.extension().is_some_and(|extension| extension == "sh"))
        .flat_map(|path| written_in(&read(path)).collect::<Vec<_>>())
        .collect();
    let list = |lines: Vec<&String>| {
        lines
            .iter()
            .map(|line| format!("  {line}"))
            .collect::<Vec<_>>()
            .join("\n")
    };
    assert!(
        written == expected,
        "\n記録を書き直す実行は、書くテスト 1 つだけを `-- --exact <名前>` で選びます。\
         ほかのテストが一緒に走ると、書き直す前の記録を読んで落ちます。\n\
         全部のテストは、スクリプトの次の行で (環境変数なしで) 確かめてください。\n\n\
         scripts/ から消す行:\n{}\n\nscripts/ に書く行:\n{}\n",
        list(written.difference(&expected).collect()),
        list(expected.difference(&written).collect()),
    );
}

#[test]
fn the_writing_tests_are_found_by_literal_and_by_constant() {
    // 自分のファイルの検査に数えられないように、呼び出しの名前を組み立てる。
    let read_env = |argument: &str| format!("    std::env::{}({argument});\n", "var_os");
    let file = format!(
        "const SWITCH: &str = \"AOTO_UPDATE_A\";\n\n#[test]\nfn writes_a() {{\n{}}}\n\n\
         #[test]\nfn reads() {{\n}}\n\n#[test]\nfn writes_b() {{\n{}}}\n",
        read_env("SWITCH"),
        read_env("\"AOTO_RECORD_B\"")
    );
    assert_eq!(
        commands_for("some-crate", "tests/some.rs", &file),
        [
            "AOTO_UPDATE_A=1 cargo test -q -p some-crate --test some -- --exact writes_a",
            "AOTO_RECORD_B=1 cargo test -q -p some-crate --test some -- --exact writes_b",
        ]
    );
    assert_eq!(
        commands_for("some-crate", "src/inner.rs", &file)[0],
        "AOTO_UPDATE_A=1 cargo test -q -p some-crate -- --exact inner::writes_a"
    );
}

#[test]
fn a_test_is_named_by_the_folders_it_lies_in() {
    let place = |path: &str| {
        let (target, module) = place_of(path);
        format!("{target}|{module}")
    };
    assert_eq!(place("src/inner.rs"), "|inner::");
    assert_eq!(place("src/outer/inner.rs"), "|outer::inner::");
    assert_eq!(place("src/outer/mod.rs"), "|outer::");
    assert_eq!(place("src/main.rs"), "|");
    assert_eq!(place("tests/some.rs"), " --test some|");
    assert_eq!(place("tests/some/main.rs"), " --test some|");
    assert_eq!(place("tests/some/part.rs"), " --test some|part::");
}
