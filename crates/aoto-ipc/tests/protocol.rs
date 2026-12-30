//! アプリと CLI のあいだの版 ([`aoto_ipc::PROTOCOL_VERSION`]) が、渡る JSON の形そのものから決まること。
//!
//! 版は、ビルドのときに (`build.rs`)、生成された TypeScript の型のうち、挨拶・封筒・応答から届くものすべてと、手で書いた変換の見本
//! (`WIRE_SAMPLES.json`) から作る。番号を上げる人はいないので、上げ忘れも、2 つのプルリクエストが同じ番号を取ることもない。
//!
//! 画面だけが受け取る型 (`View`、`ExternalChange`、`Refusal` など) は、ソケットを渡らないので入らない: `tests/window.rs` が見る。

#![cfg(test)]

#[path = "../build/made.rs"]
mod made;
#[path = "../build/shape.rs"]
mod shape;

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::Command;

use aoto_core::{HostRef, Identity, LineHomeRef, MapTargetRef, NotesRef, PlacementsRef};
use aoto_ipc::{
    default_socket_name, default_socket_path, protocol_name, ChannelPair, DocumentId,
    InputChannels, InstanceId, JobId, RequestId, PROTOCOL_VERSION,
};
use serde_json::{json, Value};
use shape::{shape, FIRST, SAMPLES};

fn bindings() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../apps/desktop/src/bindings")
}

fn read(name: &str) -> Option<String> {
    std::fs::read_to_string(bindings().join(name)).ok()
}

/// 手で書いた変換が作る JSON。どれも、読み取りとも合っていること。
fn samples() -> String {
    fn both<T: serde::Serialize + serde::de::DeserializeOwned>(own: Value) -> Value {
        let read: T = serde_json::from_value(own.clone()).expect("read");
        assert_eq!(serde_json::to_value(&read).expect("write"), own);
        own
    }
    let all = json!({
        "document": both::<DocumentId>(json!("0000000000000001.0")),
        "job": both::<JobId>(json!("0000000000000001.0")),
        "request": both::<RequestId>(json!("0")),
        "instance": both::<InstanceId>(json!("0000000000000001")),
        "identity": both::<Identity>(json!({"bytes": 1, "sha256": "0".repeat(64)})),
        "channel_pair": both::<ChannelPair>(json!("1/2")),
        "input_channels": [both::<InputChannels>(json!("1")), both::<InputChannels>(json!("1/2"))],
        "host": [both::<HostRef>(json!("master")), both::<HostRef>(json!(1))],
        "line_home": [both::<LineHomeRef>(json!("song")), both::<LineHomeRef>(json!(1))],
        "notes": [both::<NotesRef>(json!("all")), both::<NotesRef>(json!([1]))],
        "placements": [both::<PlacementsRef>(json!("all")), both::<PlacementsRef>(json!([{"clip": 1}]))],
        "map_target": both::<MapTargetRef>(json!({"type": "master_volume"})),
    });
    format!("{}\n", serde_json::to_string_pretty(&all).expect("json"))
}

/// `scripts/gen-types.sh` は、この名前のテストを、書き出す場所を渡して実行する。渡されなければ、コミットしてあるものと比べる。
#[test]
fn export_bindings_wire_samples() {
    if let Some(out) = std::env::var_os("TS_RS_EXPORT_DIR") {
        std::fs::write(Path::new(&out).join(SAMPLES), samples()).expect("write");
        return;
    }
    assert_eq!(
        read(SAMPLES).unwrap_or_default(),
        samples(),
        "手で書いた変換の JSON が変わりました。scripts/gen-types.sh を実行して、結果をコミットしてください"
    );
}

