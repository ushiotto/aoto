//! クレートの層を検査する。依存を足すと、ここの表に載っていなければ失敗する。
//! 層の考え方は docs/architecture.md にある。

#![cfg(test)]

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::process::Command;

use serde_json::Value;

/// 各クレートが (通常の依存として) 使ってよいもの。
/// dev-dependencies は、層をさかのぼるものだけを止める (`tests_do_not_reach_up_the_layers`)。
///
/// 下の層ほど持てるものが少ない。ここに足す前に、その依存が本当にその層の仕事かを考える:
/// - `aoto-core` は状態と Command だけ。I/O・スレッド・UI のクレートを入れない。
/// - `aoto-engine` は `aoto-core` と、計画を音声スレッドに渡す待たない列 (`rtrb`) だけに依存する。
///   音声スレッドで動くので I/O のクレートを入れない。
/// - `aoto-app` はファイルの読み書きまで。スレッド・音声デバイス・ウィンドウのクレートを入れない。
/// - `aoto-cli` と `aoto-desktop` は `aoto-file` に依存しない。文書を開く・変える・保存するのは
///   `aoto-app` (`App::execute`、`execute_on_file`) に頼む。
/// - GUI (`tauri` など) と音声デバイス (`cpal`) は `aoto-desktop` だけ。
const ALLOWED: &[(&str, &[&str])] = &[
    (
        "aoto-core",
        &["clap", "proptest", "serde", "thiserror", "ts-rs"],
    ),
    ("aoto-audiofile", &["thiserror"]),
    ("aoto-midifile", &["thiserror"]),
    ("aoto-engine", &["aoto-core", "rtrb", "serde"]),
    (
        "aoto-file",
        // sha2: ファイルの中身の同一性 (長さと SHA-256)。計算だけで、I/O を持たない。
        // rustix: 開いたフォルダを基準にしたファイル操作 (openat・renameat・unlinkat、「なければ作る」置き換え、
        // F_FULLFSYNC)。std には、フォルダのハンドルを基準にする口がない。`unsafe` なしで呼べる。
        // aoto-audiofile: 取り込む音声ファイルのヘッダーの検査 (同じ検査を 2 つ持たない)。
        &[
            "aoto-audiofile",
            "aoto-core",
            "rustix",
            "serde",
            "serde_json",
            "sha2",
            "thiserror",
        ],
    ),
    (
        "aoto-ipc",
        &[
            "aoto-core",
            "proptest",
            "serde",
            "serde_json",
            "thiserror",
            "ts-rs",
        ],
    ),
    (
        "aoto-app",
        &["aoto-core", "aoto-file", "aoto-ipc", "thiserror"],
    ),
    (
        "aoto-cli",
        &[
            "aoto-app",
            "aoto-audiofile",
            "aoto-core",
            "aoto-engine",
            "aoto-ipc",
            "clap",
            "serde_json",
            "thiserror",
        ],
    ),
    (
        "aoto-desktop",
        &[
            "aoto-app",
            "aoto-core",
            "aoto-engine",
            "aoto-ipc",
            "cpal",
            "serde",
            "serde_json",
            "tauri",
            "tauri-plugin-dialog",
        ],
    ),
    (
        "aoto-harness",
        &["aoto-core", "aoto-engine", "serde", "serde_json"],
    ),
];

/// `aoto-core` の依存のうち、feature を有効にしたときだけ入るもの (CLI、型生成、テスト用のコマンド生成器)。
const CORE_OPTIONAL: &[&str] = &["clap", "proptest", "ts-rs"];

fn metadata() -> Value {
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let output = Command::new(cargo)
        .args(["metadata", "--format-version", "1", "--no-deps"])
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .expect("run cargo metadata");
    assert!(
        output.status.success(),
        "cargo metadata failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).expect("cargo metadata prints JSON")
}

fn text<'a>(value: &'a Value, key: &str) -> &'a str {
    value[key]
        .as_str()
        .unwrap_or_else(|| panic!("`{key}` is missing in {value}"))
}

fn packages(metadata: &Value) -> &[Value] {
    metadata["packages"].as_array().expect("packages")
}

