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
/// - `aoto-engine` は `aoto-core` と、読み込んだ音 (`aoto-pcm`) と、計画を音声スレッドに渡す待たない列 (`rtrb`) だけに依存する。
///   音声スレッドで動くので I/O のクレートを入れない。
/// - `aoto-app` はファイルの読み書きまで。スレッド・音声デバイス・ウィンドウのクレートを入れない。
/// - `aoto-cli` と `aoto-desktop` は `aoto-file` に依存しない。文書を開く・変える・保存するのは
///   `aoto-app` (`App::execute`、`execute_on_file`) に頼む。
/// - GUI (`tauri` など) と音声デバイス (`cpal`)、MIDI の機器 (`coremidi`) は `aoto-desktop` だけ。
const ALLOWED: &[(&str, &[&str])] = &[
    (
        "aoto-core",
        &["clap", "proptest", "serde", "thiserror", "ts-rs"],
    ),
    // テストだけが使う (`[dev-dependencies]` にだけ書く)。どの層の表にも足さない。
    ("aoto-cases", &["proptest"]),
    // これも、テストだけが使う: ディスクの身代わり。`Files` を知るので、aoto-file の上。
    ("aoto-props", &["aoto-file"]),
    ("aoto-audiofile", &["thiserror"]),
    ("aoto-midifile", &["thiserror"]),
    // 読み込んだ音 (デコード済みのサンプル) と、その置き場。置く側 (aoto-file、aoto-app) と鳴らす側 (aoto-engine) の
    // 両方が使うので、どちらでもないところに置く。
    ("aoto-pcm", &["aoto-core"]),
    ("aoto-engine", &["aoto-core", "aoto-pcm", "rtrb", "serde"]),
    // 録音の列と、位置・欠け・周の計算。デバイスもファイルも持たないので、macOS でなくても通しで確かめられる。
    // 待たない列 (`rtrb`) は、aoto-engine と同じ理由。
    ("aoto-recording", &["aoto-core", "rtrb"]),
    (
        "aoto-file",
        // sha2: ファイルの中身の同一性 (長さと SHA-256)。計算だけで、I/O を持たない。
        // rustix: 開いたフォルダを基準にしたファイル操作 (openat・renameat・unlinkat、「なければ作る」置き換え、
        // F_FULLFSYNC)。std には、フォルダのハンドルを基準にする口がない。`unsafe` なしで呼べる。
        // aoto-audiofile: 取り込む音声ファイルのヘッダーの検査 (同じ検査を 2 つ持たない)。
        // icu_normalizer: 文字の正規化 (NFC)。表と計算だけで、I/O を持たない。
        &[
            "aoto-audiofile",
            "aoto-core",
            "aoto-pcm",
            "icu_normalizer",
            "rustix",
            "serde",
            "serde_json",
            "sha2",
            "thiserror",
        ],
    ),
    (
        "aoto-ipc",
        // rustix: この利用者の番号 (ほかの利用者のソケットに、版を名乗らない)。
        &[
            "aoto-core",
            "proptest",
            "rustix",
            "serde",
            "serde_json",
            "thiserror",
            "ts-rs",
        ],
    ),
    (
        "aoto-app",
        // aoto-engine と aoto-audiofile: 音の書き出し (`exports.rs`)。画面からも CLI からも同じ仕事として頼まれ、ファイルを
        // 壊さずに置き換え、いまの文書と比べるので、両方から使うこの層に置く。鳴らす (音声スレッドとデバイスを持つ) のは
        // aoto-desktop だけ。
        &[
            "aoto-audiofile",
            "aoto-core",
            "aoto-engine",
            "aoto-file",
            "aoto-ipc",
            "aoto-midifile",
            "aoto-pcm",
            "aoto-recording",
            "thiserror",
        ],
    ),
    (
        "aoto-cli",
        &[
            "aoto-app",
            "aoto-core",
            "aoto-ipc",
            "clap",
            "serde",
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
            "aoto-pcm",
            // 録音の、コールバックが持つ側と、書く側。
            "aoto-recording",
            // MIDI の入力。届いたバイト列をそのまま渡し、抜けた知らせも届く。
            "coremidi",
            "cpal",
            // 書き出しを、音声のスレッドより後に回す (QoS の列)。`unsafe` なしで呼べる。
            "dispatch2",
            // 弾いた音を音声スレッドへ渡す、待たない列。
            "rtrb",
            "serde",
            "serde_json",
            "tauri",
            "tauri-plugin-dialog",
        ],
    ),
    (
        "aoto-harness",
        &[
            "aoto-core",
            "aoto-engine",
            "aoto-pcm",
            "serde",
            "serde_json",
        ],
    ),
];

