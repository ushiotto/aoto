//! Rust のファイル 1 つの長さの上限。
//!
//! 機能を足すたびに同じファイルが伸びると、並行する PR がそこでぶつかり、読む人は全部を読むことになる (#392)。フロントエンドには同じ
//! 決まりの lint (`max-lines`) がある。関数の長さは clippy (`too_many_lines`) が見る。
//!
//! 見るのは製品のフォルダ (`src/`) のファイルで、その中のテストも数える。`tests/` のファイルは見ない。

#![cfg(test)]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// 1 つのファイルの行数の上限。
const LIMIT: usize = 1_000;
/// 天井をこれより下回ったら、天井を下げる。少し縮めただけの PR が、この表でぶつからない幅。
const SLACK: usize = 200;

/// もう上限を超えているファイルと、その天井 (100 行単位)。分けて減らすためのもので、足すところではない。
const CEILINGS: &[(&str, usize)] = &[
    ("apps/desktop/src-tauri/src/audio_control.rs", 2_000),
    ("apps/desktop/src-tauri/src/audio_devices.rs", 1_300),
    ("apps/desktop/src-tauri/src/audio_tests.rs", 3_200),
    ("apps/desktop/src-tauri/src/previews_tests.rs", 1_100),
    ("apps/desktop/src-tauri/src/recorder_tests.rs", 1_400),
    ("apps/desktop/src-tauri/src/tests.rs", 1_300),
    ("crates/aoto-app/src/lib.rs", 3_900),
    ("crates/aoto-app/src/presets.rs", 1_300),
    ("crates/aoto-app/src/writing.rs", 1_200),
    ("crates/aoto-cli/src/main.rs", 4_600),
    ("crates/aoto-cli/src/parity.rs", 6_500),
    ("crates/aoto-core/src/command.rs", 1_700),
    ("crates/aoto-core/src/devices.rs", 1_200),
    ("crates/aoto-core/src/difference.rs", 1_700),
    ("crates/aoto-core/src/history.rs", 4_300),
    ("crates/aoto-core/src/parameters.rs", 2_200),
    ("crates/aoto-core/src/project.rs", 4_100),
    ("crates/aoto-core/src/runtime.rs", 1_500),
    ("crates/aoto-core/src/strategies.rs", 2_000),
    ("crates/aoto-core/src/time.rs", 1_300),
    ("crates/aoto-engine/src/chain.rs", 3_300),
    ("crates/aoto-engine/src/chain/chorus.rs", 1_100),
    ("crates/aoto-engine/src/chain/dynamics.rs", 1_600),
    ("crates/aoto-engine/src/chain/eq.rs", 1_200),
    ("crates/aoto-engine/src/envelope.rs", 1_300),
    ("crates/aoto-engine/src/envelope/tests.rs", 1_700),
    ("crates/aoto-engine/src/lfo/tests.rs", 1_100),
    ("crates/aoto-engine/src/lib.rs", 2_800),
    ("crates/aoto-engine/src/plan.rs", 2_000),
    ("crates/aoto-engine/src/route.rs", 1_700),
    ("crates/aoto-engine/src/stream.rs", 1_300),
    ("crates/aoto-engine/src/voices/pool.rs", 1_200),
    ("crates/aoto-engine/src/voices/sampler.rs", 1_200),
    ("crates/aoto-engine/src/voices/source.rs", 1_100),
    ("crates/aoto-engine/src/voices/stretch.rs", 1_300),
    ("crates/aoto-file/src/assets.rs", 2_700),
    ("crates/aoto-file/src/library.rs", 1_100),
    ("crates/aoto-file/src/presets.rs", 1_100),
    ("crates/aoto-file/src/v4.rs", 1_500),
    ("crates/aoto-harness/src/bench.rs", 1_700),
    ("crates/aoto-harness/src/projects.rs", 2_700),
    ("crates/aoto-ipc/src/lib.rs", 2_900),
    ("crates/aoto-ipc/src/server.rs", 1_100),
];

/// `sizes` (ファイルと行数) の、決まりに合わないところ。
fn complaints(sizes: &BTreeMap<String, usize>, ceilings: &[(&str, usize)]) -> Vec<String> {
    let ceiling = |path: &str| ceilings.iter().find(|own| own.0 == path).map(|own| own.1);
    let grown = sizes.iter().filter_map(|(path, lines)| {
        let most = ceiling(path).unwrap_or(LIMIT);
        (*lines > most).then(|| {
            format!("{path}: {lines} 行 (上限 {most})。役割ごとにファイルを分けてください")
        })
    });
    let loose = ceilings.iter().filter_map(|(path, most)| {
        let Some(lines) = sizes.get(*path) else {
            return Some(format!("{path}: もうないので、CEILINGS から消してください"));
        };
        let next = lines.next_multiple_of(100);
        let todo = if next > LIMIT {
            format!("天井を {next} に下げてください")
        } else {
            "CEILINGS から消してください".to_owned()
        };
        (lines + SLACK < *most).then(|| format!("{path}: {lines} 行に減ったので、{todo}"))
    });
    grown.chain(loose).collect()
}

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// `dir` の下の、Rust のファイルの行数。名前は、リポジトリの根から。
fn measure(root: &Path, dir: &Path, sizes: &mut BTreeMap<String, usize>) {
    for entry in std::fs::read_dir(root.join(dir)).expect("a folder") {
        let name = dir.join(entry.expect("an entry").file_name());
        let path = root.join(&name);
        if path.is_dir() {
            measure(root, &name, sizes);
        } else if name.extension().is_some_and(|own| own == "rs") {
            let text = std::fs::read_to_string(&path).expect("a source file");
            sizes.insert(name.to_string_lossy().into_owned(), text.lines().count());
        }
    }
}

#[test]
fn no_source_file_outgrows_its_limit() {
    let root = root();
    let mut sizes = BTreeMap::new();
    measure(&root, Path::new("apps/desktop/src-tauri/src"), &mut sizes);
    for krate in std::fs::read_dir(root.join("crates")).expect("the crates") {
        let dir = Path::new("crates").join(krate.expect("an entry").file_name());
        if root.join(&dir).join("src").is_dir() {
            measure(&root, &dir.join("src"), &mut sizes);
        }
    }
    // 何も見つけない検査は、いつも通る。
    assert!(sizes.len() > 300, "only {} files", sizes.len());
    let wrong = complaints(&sizes, CEILINGS);
    assert_eq!(
        wrong.len(),
        0,
        "\nRust のファイルの長さが、決まりに合いません:\n  {}\n\n\
         表は crates/aoto-harness/tests/file_sizes.rs の CEILINGS です。\n",
        wrong.join("\n  ")
    );
}

#[test]
fn a_file_may_shrink_a_little_but_never_grow() {
    let told = |lines: usize| {
        let sizes = BTreeMap::from([("old.rs".to_owned(), lines)]);
        complaints(&sizes, &[("old.rs", 1_500)]).join("")
    };
    assert_eq!([told(1_500), told(1_300)], ["", ""]);
    assert!(told(1_501).contains("上限 1500"));
    assert!(told(1_299).contains("1300 に下げて"));
    assert!(told(1_000).contains("CEILINGS から消して"));

    let new = |lines| complaints(&BTreeMap::from([("new.rs".to_owned(), lines)]), &[]);
    assert_eq!(new(LIMIT).len(), 0);
    assert_eq!(new(LIMIT + 1).len(), 1);
    let gone = complaints(&BTreeMap::new(), &[("old.rs", 1_500)]);
    assert!(gone.join("").contains("もうない"));
}