/// 通常の依存 (dev でも build でもないもの)。
fn normal_dependencies(package: &Value) -> impl Iterator<Item = &Value> {
    package["dependencies"]
        .as_array()
        .expect("dependencies")
        .iter()
        .filter(|dependency| dependency["kind"].is_null())
}

#[test]
fn crates_depend_only_on_what_their_layer_allows() {
    let metadata = metadata();
    let mut problems = Vec::new();
    for package in packages(&metadata) {
        let name = text(package, "name");
        let Some((_, allowed)) = ALLOWED.iter().find(|(member, _)| *member == name) else {
            problems.push(format!(
                "{name}: 新しいクレートです。どの層かを docs/architecture.md に書き、\
                 crates/aoto-harness/tests/layering.rs の ALLOWED に足してください"
            ));
            continue;
        };
        for dependency in normal_dependencies(package) {
            let dependency = text(dependency, "name");
            if !allowed.contains(&dependency) {
                problems.push(format!(
                    "{name} -> {dependency}: この層で使ってよい依存の表にありません。\
                     もっと上の層 (aoto-cli / aoto-desktop) に置けないか考え、\
                     本当に必要なら ALLOWED と docs/architecture.md を更新してください"
                ));
            }
        }
    }
    assert!(problems.is_empty(), "\n{}", problems.join("\n"));

    let members: BTreeSet<&str> = packages(&metadata)
        .iter()
        .map(|p| text(p, "name"))
        .collect();
    let listed: BTreeSet<&str> = ALLOWED.iter().map(|(name, _)| *name).collect();
    assert_eq!(
        members, listed,
        "ALLOWED に、もうないクレートが残っています"
    );
}

/// `upper` が `lower` に (通常の依存を何段かたどって) 依存してよいか。
fn may_depend_on(upper: &str, lower: &str) -> bool {
    ALLOWED
        .iter()
        .find(|(member, _)| *member == upper)
        .is_some_and(|(_, allowed)| {
            allowed
                .iter()
                .any(|dependency| *dependency == lower || may_depend_on(dependency, lower))
        })
}

#[test]
fn tests_do_not_reach_up_the_layers() {
    let metadata = metadata();
    let mut problems = Vec::new();
    for package in packages(&metadata) {
        let name = text(package, "name");
        let dev_dependencies = package["dependencies"]
            .as_array()
            .expect("dependencies")
            .iter()
            .filter(|dependency| dependency["kind"] == "dev")
            .map(|dependency| text(dependency, "name"));
        for dependency in dev_dependencies {
            if may_depend_on(dependency, name) {
                problems.push(format!(
                    "{name} -> {dependency} (dev-dependency): {dependency} は {name} より上の層です。\
                     下の層のテストから上の層を使わないでください。\
                     クレートをまたぐテストは crates/aoto-harness/tests/ に置きます \
                     (コマンドの生成器は aoto_core::strategies にあります)。\
                     テストを移し、{name} の Cargo.toml の [dev-dependencies] から {dependency} を消してください"
                ));
            }
        }
    }
    assert!(problems.is_empty(), "\n{}", problems.join("\n"));
}

#[test]
fn the_core_needs_no_cli_or_ui_crate_unless_a_feature_asks_for_it() {
    let metadata = metadata();
    let core = packages(&metadata)
        .iter()
        .find(|package| text(package, "name") == "aoto-core")
        .expect("aoto-core");
    for dependency in normal_dependencies(core) {
        let name = text(dependency, "name");
        assert_eq!(
            dependency["optional"].as_bool(),
            Some(CORE_OPTIONAL.contains(&name)),
            "aoto-core -> {name}: {CORE_OPTIONAL:?} だけが optional (feature つき) の依存です"
        );
    }
}

#[test]
fn every_crate_inherits_the_workspace_lints() {
    let metadata = metadata();
    for package in packages(&metadata) {
        let manifest = PathBuf::from(text(package, "manifest_path"));
        let toml = std::fs::read_to_string(&manifest).expect("read Cargo.toml");
        assert!(
            toml.contains("[lints]\nworkspace = true"),
            "{}: `[lints]` / `workspace = true` がありません。\
             これがないと、ルートの Cargo.toml の lint が効きません",
            manifest.display()
        );
    }
}
