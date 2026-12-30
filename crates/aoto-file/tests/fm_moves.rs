//! 線と LFO が FM の値を動かす (版 41 から)、プロジェクトファイルの形 (#48)。

#![cfg(test)]

use std::path::Path;

use aoto_core::{Command, Session};
use aoto_file::format::decode;
use serde_json::Value;

fn dir() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures")
}

fn fixture(name: &str) -> String {
    std::fs::read_to_string(dir().join(name)).expect(name)
}

fn named(text: &str, version: u64) -> String {
    let mut file: Value = serde_json::from_str(text).expect("json");
    file["version"] = version.into();
    file.to_string()
}

fn opens(text: &str) -> Result<Session, String> {
    let session = decode(text).map_err(|error| error.to_string())?;
    aoto_file::validation::validate(&session).map_err(|error| error.to_string())?;
    Ok(session)
}

/// 版 40 のどの見本も、同じスクリプトの版 41 の見本と、番号しか違わない。
#[test]
fn files_of_version_40_only_change_their_number() {
    let mut seen = 0;
    for entry in std::fs::read_dir(dir()).expect("fixtures") {
        let name = entry.expect("entry").file_name();
        let name = name.to_str().expect("a name").to_owned();
        let Some(rest) = name.strip_prefix("v40-") else {
            continue;
        };
        let (old, new) = (fixture(&name), fixture(&format!("v41-{rest}")));
        assert_eq!(opens(&old), opens(&new), "{name}");
        assert_eq!(named(&old, 41), named(&new, 41), "{name}");
        seen += 1;
    }
    assert!(seen > 30, "{seen}");
}

/// 見本は、端から端まで Undo と Redo ができ、版 40 とは名乗れない。
#[test]
fn the_sample_works_and_needs_version_41() {
    let sample = fixture("v41-fm-moves.aoto");
    let mut session = opens(&sample).expect("open");
    let shown = session.project().clone();
    let mut undone = 0;
    while session.dispatch(&Command::Undo).is_ok() {
        undone += 1;
    }
    assert!(
        undone >= 14 && session.project().tracks.is_empty(),
        "{undone}"
    );
    for _ in 0..undone {
        session.dispatch(&Command::Redo).expect("redo");
    }
    assert_eq!(*session.project(), shown);
    let error = opens(&named(&sample, 40)).expect_err("refused");
    assert!(error.contains("moves a value of the FM synth"), "{error}");
}
