//! aoto の排他を守らない書き手が、保存の途中で割り込んでも、その人の版も、その人のファイルも失わないこと。

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::fs::File;
use std::path::Path;

use crate::faults::{session, Folder, Op};
use aoto_core::Session;
use aoto_file::removal::Permit;
use aoto_file::{
    Belief, Conflict, Dir, Disk, FileError, Files, Identify, Identity, Replace, LOCK_WAIT,
};

fn bytes(session: &Session) -> Vec<u8> {
    aoto_file::format::encode(session)
        .expect("encode")
        .into_bytes()
}

/// `at` 番めの操作の直前 (`after` なら直後) に、1 度だけ `act` をするファイルシステム。
struct Interrupted<F> {
    at: usize,
    after: bool,
    act: F,
    log: RefCell<Vec<Op>>,
    done: Cell<bool>,
}

impl<F: Fn()> Interrupted<F> {
    fn new(at: usize, after: bool, act: F) -> Self {
        Self {
            at,
            after,
            act,
            log: RefCell::default(),
            done: Cell::default(),
        }
    }

    fn run<T>(&self, op: Op, act: impl FnOnce() -> T) -> T {
        let index = self.log.borrow().len();
        self.log.borrow_mut().push(op);
        let mine = index == self.at;
        if mine && !self.after {
            (self.act)();
        }
        let done = act();
        if mine && self.after {
            (self.act)();
        }
        self.done.set(self.done.get() || mine);
        done
    }
}

impl<F: Fn()> Files for Interrupted<F> {
    fn create(&self, dir: &Dir, name: &OsStr, mode: u32) -> std::io::Result<File> {
        self.run(Op::Create, || Disk.create(dir, name, mode))
    }
    fn write(&self, file: &mut File, bytes: &[u8]) -> std::io::Result<()> {
        self.run(Op::Write, || Disk.write(file, bytes))
    }
    fn sync(&self, file: &File) -> std::io::Result<()> {
        self.run(Op::Sync, || Disk.sync(file))
    }
    fn rename(&self, dir: &Dir, from: &OsStr, to: &OsStr, replace: Replace) -> std::io::Result<()> {
        self.run(Op::Rename, || Disk.rename(dir, from, to, replace))
    }
    fn sync_dir(&self, dir: &Dir) -> std::io::Result<()> {
        self.run(Op::SyncDir, || Disk.sync_dir(dir))
    }
    fn relocate(&self, from: &Dir, name: &OsStr, to: &Dir, new: &OsStr) -> std::io::Result<()> {
        self.run(Op::Relocate, || Disk.relocate(from, name, to, new))
    }
    fn unlink(&self, dir: &Dir, name: &OsStr, permit: Permit) -> std::io::Result<()> {
        self.run(Op::Remove, || Disk.unlink(dir, name, permit))
    }
}