/// 下の層の `tests/` からも使ってよい、テストだけのクレート。下の層のすぐ上にあり、もっと上の層は持ち込まない ([`ALLOWED`])。
/// 製品には入らない: どの層の表にもないので、通常の依存にはできない。
const PROPS: &str = "aoto-props";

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
            if dependency != PROPS && may_depend_on(dependency, name) {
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

/// テスト用の生成器 (`strategies`) は、コマンドを通らずにプロジェクトを変えられる (`RackSeed::place`)。あるのは feature `proptest` の
/// ときだけなので、どのクレートも、製品になる依存では有効にしない。だから、アプリと CLI のビルドでは、名前もない。
#[test]
fn no_product_crate_turns_on_the_test_generators() {
    let metadata = metadata();
    for package in packages(&metadata) {
        let name = text(package, "name");
        let defaults = package["features"]["default"].as_array();
        let defaults = defaults.into_iter().flatten();
        let asked = normal_dependencies(package).flat_map(|dependency| {
            let features = dependency["features"].as_array().expect("features");
            features.iter()
        });
        let on = defaults.chain(asked).filter_map(Value::as_str);
        let on: Vec<&str> = on.filter(|own| own.contains("proptest")).collect();
        assert!(
            on.is_empty(),
            "{name}: {on:?} は、テスト用の生成器を製品に入れます。[dev-dependencies] でだけ有効にしてください"
        );
    }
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

/// 生成した TypeScript の型の置き場は、`apps/desktop/src/bindings` だけ。`scripts/gen-types.sh` を通さずに
/// (`TS_RS_EXPORT_DIR` なしで) `export_bindings` を動かすと、ts-rs はクレートの中に `bindings/` を作る。
/// そのまま紛れ込むと、直されない写しが残る (#392)。
#[test]
fn generated_types_live_in_one_place_only() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut folders = vec![root.join("crates"), root.join("apps/desktop/src-tauri")];
    let mut strays = Vec::new();
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(&folder).expect("folder") {
            let path = entry.expect("entry").path();
            if path.is_dir() {
                if !path.ends_with("target") {
                    folders.push(path);
                }
            } else if path.extension().is_some_and(|own| own == "ts") {
                strays.push(path);
            }
        }
    }
    assert!(
        strays.is_empty(),
        "TypeScript のファイルが、Rust の側にあります: {strays:?}。\n\
         消して、型は scripts/gen-types.sh で作ってください (置き場は apps/desktop/src/bindings だけ)。"
    );
}

/// ディスクから名前を外してよいコードと、その理由。音声を消してよいかを決めるのは、`removal.rs` だけ。
const REMOVALS: [(&str, &str); 5] = [
    (
        "crates/aoto-cases/src/folder.rs",
        "テストが自分で作ったフォルダ (製品には入らない)",
    ),
    (
        "crates/aoto-file/src/dir.rs",
        "許し (removal::Permit) を受け取る、いちばん下の操作",
    ),
    (
        "crates/aoto-file/src/removal.rs",
        "消してよいかを確かめて、許しを作る",
    ),
    ("crates/aoto-ipc/src/server.rs", "自分のソケット"),
    (
        "apps/desktop/src-tauri/src/private_file.rs",
        "自分の設定ファイルと、前回のプロジェクトの記録の、書きかけ",
    ),
];

/// ディスクから名前を外す、std と rustix の呼び方。
const REMOVING_CALLS: [&str; 4] = ["remove_file", "remove_dir", "unlinkat", "fs::unlink"];

/// ファイルの名前を付け替えてよいコードと、その理由。何を・どこへ付け替えてよいかを決めるのは、`moves.rs` だけ。
const RENAMES: [(&str, &str); 6] = [
    ("crates/aoto-file/src/dir.rs", "いちばん下の操作"),
    (
        "crates/aoto-file/src/files.rs",
        "操作の口 (Files) と、本物のディスク",
    ),
    (
        "crates/aoto-props/src/lib.rs",
        "テストの、ディスクの身代わり。頼まれたものを、下に渡すだけ",
    ),
    (
        "crates/aoto-props/src/told.rs",
        "触ったところを知らせる身代わりが、本物に渡す",
    ),
    (
        "crates/aoto-file/src/moves.rs",
        "付け替える前とあとに、動かしたものが、思ったとおりのファイルかを確かめる",
    ),
    (
        "apps/desktop/src-tauri/src/private_file.rs",
        "自分の設定ファイルと、前回のプロジェクトの記録",
    ),
];

