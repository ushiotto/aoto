//! キーの割り当てのファイルが、どこで止まっても・何が失敗しても、前の中身か新しい中身のどちらかで、同時に替えたものを失わないこと。

use std::path::PathBuf;
use std::sync::Barrier;

use aoto_file::assets::Task;
use aoto_file::keys::{KeyError, KeyHome, Overview};
use aoto_file::{Disk, Files, Progress, LOCK_WAIT};
use aoto_props::{Op, Over};

use crate::faults::{files_in, Folder};

struct Desk {
    folder: Folder,
    home: KeyHome,
}

impl Desk {
    fn new(title: &str) -> Self {
        let folder = Folder::new(title);
        let app = folder.dir.join("app");
        std::fs::create_dir_all(&app).expect("the app folder");
        let home = KeyHome::at(&app.join("keys.json"));
        Self { folder, home }
    }

    fn file(&self) -> PathBuf {
        self.folder.dir.join("app/keys.json")
    }

    fn with<F: Files, T>(&self, files: F, act: impl Fn(&KeyHome, &Task<'_, F>) -> T) -> T {
        let progress = Progress::default();
        let task = Task {
            files,
            wait: LOCK_WAIT,
            progress: &progress,
        };
        act(&self.home, &task)
    }

    fn set(&self, operation: &str, keys: &[&str]) -> Result<Overview, KeyError> {
        let keys: Vec<String> = keys.iter().map(ToString::to_string).collect();
        self.with(Disk, |home, task| home.set(task, operation, &keys, false))
    }

    fn reset_all(&self) -> Result<Overview, KeyError> {
        self.with(Disk, KeyHome::reset_all)
    }

    fn keys_of(&self, operation: &str) -> Vec<String> {
        shown(&self.home.overview(), operation)
    }

    /// 排他のファイルのほかの、フォルダの中。
    fn files(&self) -> Vec<String> {
        let names = files_in(&self.folder.dir.join("app")).into_keys();
        names
            .filter(|name| name.strip_suffix(".lock").is_none())
            .collect()
    }
}

fn shown(overview: &Overview, operation: &str) -> Vec<String> {
    let bound = overview
        .bound
        .iter()
        .find(|bound| bound.row.id == operation);
    let keys = &bound.expect("the operation").keys;
    keys.iter().map(ToString::to_string).collect()
}

#[test]
fn only_what_differs_is_written_and_reading_makes_nothing() {
    let desk = Desk::new("keys-written");
    assert_eq!(desk.keys_of("save"), ["cmd+s"]);
    assert_eq!(desk.files(), [""; 0]);
    let now = desk.set("save", &["Shift+Cmd+B"]).expect("set");
    assert_eq!(shown(&now, "save"), ["cmd+shift+b"]);
    assert_eq!(desk.keys_of("save"), ["cmd+shift+b"]);
    let text = std::fs::read_to_string(desk.file()).expect("the file");
    assert_eq!(
        text,
        r#"{"format":"aoto-keys","keys":{"save":["cmd+shift+b"]},"version":1}"#
    );
}

#[test]
fn a_refused_change_makes_no_file_and_leaves_the_bytes_of_one() {
    let desk = Desk::new("keys-refused");
    desk.set("save", &["cmd+d"]).expect_err("taken");
    assert!(
        files_in(&desk.folder.dir.join("app")).is_empty(),
        "not even a lock"
    );
    desk.set("save", &["cmd+b"]).expect("set");
    let before = std::fs::read(desk.file()).expect("the file");
    desk.set("open", &["cmd+b"]).expect_err("taken");
    desk.set("cancel", &["cmd+j"]).expect_err("fixed");
    desk.set("open", &["ctrl+j"]).expect_err("no key");
    desk.set("device_move", &["cmd+j"])
        .expect_err("a drag: nothing a key could do");
    assert_eq!(std::fs::read(desk.file()).expect("the file"), before);
}

#[test]
fn what_another_aoto_wrote_beside_the_keys_stays() {
    let desk = Desk::new("keys-foreign");
    let text = r#"{"format":"aoto-keys","version":1,"later":{"a":1},"keys":{"no_more":["cmd+g"]}}"#;
    std::fs::write(desk.file(), text).expect("write");
    let now = desk.set("save", &["cmd+b"]).expect("set");
    assert_eq!(now.skipped.len(), 1);
    let text = std::fs::read_to_string(desk.file()).expect("the file");
    assert!(
        text.contains(r#""later":{"a":1}"#) && text.contains(r#""no_more":["cmd+g"]"#),
        "{text}"
    );
    desk.reset_all().expect("reset");
    let text = std::fs::read_to_string(desk.file()).expect("the file");
    assert!(text.contains(r#""later":{"a":1}"#), "{text}");
    assert!(!text.contains("no_more"), "{text}");
}

/// アプリと CLI が、同じときに別の操作を替える。
#[test]
fn two_writers_at_once_lose_nothing() {
    let desk = Desk::new("keys-both");
    let names = [
        "new",
        "open",
        "save",
        "save_as",
        "preferences",
        "shortcuts",
        "export_open",
        "rename",
    ];
    let gate = Barrier::new(names.len());
    std::thread::scope(|scope| {
        for (at, name) in names.iter().enumerate() {
            let (desk, gate) = (&desk, &gate);
            scope.spawn(move || {
                let key = format!("cmd+f{}", at + 1);
                gate.wait();
                desk.set(name, &[&key]).expect("set");
            });
        }
    });
    for (at, name) in names.iter().enumerate() {
        assert_eq!(desk.keys_of(name), [format!("cmd+f{}", at + 1)], "{name}");
    }
}

#[test]
fn a_file_that_cannot_be_read_gives_the_defaults_and_is_only_replaced_by_a_full_reset() {
    let broken: [&[u8]; 5] = [
        b"{\"format\":\"aoto-keys\",",
        b"\xff\xfe",
        br#"{"format":"aoto-keys","version":2,"keys":{}}"#,
        br#"{"format":"aoto-keys","version":1,"keys":[]}"#,
        b"",
    ];
    let desk = Desk::new("keys-broken");
    let mut kept = Vec::new();
    for text in broken {
        std::fs::write(desk.file(), text).expect("write");
        let now = desk.home.overview();
        assert!(now.unreadable.is_some());
        assert_eq!(shown(&now, "save"), ["cmd+s"]);
        let refused = desk.set("save", &["cmd+b"]);
        assert!(
            matches!(refused, Err(KeyError::Setting { .. })),
            "{refused:?}"
        );
        assert_eq!(std::fs::read(desk.file()).expect("the file"), text);

        let now = desk.reset_all().expect("a full reset always works");
        let place = now.kept.expect("the old file is kept");
        assert!(!kept.contains(&place), "{place:?}");
        assert_eq!(std::fs::read(&place).expect("kept"), text);
        kept.push(place);
        assert_eq!(desk.home.overview().unreadable, None);
        desk.set("save", &["cmd+b"]).expect("usable again");
    }
}

#[test]
fn a_full_reset_writes_nothing_when_nothing_was_changed() {
    let desk = Desk::new("keys-reset");
    assert_eq!(desk.reset_all().expect("reset").kept, None);
    assert_eq!(desk.files(), [""; 0]);
    desk.set("save", &["cmd+b"]).expect("set");
    assert_eq!(desk.reset_all().expect("reset").kept, None);
    assert_eq!(desk.keys_of("save"), ["cmd+s"]);
    assert_eq!(desk.files().len(), 1);
}

#[test]
fn a_link_in_the_place_of_the_file_is_not_followed_and_a_full_reset_moves_the_link() {
    let desk = Desk::new("keys-link");
    let other = desk.folder.dir.join("other.json");
    std::fs::write(&other, "mine").expect("write");
    std::os::unix::fs::symlink(&other, desk.file()).expect("link");
    assert!(desk.home.overview().unreadable.is_some());
    desk.set("save", &["cmd+b"]).expect_err("a link");
    let kept = desk.reset_all().expect("reset").kept.expect("kept");
    assert!(kept.is_symlink());
    assert_eq!(std::fs::read_to_string(&other).expect("other"), "mine");
}

/// `at` 番目の書き込みで失敗するディスク。
struct Failing {
    at: usize,
    count: std::sync::atomic::AtomicUsize,
}

aoto_props::files!(Failing);

impl Over for Failing {
    fn under(&self) -> &dyn Files {
        &Disk
    }

    fn around<T>(&self, op: Op, act: impl FnOnce() -> std::io::Result<T>) -> std::io::Result<T> {
        let writes = matches!(
            op,
            Op::Create | Op::Write | Op::Sync | Op::Rename | Op::SyncDir
        );
        if writes
            && self
                .count
                .fetch_add(1, std::sync::atomic::Ordering::Relaxed)
                == self.at
        {
            return Err(std::io::Error::other("the disk failed"));
        }
        act()
    }
}

#[test]
fn a_disk_that_fails_anywhere_leaves_the_old_keys_or_the_new_ones() {
    let mut failures = 0;
    for at in 0..16 {
        let desk = Desk::new("keys-fault");
        desk.set("save", &["cmd+b"]).expect("set");
        let failing = Failing {
            at,
            count: std::sync::atomic::AtomicUsize::new(0),
        };
        let keys = ["cmd+j".to_owned()];
        let done = desk.with(failing, |home, task| home.set(task, "save", &keys, false));
        let now = desk.keys_of("save");
        let written = matches!(&done, Err(KeyError::File(error)) if error.written().is_some());
        let expected = if done.is_ok() || written {
            "cmd+j"
        } else {
            "cmd+b"
        };
        assert_eq!(now, [expected], "{at}: {done:?}");
        failures += usize::from(done.is_err());
    }
    assert!(failures >= 3, "{failures}");
}

/// 矢印の向きごとに行が分かれる前 (#566) の aoto が書いたファイル: そのとき替えられた 84 の操作のすべてに、人の選んだキーが入っている。操作の
/// 名前を変えると、選んだキーが失われるので、ここで落ちる。替えられなかった `slot_select` は、手で書いてあっても使わず、消しもしない。
#[test]
fn every_key_chosen_before_the_arrows_had_rows_of_their_own_is_still_there() {
    let text = include_str!("../fixtures/keys-before-566.json");
    let written: serde_json::Value = serde_json::from_str(text).expect("the file of before");
    let chosen = written["keys"].as_object().expect("keys");
    assert_eq!(chosen.len(), 85);
    let desk = Desk::new("keys-before-566");
    std::fs::write(desk.file(), text).expect("write");
    let check = |now: &Overview| {
        let skipped: Vec<_> = now.skipped.iter().map(|own| &own.operation).collect();
        assert_eq!(skipped, ["slot_select"]);
        for (operation, keys) in chosen {
            if operation != "slot_select" {
                assert_eq!(
                    &serde_json::json!(shown(now, operation)),
                    keys,
                    "{operation}"
                );
            }
        }
    };
    check(&desk.home.overview());
    let now = desk
        .set("slot_select_left", &["h"])
        .expect("a row of its own");
    assert_eq!(shown(&now, "slot_select_left"), ["h"]);
    check(&now);
    let kept = std::fs::read_to_string(desk.file()).expect("the file");
    let kept: serde_json::Value = serde_json::from_str(&kept).expect("json");
    assert_eq!(kept["keys"]["slot_select"], chosen["slot_select"]);
}