/// ほかの書き手の、書き方の名前と、書き方。
type Writer = (&'static str, fn(&Path, &[u8]));

/// その場で書き換える、別のファイルで置き換える。
fn writers() -> [Writer; 2] {
    [
        ("その場", |song, theirs| {
            std::fs::write(song, theirs).expect("theirs");
        }),
        ("置き換え", |song, theirs| {
            let aside = song.with_extension("theirs");
            std::fs::write(&aside, theirs).expect("theirs");
            std::fs::rename(&aside, song).expect("theirs");
        }),
    ]
}

fn has(files: &BTreeMap<String, Vec<u8>>, content: &[u8]) -> bool {
    files.values().any(|found| found == content)
}

/// 指摘 2 (#118): 比べたあとで書かれた別の版が、置き換えで消えていた。どの操作の前後に割り込まれても、その版は、
/// もとの名前か、隣の見える名前にある。通ったと答えるのは、割り込みが置き換えの済んだあとだったときだけ。
#[test]
fn a_version_written_at_any_moment_of_a_save_is_never_lost() {
    let (old, ours, theirs) = (session(100.0), session(110.0), bytes(&session(200.0)));
    for (how, write) in writers() {
        for at in 0..12 {
            for after in [false, true] {
                let what = format!("操作 {at} の{} ({how})", if after { "後" } else { "前" });
                let folder = Folder::new("contested");
                let song = folder.song();
                let base = aoto_file::save(&song, &old, Belief::Absent).expect("old");
                let files = Interrupted::new(at, after, || write(&song, &theirs));
                let saved =
                    aoto_file::save_with(&files, LOCK_WAIT, &song, &ours, Belief::Holds(base));
                if !files.done.get() {
                    saved.expect("nobody interrupted");
                    continue;
                }
                let now = folder.files();
                assert!(has(&now, &theirs), "{what}: 別の版が消えました: {saved:?}");
                assert!(
                    now.iter()
                        .all(|(name, found)| *found != theirs || !name.starts_with('.')),
                    "{what}: 別の版が、見えない名前にだけ残りました: {:?}",
                    now.keys()
                );
                match saved {
                    // 置き換えたあとの割り込み。もとの名前にあるのは、あとから書いた人の版。
                    Ok(_) => assert_eq!(now["song.aoto"], theirs, "{what}"),
                    Err(FileError::Conflict {
                        reason: Conflict::Changed,
                        found,
                        ..
                    }) => {
                        assert_eq!(now["song.aoto"], theirs, "{what}");
                        assert_eq!(found, Some(Identity::of(&theirs)), "{what}");
                    }
                    // 入れ替えた直後に、その人の版で上書きされた。この保存の中身は残っていないので、通ったとは答えない。
                    // 入れ替わりに出てきた、もとの版も消さない。
                    Err(FileError::Displaced(displaced)) => {
                        assert_eq!(displaced.written, None, "{what}");
                        assert_eq!(now["song.aoto"], theirs, "{what}");
                        assert_eq!(displaced.found, Some(Identity::of(&theirs)), "{what}");
                        let kept = std::fs::read(&displaced.kept).expect("kept");
                        assert_eq!(kept, bytes(&old), "{what}");
                        std::fs::remove_file(displaced.kept).expect("the user is done with it");
                    }
                    Err(other) => panic!("{what}: {other}"),
                }
                // 次の保存は、いまある版を確かめたうえでなら通り、何も残さない。
                let theirs = Identity::of(&theirs);
                aoto_file::save(&song, &ours, Belief::Holds(theirs)).expect("again");
                assert_eq!(folder.names(), [".song.aoto.lock", "song.aoto"], "{what}");
            }
        }
    }
}

/// 保存する中身と同じものがもうあった場所でも、比べたあとの更新は消えない (レビューの再現)。
#[test]
fn a_save_over_an_equal_file_does_not_hide_a_later_version() {
    let folder = Folder::new("contested-equal");
    let song = folder.song();
    let ours = session(110.0);
    let theirs = bytes(&session(200.0));
    aoto_file::save(&song, &ours, Belief::Absent).expect("the same content");
    let files = Interrupted::new(1, false, || std::fs::write(&song, &theirs).expect("theirs"));
    let error = aoto_file::save_with(&files, LOCK_WAIT, &song, &ours, Belief::Absent)
        .expect_err("another version");
    assert!(matches!(error, FileError::Conflict { .. }), "{error}");
    assert_eq!(std::fs::read(&song).expect("read"), theirs);
}

/// 比べたあとで消された・フォルダに替わったファイルも、黙って作り直さない・置き換えない。
#[test]
fn a_file_that_vanished_or_became_a_folder_is_not_replaced() {
    for folder_instead in [false, true] {
        let folder = Folder::new("contested-gone");
        let song = folder.song();
        let base = aoto_file::save(&song, &session(100.0), Belief::Absent).expect("old");
        let files = Interrupted::new(6, false, || {
            std::fs::remove_file(&song).expect("remove");
            if folder_instead {
                std::fs::create_dir(&song).expect("dir");
                std::fs::write(song.join("notes"), "mine").expect("notes");
            }
        });
        let new = session(110.0);
        aoto_file::save_with(&files, LOCK_WAIT, &song, &new, Belief::Holds(base))
            .expect_err("it is not the file that was compared");
        if folder_instead {
            assert_eq!(std::fs::read(song.join("notes")).expect("notes"), b"mine");
        } else {
            assert!(!song.exists());
        }
        assert_eq!(folder.names(), [".song.aoto.lock"], "書きかけが残りました");
    }
}

/// 指摘 1 (#118): 書きかけの名前に、ほかの誰かのファイルが来たら、曲にもしないし、消しもしない。
/// どの操作の前後に替わっても。
#[test]
fn a_file_put_in_the_place_of_a_temporary_file_is_neither_promoted_nor_removed() {
    let temporary = format!(".song.aoto.aoto-tmp-{}-0", std::process::id());
    let (old, ours) = (session(100.0), session(110.0));
    for exists in [false, true] {
        for at in 0..9 {
            for after in [false, true] {
                let what = format!("操作 {at} の{}", if after { "後" } else { "前" });
                let folder = Folder::new("contested-temporary");
                let song = folder.song();
                let belief = if exists {
                    Belief::Holds(aoto_file::save(&song, &old, Belief::Absent).expect("old"))
                } else {
                    Belief::Absent
                };
                let before = std::fs::read(&song).ok();
                let swapped = Cell::new(false);
                let files = Interrupted::new(at, after, || {
                    let name = folder.dir.join(&temporary);
                    if name.exists() {
                        std::fs::rename(&name, folder.dir.join("away")).expect("away");
                        std::fs::write(&name, "someone's").expect("theirs");
                        swapped.set(true);
                    }
                });
                let saved = aoto_file::save_with(&files, LOCK_WAIT, &song, &ours, belief);
                if !swapped.get() {
                    saved.expect("nobody interrupted");
                    continue;
                }
                // ただ 1 つ防げない瞬間: 消す直前 (確かめてから unlink まで)。「開いてあるこのファイルの名前を外す」操作が、
                // OS にない (docs/architecture.md の「言えること・言えないこと」)。
                if files.log.borrow().get(at) == Some(&Op::Remove) && !after {
                    continue;
                }
                let now = folder.files();
                assert!(has(&now, b"someone's"), "{what}: 消しました: {saved:?}");
                // 入れ替えたあとの書きかけの名前にあるのは、もとの版。そこへ来たファイルは、入れ替わりに出てきた別の版と
                // 見分けられない (曲の名前に戻して、断る)。守るのは、消さないことだけ。
                let displaced = std::fs::read(folder.dir.join("away")).ok() == before;
                if exists && displaced {
                    continue;
                }
                assert_ne!(
                    now.get("song.aoto").map(Vec::as_slice),
                    Some(&b"someone's"[..]),
                    "{what}: 曲にしました"
                );
                if saved.is_err() {
                    assert_eq!(now.get("song.aoto"), before.as_ref(), "{what}");
                }
            }
        }
    }
}

/// 指摘 5 (#118): 保存先にあるものが、プロジェクトファイルの上限より大きければ、読まずに断る。
#[test]
fn a_target_larger_than_any_project_is_refused_without_reading_it() {
    let folder = Folder::new("contested-huge");
    let huge = folder.dir.join("huge.wav");
    let file = File::create(&huge).expect("create");
    file.set_len(aoto_file::MAX_FILE_BYTES + 1).expect("sparse");
    std::os::unix::fs::symlink("huge.wav", folder.song()).expect("link");
    for belief in [Belief::Absent, Belief::Holds(Identity::of(b"old"))] {
        let error = aoto_file::save(&folder.song(), &session(100.0), belief).expect_err("huge");
        assert!(
            matches!(
                &error,
                FileError::Invalid {
                    source: aoto_file::InvalidFile::TooLarge { .. },
                    ..
                }
            ),
            "{error}"
        );
    }
    let error = aoto_file::identity_at(&folder.song()).expect_err("huge");
    assert!(matches!(error, FileError::Invalid { .. }), "{error}");
}

/// 比べたあとで別の版が書かれ、それと入れ替えたところで落ちた。次の書き手は、書きかけの名前にあるその版を、
/// 自分の書きかけだと思って消さない。
#[test]
fn a_crash_right_after_swapping_with_another_version_keeps_that_version() {
    struct Dying(std::path::PathBuf, Vec<u8>, Cell<bool>);
    impl Dying {
        fn alive(&self) -> std::io::Result<()> {
            if self.2.get() {
                return Err(std::io::Error::other("the process is gone"));
            }
            Ok(())
        }
    }
    impl Files for Dying {
        fn create(&self, dir: &Dir, name: &OsStr, mode: u32) -> std::io::Result<File> {
            self.alive()?;
            Disk.create(dir, name, mode)
        }
        fn write(&self, file: &mut File, bytes: &[u8]) -> std::io::Result<()> {
            self.alive()?;
            Disk.write(file, bytes)
        }
        fn sync(&self, file: &File) -> std::io::Result<()> {
            self.alive()?;
            Disk.sync(file)
        }
        fn rename(&self, dir: &Dir, from: &OsStr, to: &OsStr, how: Replace) -> std::io::Result<()> {
            self.alive()?;
            std::fs::write(&self.0, &self.1).expect("theirs");
            self.2.set(true);
            Disk.rename(dir, from, to, how)
        }
        fn sync_dir(&self, dir: &Dir) -> std::io::Result<()> {
            self.alive()?;
            Disk.sync_dir(dir)
        }
        fn relocate(&self, from: &Dir, name: &OsStr, to: &Dir, new: &OsStr) -> std::io::Result<()> {
            self.alive()?;
            Disk.relocate(from, name, to, new)
        }
        fn unlink(&self, dir: &Dir, name: &OsStr, permit: Permit) -> std::io::Result<()> {
            self.alive()?;
            Disk.unlink(dir, name, permit)
        }
    }
    let folder = Folder::new("contested-crash");
    let song = folder.song();
    let (old, ours, theirs) = (session(100.0), session(110.0), bytes(&session(200.0)));
    let base = aoto_file::save(&song, &old, Belief::Absent).expect("old");
    let files = Dying(song.clone(), theirs.clone(), Cell::default());
    aoto_file::save_with(&files, LOCK_WAIT, &song, &ours, Belief::Holds(base)).expect_err("crash");
    assert!(has(&folder.files(), &theirs));

    let there = Identity::of(&std::fs::read(&song).expect("read"));
    aoto_file::save(&song, &session(120.0), Belief::Holds(there)).expect("the next save");
    let now = folder.files();
    assert_eq!(now["song.other-1.aoto"], theirs);
    assert_eq!(now.len(), 3, "{:?}", now.keys());
}
