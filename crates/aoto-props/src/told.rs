//! どこに触ったかを知らせるディスク ([`Told`])。
//!
//! 数えるのは、パスかフォルダから始まる操作 (開く・見る・作る・名前を変える・消す)。開いてあるファイルの読み書きは、数えない: その前に、
//! 必ず開いている。書き出し (`sync`) は、待たずに済ませる。

use std::ffi::OsStr;
use std::fs::{File, Metadata};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, Sender};

use aoto_file::removal::Permit;
use aoto_file::{Dir, Disk, Files, Replace, Which};

use crate::Over;

/// 触ったところを、1 つずつ知らせるディスク。
#[derive(Clone)]
pub struct Told(Sender<PathBuf>);

impl Told {
    /// ディスクと、触ったところを聞く口。
    #[must_use]
    pub fn new() -> (Self, Touched) {
        let (tell, told) = channel();
        let own = Vec::new();
        (Self(tell), Touched { told, own })
    }

    fn at(&self, path: &Path) {
        // 聞く側が先に終わっていても、よい。
        let _ = self.0.send(path.to_owned());
    }
}

crate::files!(Told);
impl Over for Told {
    fn open_folder(&self, which: Which<'_>) -> std::io::Result<Dir> {
        match which {
            Which::At(path) | Which::Exactly(path) => self.at(path),
            Which::From(dir, _) | Which::Inside(dir, _) => self.at(dir.path()),
        }
        Disk.open_folder(which)
    }

    fn open_file(&self, path: &Path) -> std::io::Result<File> {
        self.at(path);
        Disk.open_file(path)
    }

    fn metadata(&self, path: &Path) -> std::io::Result<Metadata> {
        self.at(path);
        Disk.metadata(path)
    }

    fn real_path(&self, path: &Path) -> std::io::Result<PathBuf> {
        self.at(path);
        Disk.real_path(path)
    }

    fn create(&self, dir: &Dir, name: &OsStr, mode: u32) -> std::io::Result<File> {
        self.at(dir.path());
        Disk.create(dir, name, mode)
    }

    fn length_of(&self, dir: &Dir, name: &OsStr) -> std::io::Result<Option<(bool, u64)>> {
        self.at(dir.path());
        Disk.length_of(dir, name)
    }

    fn rename(&self, dir: &Dir, from: &OsStr, to: &OsStr, replace: Replace) -> std::io::Result<()> {
        self.at(dir.path());
        Disk.rename(dir, from, to, replace)
    }

    fn relocate(&self, from: &Dir, name: &OsStr, to: &Dir, new: &OsStr) -> std::io::Result<()> {
        self.at(from.path());
        self.at(to.path());
        Disk.relocate(from, name, to, new)
    }

    fn unlink(&self, dir: &Dir, name: &OsStr, permit: Permit) -> std::io::Result<()> {
        self.at(dir.path());
        Disk.unlink(dir, name, permit)
    }

    fn make(&self, dir: &Dir, name: &OsStr) -> std::io::Result<()> {
        self.at(dir.path());
        Disk.make(dir, name)
    }

    fn unlink_folder(&self, dir: &Dir, name: &OsStr, permit: Permit) -> std::io::Result<()> {
        self.at(dir.path());
        Disk.unlink_folder(dir, name, permit)
    }

    fn free(&self, dir: &Dir) -> std::io::Result<u64> {
        self.at(dir.path());
        Disk.free(dir)
    }

    fn sync(&self, _: &File) -> std::io::Result<()> {
        Ok(())
    }

    fn sync_dir(&self, dir: &Dir) -> std::io::Result<()> {
        self.at(dir.path());
        Ok(())
    }
}

/// [`Told`] の触ったところ。
pub struct Touched {
    told: Receiver<PathBuf>,
    own: Vec<PathBuf>,
}

impl Touched {
    /// もうあるフォルダ `own` (aoto 自身の復旧用のフォルダ) の中は、これから数えない。リンクをたどったパスでも。
    pub fn spare(&mut self, own: &Path) {
        self.own.push(own.to_owned());
        self.own.extend(std::fs::canonicalize(own));
    }

    /// 前に尋ねてから触ったところ。
    #[must_use]
    pub fn since(&self) -> Vec<PathBuf> {
        let outside = |path: &PathBuf| !self.own.iter().any(|own| path.starts_with(own));
        self.told.try_iter().filter(outside).collect()
    }

    /// 錠の外で進むところ。触ってよいので、忘れる。
    pub fn apart<T>(&self, outside: impl FnOnce() -> T) -> T {
        let done = outside();
        while self.told.try_recv().is_ok() {}
        done
    }
}
