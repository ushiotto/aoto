//! 途中で「落ちる」ディスク。
//!
//! ファイルは本物のフォルダに書くが、装置に届くのを待つところ (fsync) は、届いたと覚えるだけ。決めた回数めの操作の途中で、そのとき
//! あったものを写しておく: プロセスだけが落ちたときに残るもの (書いたものすべて) と、電源が切れたときに残るもの (届いたものだけ)。

use std::collections::{BTreeMap, HashMap};
use std::ffi::{OsStr, OsString};
use std::fs::File;
use std::os::unix::fs::MetadataExt as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, MutexGuard, PoisonError};

use aoto_file::removal::Permit;
use aoto_file::{Dir, Disk, Files, Replace};

/// フォルダの名前とファイルの名前ごとの、中身。
pub type Contents = BTreeMap<(OsString, OsString), Vec<u8>>;

/// 落ちた瞬間。
#[derive(Debug, Clone)]
pub struct Crash {
    /// そのときまでに答えていた、いちばん新しい状態。
    pub answered: usize,
    pub process: Contents,
    pub power: Contents,
}

#[derive(Debug, Default)]
struct Inside {
    folders: Vec<PathBuf>,
    operations: usize,
    dies_at: Option<usize>,
    fails_at: Option<usize>,
    answered: usize,
    crash: Option<Crash>,
    /// 装置に届いた中身 (i ノードごと)。
    reached: HashMap<u64, Vec<u8>>,
    /// 装置に届いた名前。
    names: HashMap<OsString, BTreeMap<OsString, u64>>,
}

/// フォルダ `dir` の、ふつうのファイルの名前と i ノード。
fn listed(dir: &Path) -> BTreeMap<OsString, u64> {
    let entries = std::fs::read_dir(dir).into_iter().flatten().flatten();
    let files = entries.filter_map(|entry| {
        let found = entry.metadata().ok().filter(std::fs::Metadata::is_file)?;
        Some((entry.file_name(), found.ino()))
    });
    files.collect()
}

fn name_of(dir: &Path) -> OsString {
    dir.file_name().expect("a folder").to_owned()
}

impl Inside {
    /// 操作を 1 つ始める。返すのは、この途中で落ちるかと、失敗するか。
    fn operation(&mut self) -> (bool, bool) {
        self.operations += 1;
        let now = Some(self.operations);
        (self.dies_at == now, self.fails_at == now)
    }

    fn die(&mut self) {
        let mut process = Contents::new();
        let mut power = Contents::new();
        for dir in &self.folders {
            let folder = name_of(dir);
            for name in listed(dir).into_keys() {
                let bytes = std::fs::read(dir.join(&name)).expect("read");
                process.insert((folder.clone(), name), bytes);
            }
            for (name, inode) in self.names.get(&folder).into_iter().flatten() {
                let bytes = self.reached.get(inode).cloned().unwrap_or_default();
                power.insert((folder.clone(), name.clone()), bytes);
            }
        }
        self.crash = Some(Crash {
            answered: self.answered,
            process,
            power,
        });
    }
}

/// テスト 1 つぶんのフォルダ。捨てると消える。
pub struct Folder(pub PathBuf);

impl Folder {
    pub fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let own = NEXT.fetch_add(1, Ordering::Relaxed);
        let name = format!("aoto-apart-{}-{own}", std::process::id());
        let dir = std::env::temp_dir().join(name);
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("dir");
        Self(dir)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[expect(clippy::disallowed_types, reason = "テストの道具。App は持たない")]
type Shared = Arc<std::sync::Mutex<Inside>>;

#[derive(Clone, Default)]
pub struct Mortal(Shared);

impl Mortal {
    /// `folders` にあるものは、もう装置に届いている。
    pub fn new(folders: Vec<PathBuf>) -> Self {
        let mut inside = Inside::default();
        for dir in &folders {
            let names = listed(dir);
            for (name, inode) in &names {
                let bytes = std::fs::read(dir.join(name)).expect("read");
                inside.reached.insert(*inode, bytes);
            }
            inside.names.insert(name_of(dir), names);
        }
        inside.folders = folders;
        Self(Arc::new(inside.into()))
    }

    fn inside(&self) -> MutexGuard<'_, Inside> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// これから `dies` 回めの操作の途中で落ち、`fails` 回めの操作が失敗する。
    pub fn arm(&self, dies: Option<usize>, fails: Option<usize>) {
        let mut inside = self.inside();
        let from = inside.operations;
        inside.dies_at = dies.map(|own| from + own);
        inside.fails_at = fails.map(|own| from + own);
    }

    /// 状態 `answered` までを答えた。
    pub fn answered(&self, answered: usize) {
        let mut inside = self.inside();
        inside.answered = inside.answered.max(answered);
    }

    /// いま落ちたとしたら。
    pub fn dies_now(&self) -> Crash {
        let mut inside = self.inside();
        let before = inside.crash.take();
        inside.die();
        std::mem::replace(&mut inside.crash, before).expect("just died")
    }

    pub fn crash(&self) -> Option<Crash> {
        self.inside().crash.clone()
    }

    fn act<T>(&self, act: impl FnOnce() -> std::io::Result<T>) -> std::io::Result<T> {
        let mut inside = self.inside();
        let (dies, fails) = inside.operation();
        if dies {
            inside.die();
        }
        if fails {
            return Err(std::io::Error::other("the disk failed"));
        }
        act()
    }
}

impl Files for Mortal {
    fn create(&self, dir: &Dir, name: &OsStr, mode: u32) -> std::io::Result<File> {
        let file = self.act(|| Disk.create(dir, name, mode))?;
        // 消えたファイルの番号が、また使われることがある。
        self.inside().reached.remove(&file.metadata()?.ino());
        Ok(file)
    }

    fn write(&self, file: &mut File, bytes: &[u8]) -> std::io::Result<()> {
        let mut inside = self.inside();
        let (dies, fails) = inside.operation();
        let (first, rest) = bytes.split_at(bytes.len() / 2);
        Disk.write(file, first)?;
        if dies {
            inside.die();
        }
        if fails {
            return Err(std::io::ErrorKind::StorageFull.into());
        }
        Disk.write(file, rest)
    }

    fn sync(&self, file: &File) -> std::io::Result<()> {
        self.act(|| Ok(()))?;
        let inode = file.metadata()?.ino();
        let mut inside = self.inside();
        let places = inside.folders.iter().flat_map(|dir| {
            let names = listed(dir).into_iter();
            names.map(|(name, inode)| (dir.join(name), inode))
        });
        let found = places.into_iter().find(|(_, own)| *own == inode);
        if let Some((path, _)) = found {
            let bytes = std::fs::read(path)?;
            inside.reached.insert(inode, bytes);
        }
        Ok(())
    }

    fn rename(&self, dir: &Dir, from: &OsStr, to: &OsStr, replace: Replace) -> std::io::Result<()> {
        self.act(|| Disk.rename(dir, from, to, replace))
    }

    fn sync_dir(&self, dir: &Dir) -> std::io::Result<()> {
        self.act(|| Ok(()))?;
        let names = listed(dir.path());
        self.inside().names.insert(name_of(dir.path()), names);
        Ok(())
    }

    fn relocate(&self, from: &Dir, name: &OsStr, to: &Dir, new: &OsStr) -> std::io::Result<()> {
        self.act(|| Disk.relocate(from, name, to, new))
    }

    fn unlink(&self, dir: &Dir, name: &OsStr, permit: Permit) -> std::io::Result<()> {
        self.act(|| Disk.unlink(dir, name, permit))
    }
}
