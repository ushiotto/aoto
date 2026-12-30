//! いまの版の見本は、置いておかなくても、その場で作れる: 見本を作ったスクリプト (`aoto-file/tests/fixtures/*.sh`) を、いまの `aoto` で
//! 実行する。古い版の見本を上げたものが、それと同じでなければ、上げる手順が中身を変えている。
//!
//! だから、版を上げるときに足す見本は、新しいものを使った 1 個でよい。

#![cfg(test)]

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

use aoto_cases::stored::{folder, stored, Stored};

/// 同時に動かすスクリプトの数。ほとんどの時間は、保存がディスクに届くのを待っている。
const AT_ONCE: usize = 4;

struct Folder(PathBuf);

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// 見本のスクリプトの名前。
fn scripts() -> BTreeSet<String> {
    let entries = std::fs::read_dir(folder()).expect("list");
    let paths = entries.map(|entry| entry.expect("entry").path());
    let scripts = paths.filter(|path| path.extension().is_some_and(|own| own == "sh"));
    let names = scripts.map(|path| path.file_stem().expect("a name").to_string_lossy().into());
    // 見本 1 つを作るのではない道具。
    names
        .filter(|name: &String| !["make", "verdicts"].contains(&name.as_str()))
        .collect()
}

/// いまの `aoto` でスクリプト `name` を実行してできたファイル。
fn made(name: &str, into: &Path) -> PathBuf {
    let out = into.join(format!("{name}.aoto"));
    let done = Command::new("sh")
        .arg(folder().join(format!("{name}.sh")))
        .env("AOTO", env!("CARGO_BIN_EXE_aoto"))
        .env("OUT", &out)
        .output()
        .expect("run the script");
    let said = String::from_utf8_lossy(&done.stderr);
    assert!(done.status.success(), "{name}.sh: {said}");
    out
}

/// 名前ごとの、いちばん新しい見本。
fn newest() -> BTreeMap<String, Stored> {
    // 古い版から並んでいるので、あとのものが残る。
    let all = stored().into_iter();
    all.map(|own| (own.name.clone(), own)).collect()
}

#[test]
fn every_stored_file_has_its_script_and_every_script_a_file() {
    let names: BTreeSet<_> = newest().into_keys().collect();
    assert_eq!(
        names,
        scripts(),
        "見本とスクリプトは、名前で 1 対 1 です (aoto-file/tests/fixtures/README.md)"
    );
}

#[test]
fn an_upgraded_file_is_what_todays_aoto_makes_with_the_same_script() {
    let into = std::env::temp_dir().join(format!("aoto-cli-stored-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&into);
    std::fs::create_dir_all(&into).expect("folder");
    let into = Folder(into);
    let newest: Vec<Stored> = newest().into_values().collect();
    let next = AtomicUsize::new(0);
    std::thread::scope(|scope| {
        for _ in 0..AT_ONCE {
            scope.spawn(|| {
                while let Some(own) = newest.get(next.fetch_add(1, Ordering::Relaxed)) {
                    compare(own, &into.0);
                }
            });
        }
    });
}

fn compare(own: &Stored, into: &Path) {
    let today = aoto_file::load(&made(&own.name, into)).expect("today's file");
    let upgraded = aoto_file::load(&folder().join(own.file())).expect("the stored file");
    let (name, file) = (&own.name, own.file());
    assert!(
        upgraded == today,
        "{file} をいまの版に上げたものが、いまの aoto が {name}.sh から作るものと違います。\n\
         - 上げる手順 (aoto-file/src/migrations/) が中身を変えているなら、手順を直す\n\
         - 同じコマンドから、わざと違う履歴や ID を作るようにしたのなら、いまの版の見本を足す: \
         sh crates/aoto-file/tests/fixtures/make.sh <いまの版> {name}\n\
         上げたもの: {}\nいまのもの: {}",
        aoto_file::format::encode(&upgraded).expect("json"),
        aoto_file::format::encode(&today).expect("json"),
    );
}