/// 手で書いた変換は、どれも見本にあるか、見本がいらない理由がある。
#[test]
fn every_handwritten_conversion_has_a_sample_or_a_reason() {
    // 見本 (`samples`) にあるもの。
    const SAMPLED: [&str; 11] = [
        "DocumentId",
        "JobId",
        "RequestId",
        "InstanceId",
        "Identity",
        "ChannelPair",
        "InputChannels",
        "Host",
        "LineHome",
        "NotesRef",
        "PlacementsRef",
    ];
    // ソケットを渡らないか、どの版でも同じ並びの表 (並ぶものの形は、型にある)。
    const REASONED: [(&str, &str); 5] = [
        ("Windowed", "画面だけに渡る"),
        ("Bpm", "まだ、どの JSON にも入っていない"),
        ("ClipCatalog", "`ClipParamDescriptor` の並び"),
        ("MixCatalog", "`MixDescriptor` の並び"),
        ("Catalog", "`ParamDescriptor` の並び"),
    ];
    let mut found = BTreeSet::new();
    for folder in ["../aoto-core/src", "src"] {
        let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join(folder);
        for entry in std::fs::read_dir(folder).expect("src") {
            let path = entry.expect("entry").path();
            if path.extension().is_none_or(|own| own != "rs") {
                continue;
            }
            let text = std::fs::read_to_string(&path).expect("read");
            let mut converted = false;
            for line in text.lines() {
                converted |= line.contains("into = \"");
                let named = line
                    .split_once("Serialize for ")
                    .filter(|_| line.starts_with("impl"));
                let declared = line.strip_prefix("pub struct ").filter(|_| converted);
                if let Some(rest) = named.map(|(_, rest)| rest).or(declared) {
                    let own = |letter: char| !letter.is_alphanumeric();
                    found.insert(rest.split(own).next().expect("name").to_owned());
                    converted = false;
                }
            }
        }
    }
    let known = SAMPLED.into_iter().chain(REASONED.map(|(name, _)| name));
    let known: BTreeSet<String> = known.map(str::to_owned).collect();
    assert_eq!(
        found, known,
        "手で書いた変換の形は、生成した型に表れません。samples に見本を足して SAMPLED に名前を書くか、\
         見本がいらない理由を REASONED に書いてください"
    );
}

/// このビルドの版は、いまの型から作ったもの。根から届く型は、どれもある。
#[test]
fn the_version_is_the_shape_of_what_crosses_the_socket() {
    let now = shape(read);
    assert_eq!(now.missing, BTreeSet::new(), "scripts/gen-types.sh");
    assert_eq!(now.version, PROTOCOL_VERSION);
    for name in ["Request.ts", "Failure.ts", "Command.ts", SAMPLES] {
        assert!(now.files.contains(name), "{name}");
    }
    assert!(now.files.len() > 200, "{}", now.files.len());
}

/// 渡るファイルの 1 行でも変われば、版は変わる。説明と、渡らない型は、変えても変わらない。
#[test]
fn every_line_that_crosses_changes_the_version_and_nothing_else_does() {
    let texts: BTreeMap<String, String> = {
        let files = shape(read).files.into_iter();
        files
            .map(|name| (name.clone(), read(&name).expect("a file")))
            .collect()
    };
    let with = |name: &str, text: Option<String>| {
        let read = |own: &str| match &text {
            Some(text) if own == name => Some(text.clone()),
            _ => texts.get(own).cloned(),
        };
        shape(read).version
    };
    let now = with("", None);
    assert_eq!(now, PROTOCOL_VERSION);
    let mut seen = BTreeSet::from([now]);
    for (name, text) in &texts {
        let changed = with(name, Some(format!("{text}\nx: number,")));
        assert!(changed >= FIRST && seen.insert(changed), "{name}");
        let told = format!("// a word\n{text}\n/**\n * another\n */\n");
        assert_eq!(with(name, Some(told)), now, "{name}");
    }
    assert_eq!(with("View.ts", Some("x".to_owned())), now);
}

/// 2 つの変更は、それぞれ別の版になり、合わせると、また別の版になる: 番号を取り合わない。
#[test]
fn two_changes_and_both_together_are_three_versions() {
    let of = |changed: &[&str]| {
        let read = |name: &str| {
            let mut text = read(name)?;
            if changed.contains(&name) {
                text.push_str("\nx: number,");
            }
            Some(text)
        };
        shape(read).version
    };
    let (one, other) = ("Command.ts", "AudioReport.ts");
    let versions = [&[][..], &[one], &[other], &[one, other]].map(of);
    assert_eq!(BTreeSet::from(versions).len(), 4, "{versions:?}");
}