/// ファイルの名前を付け替える、std・rustix・`Files` の呼び方。
const RENAMING_CALLS: [&str; 4] = ["fs::rename", "renameat", ".rename(", ".relocate("];

/// フォルダを直に開いてよいコードと、その理由。ほかは、ディスクの口 (`Files::open_folder`) を通す: 通さないと、テストの身代わりに見えず、
/// アプリの錠の中で開いていても、数えられない。
const OPENS: [(&str, &str); 14] = [
    ("crates/aoto-file/src/dir.rs", "いちばん下の操作"),
    (
        "crates/aoto-file/src/files.rs",
        "操作の口 (Files) の、本物のディスク",
    ),
    (
        "crates/aoto-file/src/assets/bringing.rs",
        "開いてあるフォルダの中の、隔離のフォルダ。準備の中 (錠の外)",
    ),
    (
        "crates/aoto-file/src/assets/original.rs",
        "取り込むもとのファイルのフォルダ。準備の中 (錠の外)",
    ),
    (
        "crates/aoto-file/src/quarantine.rs",
        "開いてあるフォルダの中の、隔離のフォルダ。片付けと戻すときだけ",
    ),
    (
        "crates/aoto-file/src/bundle.rs",
        "書き出しの行き先。準備の中 (錠の外)",
    ),
    (
        "crates/aoto-file/src/library.rs",
        "利用者のライブラリ。仕事の中 (錠の外)",
    ),
    (
        "crates/aoto-file/src/moves.rs",
        "動かしたものが、思ったとおりのフォルダか",
    ),
    ("crates/aoto-file/src/removal.rs", "消してよいフォルダか"),
    ("crates/aoto-file/src/own.rs", "aoto の設定の場所"),
    ("crates/aoto-file/src/recovery.rs", "復旧用の記録の場所"),
    ("crates/aoto-file/src/takes.rs", "録ったものの置き場"),
    (
        "crates/aoto-file/src/sounds/source.rs",
        "利用者の音のフォルダを読む口",
    ),
    (
        "crates/aoto-file/src/sounds/walk.rs",
        "利用者の音のフォルダをたどる。仕事の中 (錠の外)",
    ),
];

/// フォルダを開く、`Dir` の呼び方。
const OPENING_CALLS: [&str; 5] = [
    "Dir::open",
    "rustix::fs::open(",
    ".enter_exactly(",
    ".enter(Path",
    ".source.enter(",
];

/// パスのファイルを直に開く・見る・たどってよいコードと、その理由。ほかは、ディスクの口 (`Files::open_file`・`metadata`・`real_path`) を通す:
/// 通さないと、錠の中で触っていても、`aoto-app/tests/assets/touches.rs` が数えられない。
const LOOKS: [(&str, &str); 16] = [
    (
        "crates/aoto-file/src/files.rs",
        "操作の口 (Files) の、本物のディスク",
    ),
    (
        "crates/aoto-file/src/own.rs",
        "aoto の設定の場所。利用者のドライブにはない",
    ),
    ("crates/aoto-file/src/setting.rs", "aoto の設定の場所"),
    ("crates/aoto-file/src/recovery.rs", "復旧用の記録の場所"),
    ("crates/aoto-app/src/recovery.rs", "復旧用の記録の場所"),
    (
        "crates/aoto-file/src/library.rs",
        "選んだライブラリの場所。仕事の中 (錠の外)",
    ),
    (
        "crates/aoto-file/src/assets/original.rs",
        "取り込むもとのファイル。準備の中 (錠の外)",
    ),
    (
        "crates/aoto-file/src/sounds/mod.rs",
        "足す音のフォルダ。仕事の中 (錠の外)",
    ),
    (
        "crates/aoto-file/src/lib.rs",
        "ファイルがあるか (load_or_default)。CLI のファイルモードだけ",
    ),
    (
        "crates/aoto-app/src/document.rs",
        "ProjectFile。CLI のファイルモードだけで、錠はない",
    ),
    (
        "crates/aoto-app/src/on_file/rounds.rs",
        "CLI のファイルモードだけで、錠はない",
    ),
    (
        "apps/desktop/src-tauri/src/reopening.rs",
        "起動のとき、前回のプロジェクトが答えるかを、錠の外で先に見る",
    ),
    (
        "apps/desktop/src-tauri/src/private_file.rs",
        "アプリの設定ファイル",
    ),
    (
        "apps/desktop/src-tauri/src/preferences.rs",
        "アプリの設定ファイル",
    ),
    (
        "apps/desktop/src-tauri/src/listen_tests.rs",
        "テスト (名前で選んで動かすもの)",
    ),
    (
        "crates/aoto-ipc/src/elsewhere.rs",
        "起動中のアプリのソケットの場所を並べる。CLI の側",
    ),
];

