//! テスト用: ファイルシステムの操作に失敗を差し込む ([`Faulty`])。`save.rs` と `journal.rs` が使う。

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use aoto_core::{Command, Session};
use aoto_file::removal::Permit;
use aoto_file::{Dir, Disk, Files, Replace};

/// 保存がファイルシステムに頼む操作。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Op {
    Create,
    Write,
    Sync,
    Rename,
    SyncDir,
    Relocate,
    Remove,
    Make,
    RemoveFolder,
}

/// 差し込む失敗。`at` は、何番めの操作か (0 始まり)。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fault {
    None,
    /// その操作をせずに (`after` なら、してから) 失敗を返す。そのあとの操作は、ふつうに動く。
    Fail {
        at: usize,
        after: bool,
    },
    /// その操作をせずに (`after` なら、してから) 止まる。そのあとの操作は、何もせずに失敗する。
    Crash {
        at: usize,
        after: bool,
    },
    /// その操作が書き込みなら、半分だけ書いて「空きがない」で失敗する。
    Full {
        at: usize,
    },
}

/// 失敗を差し込めるファイルシステム。操作そのものは本物のディスクに対して行う。
pub struct Faulty {
    fault: Fault,
    log: RefCell<Vec<Op>>,
    dead: Cell<bool>,
}

impl Faulty {
    pub fn new(fault: Fault) -> Self {
        Self {
            fault,
            log: RefCell::new(Vec::new()),
            dead: Cell::new(false),
        }
    }

    /// 頼まれた操作の並び (止まったあとに頼まれたものは入らない)。
    pub fn log(&self) -> Vec<Op> {
        self.log.borrow().clone()
    }

    fn run<T>(&self, op: Op, act: impl FnOnce() -> std::io::Result<T>) -> std::io::Result<T> {
        if self.dead.get() {
            return Err(std::io::Error::other("the process is gone"));
        }
        let index = self.log.borrow().len();
        self.log.borrow_mut().push(op);
        let injected = || std::io::Error::other(format!("injected at {op:?}"));
        match self.fault {
            Fault::Fail { at, after } if at == index => {
                if after {
                    act()?;
                }
                Err(injected())
            }
            Fault::Crash { at, after } if at == index => {
                let done = if after { act().map(drop) } else { Ok(()) };
                self.dead.set(true);
                done.and(Err(injected()))
            }
            _ => act(),
        }
    }
}

impl Files for Faulty {
    fn create(&self, dir: &Dir, name: &OsStr, mode: u32) -> std::io::Result<File> {
        self.run(Op::Create, || Disk.create(dir, name, mode))
    }

    fn write(&self, file: &mut File, bytes: &[u8]) -> std::io::Result<()> {
        let index = self.log.borrow().len();
        if self.fault == (Fault::Full { at: index }) && !self.dead.get() {
            self.log.borrow_mut().push(Op::Write);
            Disk.write(file, &bytes[..bytes.len() / 2])?;
            return Err(std::io::ErrorKind::StorageFull.into());
        }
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

    fn make(&self, dir: &Dir, name: &OsStr) -> std::io::Result<()> {
        self.run(Op::Make, || Disk.make(dir, name))
    }

    fn unlink_folder(&self, dir: &Dir, name: &OsStr, permit: Permit) -> std::io::Result<()> {
        self.run(Op::RemoveFolder, || Disk.unlink_folder(dir, name, permit))
    }

    fn unlink(&self, dir: &Dir, name: &OsStr, permit: Permit) -> std::io::Result<()> {
        self.run(Op::Remove, || Disk.unlink(dir, name, permit))
    }
}

/// フォルダ `dir` の中のファイルの名前と中身。
pub fn files_in(dir: &Path) -> BTreeMap<String, Vec<u8>> {
    std::fs::read_dir(dir)
        .expect("list")
        .flatten()
        .filter(|entry| entry.path().is_file())
        .map(|entry| {
            (
                entry.file_name().to_string_lossy().into_owned(),
                std::fs::read(entry.path()).expect("read"),
            )
        })
        .collect()
}

/// テスト 1 つぶんの、空のフォルダ。
pub struct Folder {
    pub dir: PathBuf,
}

impl Folder {
    pub fn new(name: &str) -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "aoto-durable-{name}-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("dir");
        Self { dir }
    }

    pub fn song(&self) -> PathBuf {
        self.dir.join("song.aoto")
    }

    /// フォルダの中のファイルの名前と中身。
    pub fn files(&self) -> BTreeMap<String, Vec<u8>> {
        files_in(&self.dir)
    }

    pub fn names(&self) -> Vec<String> {
        self.files().into_keys().collect()
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// テンポだけが違うセッション。
pub fn session(bpm: f64) -> Session {
    let mut session = Session::demo();
    session.dispatch(&Command::TempoSet { bpm }).expect("tempo");
    session
}