/// 型を作り直す前のビルドも通る: 読めない型は、名前だけが分かる。
#[test]
fn a_type_that_is_not_there_is_named_and_does_not_stop_the_build() {
    let nothing = shape(|_| None);
    assert_eq!(nothing.files, nothing.missing);
    assert_eq!(nothing.files.len(), 4);
    let gone = shape(|name| (name != "Command.ts").then(|| read(name)).flatten());
    assert_eq!(gone.missing, BTreeSet::from(["Command.ts".to_owned()]));
}

#[test]
fn the_default_socket_name_changes_with_the_version() {
    let name = default_socket_name(PROTOCOL_VERSION);
    assert_eq!(default_socket_path().file_name(), Some(name.as_ref()));
    assert_eq!(
        name,
        format!("aoto-v{}.sock", protocol_name(PROTOCOL_VERSION))
    );
    // 手で番号を上げていたころのアプリの場所は、変わらない。
    assert_eq!(default_socket_name(105), "aoto-v105.sock");
    // 名前は、一時フォルダの長い場所でも、ソケットの場所の上限 (104 バイト) に収まる長さ。
    assert!(name.len() <= "aoto-vffffffff.sock".len(), "{name}");
}

struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let own = format!("aoto-ipc-{name}-{}", std::process::id());
        let path = std::env::temp_dir().join(own);
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).expect("folder");
        Self(path)
    }

    /// 決まった日時に、このフォルダで git を実行する。
    fn git(&self, seconds: u64, arguments: &[&str]) {
        let date = format!("@{seconds} +0000");
        let mut git = Command::new("git");
        for own in ["GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE", "GIT_PREFIX"] {
            git.env_remove(own);
        }
        let identity = ["-c", "user.name=a", "-c", "user.email=a@example.com"];
        let quiet = [
            "-c",
            "commit.gpgsign=false",
            "-c",
            "core.hooksPath=/dev/null",
        ];
        let done = git
            .args(identity)
            .args(quiet)
            .args(arguments)
            .env("GIT_AUTHOR_DATE", &date)
            .env("GIT_COMMITTER_DATE", &date)
            .current_dir(&self.0)
            .output()
            .expect("git");
        let said = String::from_utf8_lossy(&done.stderr);
        assert!(done.status.success(), "{arguments:?}: {said}");
    }

    fn write(&self, name: &str, text: &str) {
        std::fs::write(self.0.join(name), text).expect("write");
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// 日時は、渡る型を最後に変えたコミットのもの。分からないときは、違う日時を言わずに、分からないと言う。
#[test]
fn the_date_is_of_the_last_change_of_the_shape_or_unknown() {
    const NOW: u64 = 5_000_000_000;
    let files = BTreeSet::from(["a.ts".to_owned(), "b.ts".to_owned()]);
    let home = Folder::new("made");
    let made = |folder: &Path| made::made(folder, &files, NOW);
    home.write("a.ts", "1");
    // git の外 (配られたソース)。
    assert_eq!(made(&home.0), None);
    home.git(1, &["init", "-q", "-b", "main"]);
    // 別のものの git の中に置かれた、管理されていないファイル。
    assert_eq!(made(&home.0), None);
    home.git(1000, &["add", "."]);
    home.git(1000, &["commit", "-q", "-m", "a"]);
    assert_eq!(made(&home.0), Some(1000));
    // ほかのファイルだけの変更では、変わらない。
    home.write("c.ts", "1");
    home.git(2000, &["add", "."]);
    home.git(2000, &["commit", "-q", "-m", "c"]);
    assert_eq!(made(&home.0), Some(1000));
    // コミットしていない変更は、いま。
    home.write("a.ts", "2");
    assert_eq!(made(&home.0), Some(NOW));
    home.git(3000, &["commit", "-q", "-a", "-m", "a again"]);
    assert_eq!(made(&home.0), Some(3000));
    // 履歴の浅い写し (CI) では、最後のコミットのものに見えるので、言わない。
    home.write("c.ts", "2");
    home.git(4000, &["commit", "-q", "-a", "-m", "c again"]);
    let shallow = Folder::new("shallow");
    let from = format!("file://{}", home.0.display());
    shallow.git(1, &["clone", "-q", "--depth", "1", &from, "copy"]);
    assert_eq!(made(&shallow.0.join("copy")), None);
}