/// 出荷しない、テストと計測の道具のクレート。
const TOOLS: [&str; 3] = [
    "crates/aoto-cases/",
    "crates/aoto-harness/",
    "crates/aoto-props/",
];

/// パスのファイルを開く・見る・たどる、std の呼び方。
const LOOKING_CALLS: [&str; 12] = [
    "File::open(",
    "OpenOptions::new(",
    "fs::metadata(",
    "fs::symlink_metadata(",
    "fs::canonicalize(",
    "fs::read(",
    "fs::read_to_string(",
    "fs::read_dir(",
    ".canonicalize()",
    ".exists()",
    ".try_exists()",
    ".read_dir()",
];

/// テストのモジュールの宣言 `line` の名前と、中身がこのファイルにあるか (`mod … {`)。
fn module(line: &str) -> Option<(&str, bool)> {
    let rest = line.strip_prefix("mod ")?;
    let inline = rest.strip_suffix(" {").map(|name| (name, true));
    inline.or_else(|| rest.strip_suffix(';').map(|name| (name, false)))
}

/// `text` の、`#[cfg(test)]` の付いたモジュール: 宣言の行番号と [`module`]。
fn test_modules(text: &str) -> impl Iterator<Item = (usize, &str, bool)> {
    let next = text.lines().skip(1);
    let pairs = text.lines().zip(next).enumerate();
    pairs
        .filter(|(_, (mark, _))| *mark == "#[cfg(test)]")
        .filter_map(|(index, (_, line))| {
            module(line).map(|(name, inline)| (index + 2, name, inline))
        })
}

/// `text` のうち、テストのモジュールより前の、コメントでない行。番号は 1 から。
fn shipped_lines(text: &str) -> impl Iterator<Item = (usize, &str)> {
    let end = test_modules(text).find(|(_, _, inline)| *inline);
    let end = end.map_or(usize::MAX, |(line, _, _)| line);
    let lines = (1..end).zip(text.lines());
    lines.filter(|(_, line)| !line.trim_start().starts_with("//"))
}

fn sources(dir: &std::path::Path, found: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).expect("list").flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if path.is_dir() {
            if !name.ends_with("tests") {
                sources(&path, found);
            }
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            found.push(path);
        }
    }
}

/// `text` の、テストのモジュールのうち、ファイルの名前を書いたもの (`#[path = "x_tests.rs"]`) の、その名前。探すのは、いつも `text` の隣。
fn renamed_test_modules(text: &str) -> impl Iterator<Item = &str> {
    let lines: Vec<_> = text.lines().collect();
    let pairs = lines.windows(2).filter_map(|pair| match pair {
        ["#[cfg(test)]", path] | [path, "#[cfg(test)]"] => Some(*path),
        _ => None,
    });
    let names = pairs.filter_map(|line| line.strip_prefix("#[path = \"")?.strip_suffix("\"]"));
    names.collect::<Vec<_>>().into_iter()
}

/// `file` で宣言したモジュールのファイルを、コンパイラが探すフォルダ: `lib.rs`・`main.rs`・`mod.rs` なら隣、`recovery.rs` なら `recovery/`。
fn home_of_modules(file: &std::path::Path) -> PathBuf {
    let own = file.with_extension("");
    let beside = ["lib", "main", "mod"]
        .iter()
        .any(|name| own.ends_with(name));
    if beside {
        file.with_file_name("")
    } else {
        own
    }
}

