//! どのクレートだけをビルドしても、依存の feature は、全部をいっしょにビルドしたときと同じ。
//!
//! 違えば、cargo は、その上にあるものを全部、別にもう 1 そろいビルドして `target/` に残す。頼む組 (`-p`) を変えるたびに、ディスクと時間が
//! 要る (#392)。そろえる場所は `crates/aoto-cases/Cargo.toml`: どのテストのビルドにも入り、製品には入らない。

#![cfg(test)]

use std::collections::{BTreeMap, BTreeSet};
use std::process::Command;

/// テストのビルドをそろえるクレート。`aoto-cases` はそろえる側、`aoto-props` は単体で動かすテストを持たない、`aoto-desktop` は Tauri が
/// 多くの feature を足すので、別のそろいになる。
const MEMBERS: &[&str] = &[
    "aoto-app",
    "aoto-audiofile",
    "aoto-cli",
    "aoto-core",
    "aoto-engine",
    "aoto-file",
    "aoto-harness",
    "aoto-ipc",
    "aoto-midifile",
    "aoto-pcm",
    "aoto-recording",
];
const APART: &[&str] = &["aoto-cases", "aoto-desktop", "aoto-props"];

/// クレート (名前と版) → その feature の組。マクロの側と本体の側で違えば、2 つ以上ある。
type Features = BTreeMap<String, BTreeSet<String>>;

/// テストまで入れた `cargo tree` の答え。
fn tree(selection: &[&str]) -> Features {
    tree_over("normal,build,dev", selection)
}

/// `edges` の依存だけをたどった `cargo tree` の答え。どの OS で動かしても、`target/` が育つ macOS のものを見る。
fn tree_over(edges: &str, selection: &[&str]) -> Features {
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let output = Command::new(cargo)
        .args(["tree", "--locked", "--target", "aarch64-apple-darwin"])
        .args(["--edges", edges, "--prefix", "none"])
        .args(["--format", "{p}|{f}"])
        .args(selection)
        .current_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
        .output()
        .expect("run cargo tree");
    assert!(
        output.status.success(),
        "cargo tree failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let text = String::from_utf8(output.stdout).expect("UTF-8");
    let mut features = Features::new();
    for (package, on) in text.lines().filter_map(|line| line.split_once('|')) {
        // 「名前 v版 (場所)」の、場所は要らない。くり返しの印「(*)」も。
        let package: Vec<&str> = package.split(' ').take(2).collect();
        let on = on.trim_end_matches(" (*)").to_owned();
        features.entry(package.join(" ")).or_default().insert(on);
    }
    features
}

/// `alone` にあって、全部のときにはない組。足りない feature を言う。
fn differences(member: &str, alone: &Features, together: &Features) -> Vec<String> {
    let mut problems = Vec::new();
    for (package, sets) in alone {
        let Some(shared) = together.get(package) else {
            continue;
        };
        for own in sets.difference(shared) {
            let own: BTreeSet<&str> = own.split(',').collect();
            let all: BTreeSet<&str> = shared.iter().flat_map(|set| set.split(',')).collect();
            let missing: Vec<&str> = all.difference(&own).copied().collect();
            problems.push(format!(
                "{member} だけだと、{package} に {missing:?} がない"
            ));
        }
    }
    problems
}

#[test]
fn every_crate_alone_builds_its_dependencies_as_the_workspace_does() {
    let together = tree(&["--workspace", "--exclude", "aoto-desktop"]);
    let members: BTreeSet<&str> = together
        .keys()
        .filter_map(|package| package.split(' ').next())
        .filter(|name| name.starts_with("aoto-"))
        .chain(["aoto-desktop"])
        .collect();
    let listed: BTreeSet<&str> = MEMBERS.iter().chain(APART).copied().collect();
    assert_eq!(members, listed, "新しいクレートは MEMBERS に足してください");

    let problems: Vec<String> = MEMBERS
        .iter()
        .flat_map(|member| differences(member, &tree(&["-p", member]), &together))
        .collect();
    assert!(
        problems.is_empty(),
        "\n{}\n\n頼む組ごとに、別のそろいをビルドして target/ に残すことになります。外のクレートなら、その feature を \
         crates/aoto-cases/Cargo.toml に足してください (マクロが使うものは [build-dependencies]、ほかは [dependencies])。\
         aoto-* なら、そのクレートの [dev-dependencies] で、ほかと同じ feature を求めてください",
        problems.join("\n")
    );
}

/// ディスクに触ったところを書き付ける口 (`aoto_file::watched`) は、テストにだけある。
#[test]
fn the_products_do_not_note_what_touches_the_disk() {
    let on = |features: &Features| {
        let file = features
            .iter()
            .find(|(package, _)| package.starts_with("aoto-file "));
        let (_, sets) = file.expect("aoto-file を使っている");
        sets.iter()
            .any(|set| set.split(',').any(|own| own == "watched"))
    };
    for product in ["aoto-cli", "aoto-desktop"] {
        assert!(
            !on(&tree_over("normal,build", &["-p", product])),
            "{product} の製品に watched が入っています。aoto-file に求めてよいのは [dev-dependencies] だけです"
        );
    }
    assert!(on(&tree(&["-p", "aoto-app"])), "テストでは入っている");
}