#[test]
fn a_module_is_looked_for_where_the_compiler_finds_it() {
    for (file, home) in [
        ("src/lib.rs", "src"),
        ("src/recovery.rs", "src/recovery"),
        ("src/recovery/disk.rs", "src/recovery/disk"),
        ("tests/wire/mod.rs", "tests/wire"),
    ] {
        let found = home_of_modules(std::path::Path::new(file)).join("tests");
        assert_eq!(found, std::path::Path::new(home).join("tests"), "{file}");
    }
    for text in [
        "#[cfg(test)]\n#[path = \"x_tests.rs\"]\nmod tests;",
        "#[path = \"x_tests.rs\"]\n#[cfg(test)]\nmod tests;",
    ] {
        assert_eq!(
            renamed_test_modules(text).collect::<Vec<_>>(),
            ["x_tests.rs"]
        );
    }
    assert_eq!(
        renamed_test_modules("#[path = \"x.rs\"]\nmod x;").count(),
        0
    );
}

/// 出荷するコードのうち、`calls` のどれかを呼んでいるファイルと、`allowed` のほかで呼んでいる行。
fn callers(calls: &[&str], allowed: &[(&str, &str)]) -> (BTreeSet<String>, Vec<String>) {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut files = Vec::new();
    for entry in std::fs::read_dir(root.join("crates"))
        .expect("crates")
        .flatten()
    {
        sources(&entry.path().join("src"), &mut files);
    }
    sources(&root.join("apps/desktop/src-tauri/src"), &mut files);
    // テストのときだけのファイル (`#[cfg(test)] mod parity;`) と、その下のファイル (`parity/`) は、出荷しない。
    let mut tests = BTreeSet::new();
    for file in &files {
        let text = std::fs::read_to_string(file).expect("read");
        for (_, name, _) in test_modules(&text).filter(|(_, _, inline)| !inline) {
            tests.insert(home_of_modules(file).join(name));
        }
        for name in renamed_test_modules(&text) {
            tests.insert(file.with_file_name(name).with_extension(""));
        }
    }
    files.retain(|file| {
        let module = file.with_extension("");
        !module.ancestors().any(|own| tests.contains(own))
    });
    let mut seen = BTreeSet::new();
    let mut elsewhere = Vec::new();
    for file in files {
        let name = file
            .strip_prefix(&root)
            .expect("inside")
            .to_string_lossy()
            .into_owned();
        let text = std::fs::read_to_string(&file).expect("read");
        for (line, source) in shipped_lines(&text) {
            if !calls.iter().any(|call| source.contains(call)) {
                continue;
            }
            seen.insert(name.clone());
            if allowed.iter().all(|(allowed, _)| *allowed != name) {
                elsewhere.push(format!("{name}:{line}: {}", source.trim()));
            }
        }
    }
    (seen, elsewhere)
}

/// 音声のファイルを消すかどうかを決める場所は、1 つだけ。
#[test]
fn only_the_removal_module_takes_names_off_the_disk() {
    let (seen, elsewhere) = callers(&REMOVING_CALLS, &REMOVALS);
    assert!(
        elsewhere.is_empty(),
        "ファイルを直に消しています:\n{}\n\
         aoto は、要らないと確かめられない音声を消しません。使われていない音声は aoto_file::assets::purge で隔離し、\
         それ以外のものは crates/aoto-file/src/removal.rs に、消してよいことを確かめる関数を足して、それを呼んでください。",
        elsewhere.join("\n")
    );
    // 検査が何も見なくなっていないこと。
    assert!(seen.contains("crates/aoto-file/src/dir.rs"), "{seen:?}");
}

/// 途中でテンポの変わる曲を作るもの。
const CHANGING_TEMPOS: [&str; 4] = [
    "with_tempo(",
    "with_tempos(",
    "Tempo::changing(",
    "TempoMap::new(",
];

/// 途中のテンポの変化は、書く口ができるまで (#306 の T3c)、だれの手にも届かない: 出荷するコードに、それを作るところはない。
/// 音・録音・バウンス・書き出し・画面の再生位置は、もう変化を越えられる。変化を書く口と、ファイルの版が、まだない。
#[test]
fn nobody_can_reach_a_change_of_tempo_yet() {
    let (seen, elsewhere) = callers(
        &CHANGING_TEMPOS,
        &[
            ("crates/aoto-core/src/session.rs", "テストから入れる口"),
            (
                "crates/aoto-core/src/song_time.rs",
                "プロジェクトの並びから作る",
            ),
            ("crates/aoto-core/src/time.rs", "並びの型"),
            ("crates/aoto-engine/src/plan.rs", "テストから入れる口"),
            (
                "crates/aoto-engine/src/plan/planner.rs",
                "テストから入れる口",
            ),
        ],
    );
    assert!(
        elsewhere.is_empty(),
        "途中でテンポの変わる曲を作っています:\n{}\n\
         まだ正しく鳴らないところがあります (#306)。残りを直してから、コマンドとファイルの版と一緒に入れて、この検査を消してください。",
        elsewhere.join("\n")
    );
    // 検査が何も見なくなっていないこと。
    assert!(seen.contains("crates/aoto-engine/src/plan.rs"), "{seen:?}");
    let song = aoto_core::Session::demo();
    assert!(song.project().time().tempo().is_constant());
    assert_eq!(song.project().fields().tempos, []);
}

/// 名前を付け替えるときに、動かしたものが思ったとおりのファイルかを確かめる場所は、1 つだけ。
#[test]
fn only_the_moves_module_renames_files() {
    let (seen, elsewhere) = callers(&RENAMING_CALLS, &RENAMES);
    assert!(
        elsewhere.is_empty(),
        "ファイルの名前を直に付け替えています:\n{}\n\
         名前は、確かめてから付け替えるまでのあいだに、ほかの誰かのファイルに替わりえます。直に付け替えると、それを正式な \
         名前にしたり、別の版を消したりします。crates/aoto-file/src/moves.rs の関数 (promote / swap / set_aside / relocate) を \
         呼ぶか、そこに、前とあとを確かめる関数を足してください。",
        elsewhere.join("\n")
    );
    let expected: BTreeSet<String> = RENAMES.iter().map(|(file, _)| (*file).to_owned()).collect();
    assert_eq!(
        seen, expected,
        "RENAMES に、もう付け替えていないファイルがあります"
    );
}

/// 音声ファイルのフォルダを開くことは、テストの身代わりのディスクに、いつも見える。
#[test]
fn folders_are_opened_through_the_disk_that_a_test_can_replace() {
    let (seen, elsewhere) = callers(&OPENING_CALLS, &OPENS);
    assert!(
        elsewhere.is_empty(),
        "フォルダを直に開いています:\n{}\n\
         答えないドライブでは、開くだけでも返りません。アプリの錠の中で開いていないかを数えられるように、\
         aoto_file::Files::open_folder を呼んでください。",
        elsewhere.join("\n")
    );
    let expected: BTreeSet<String> = OPENS.iter().map(|(file, _)| (*file).to_owned()).collect();
    assert_eq!(
        seen, expected,
        "OPENS に、もうフォルダを直に開いていないファイルがあります"
    );
}

/// パスのファイルを開くこと・見ることも、テストの身代わりのディスクに、いつも見える。
#[test]
fn paths_are_looked_at_through_the_disk_that_a_test_can_replace() {
    let (mut seen, mut elsewhere) = callers(&LOOKING_CALLS, &LOOKS);
    let ships = |line: &String| !TOOLS.iter().any(|tool| line.starts_with(tool));
    seen.retain(ships);
    elsewhere.retain(ships);
    assert!(
        elsewhere.is_empty(),
        "パスのファイルを直に開くか見ています:\n{}\n\
         答えないドライブでは、見るだけでも返りません。アプリの錠の中で触っていないかを数えられるように、aoto_file::Files の \
         open_file・metadata・real_path を呼んでください。利用者のドライブに触らないものなら、LOOKS に理由を書いてください。",
        elsewhere.join("\n")
    );
    let expected: BTreeSet<String> = LOOKS.iter().map(|(file, _)| (*file).to_owned()).collect();
    assert_eq!(
        seen, expected,
        "LOOKS に、もうファイルを直に見ていないファイルがあります"
    );
}

/// 利用者の音のフォルダには、読むための口 (`sounds/source.rs` の `Source`) からしか触らない。その口に、書くものはない。
#[test]
fn the_folders_of_the_user_are_reached_only_through_a_reader() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../aoto-file/src/sounds");
    let writing = [
        "create", "write", "append", "rename", "unlink", "relocate", "sync", "mkdir", "truncate",
        "chmod", "utimens", "setxattr", "remove",
    ];
    let around = ["std::fs", "rustix", "dir::Dir", ".files."];
    let mut found = Vec::new();
    for (file, words) in [
        ("source.rs", &writing[..]),
        ("walk.rs", &around[..]),
        ("search.rs", &around[..]),
        ("kept.rs", &around[..]),
        ("outlines.rs", &around[..]),
        ("tempos.rs", &around[..]),
        (
            "index.rs",
            &["OpenOptions", "rustix", "dir::Dir", "replace", "lock"][..],
        ),
    ] {
        let text = std::fs::read_to_string(root.join(file)).expect("read");
        assert!(shipped_lines(&text).count() > 10, "{file} が読めていません");
        for (line, source) in shipped_lines(&text) {
            if words.iter().any(|word| source.contains(word)) {
                found.push(format!("sounds/{file}:{line}: {}", source.trim()));
            }
        }
    }
    assert!(
        found.is_empty(),
        "利用者の音のフォルダに、読む口のほかから触っています:\n{}\n\
         そこは利用者のもので、aoto は読むだけです。読むものは sounds/source.rs の Source に足し、書くもの (索引・設定) は \
         crates/aoto-file/src/own.rs の Own を通して、aoto の場所にだけ書いてください。",
        found.join("\n")
    );
}

/// `text` の Tauri のコマンドのうち、答えを待ってよいスレッドに渡していないもの。返すのは、行番号とその行。
fn commands_on_the_main_thread(text: &str) -> Vec<(usize, &str)> {
    let lines: Vec<(usize, &str)> = shipped_lines(text).collect();
    let marks = lines.iter().enumerate();
    let marks = marks.filter(|(_, (_, line))| line.trim_start().starts_with("#[tauri::command"));
    let alone = marks.filter_map(|(at, (_, mark))| {
        let after = &lines[at + 1..];
        let own = after.iter().position(|(_, line)| line.contains("fn "))?;
        let end = after[own..].iter().position(|(_, line)| *line == "}");
        let body = &after[own..own + end.unwrap_or(after.len() - own)];
        let (number, head) = body[0];
        let away = mark.trim() == "#[tauri::command]"
            && head.contains("async fn ")
            // 引数が多いと、頭は何行にもなる。中身は `{` で終わる行の次から。
            && body
                .iter()
                .skip_while(|(_, line)| !line.ends_with('{'))
                .nth(1)
                .is_some_and(|(_, line)| line.trim_start().starts_with("answers::apart("));
        (!away).then_some((number, head))
    });
    alone.collect()
}

/// 画面からの依頼は、メインスレッドで答えを待たない: 答えないドライブで、窓とメニューが止まる。
#[test]
fn no_request_of_the_window_waits_on_the_main_thread() {
    let own =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../apps/desktop/src-tauri/src");
    let mut files = Vec::new();
    sources(&own, &mut files);
    let (mut commands, mut found) = (0, Vec::new());
    for file in files {
        let text = std::fs::read_to_string(&file).expect("read");
        commands += text.matches("\n#[tauri::command").count();
        for (line, source) in commands_on_the_main_thread(&text) {
            found.push(format!("{}:{line}: {source}", file.display()));
        }
    }
    assert!(commands > 0, "Tauri のコマンドを読めていません");
    assert!(
        found.is_empty(),
        "Tauri のコマンドが、答えを待ってよいスレッドに渡していません:\n{}\n\
         #[tauri::command] を付けただけの関数はアプリのメインスレッドで、(async) を付けたものはコアの数しかないスレッドで動きます。\
         どちらも、ディスクが答えないと止まります。async fn にして、中身をまるごと answers::apart に渡してください。",
        found.join("\n")
    );
}

#[test]
fn a_command_that_would_wait_on_the_main_thread_is_found() {
    let good =
        "#[tauri::command]\nasync fn a(x: u8) -> u8 {\n    answers::apart(move || x).await\n}\n";
    let long = "#[tauri::command]\nasync fn a(\n    x: u8,\n) -> u8 {\n    answers::apart(move || x).await\n}\n";
    for text in [good, long] {
        assert_eq!(commands_on_the_main_thread(text), []);
    }
    let bad = [
        "#[tauri::command]\nfn a() {\n    answers::apart(b);\n}\n",
        "#[tauri::command(async)]\nfn a() {\n    b();\n}\n",
        "#[tauri::command]\nasync fn a() {\n    b();\n}\n",
        "#[tauri::command]\nasync fn a(\n    x: u8,\n) {\n    b(x);\n}\n",
        "#[tauri::command]\nasync fn a() {\n    b();\n    answers::apart(c).await\n}\n",
    ];
    for text in bad {
        assert_eq!(commands_on_the_main_thread(text).len(), 1, "{text}");
    }
}
