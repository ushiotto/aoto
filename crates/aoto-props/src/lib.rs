//! テストの小道具: ディスクの身代わり ([`Over`])。変えたい操作だけを書けば、残りは本物のディスク ([`Disk`]) が行う。
//!
//! ```
//! use aoto_file::Files;
//! use aoto_props::{Op, Over};
//!
//! /// 何も変えられないディスク。読むのは、本物と同じ。
//! struct Sealed;
//! aoto_props::files!(Sealed);
//! impl Over for Sealed {
//!     fn around<T>(&self, _: Op, _: impl FnOnce() -> std::io::Result<T>) -> std::io::Result<T> {
//!         Err(std::io::ErrorKind::PermissionDenied.into())
//!     }
//! }
//! let _: &dyn Files = &Sealed;
//! ```
//!
//! テストだけが使うクレート (`[dev-dependencies]` にだけ書く)。`aoto-file` の `src/` の中の単体テストからは使えない: そこでの
//! `Files` は、このクレートの知る `Files` とは別のものになる。`aoto-file/tests/` からは使える。

mod told;

pub use told::{Told, Touched};

use std::ffi::OsStr;
use std::fs::{File, Metadata};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use aoto_file::removal::Permit;
use aoto_file::{Dir, Disk, Files, Replace, Which};

#[doc(hidden)]
pub mod parts {
    //! [`crate::files`] が書く実装の使う名前。
    pub use std::ffi::OsStr;
    pub use std::fs::{File, Metadata};
    pub use std::io::Result;
    pub use std::path::{Path, PathBuf};
    pub use std::time::SystemTime;

    pub use aoto_file::removal::Permit;
    pub use aoto_file::{Dir, Files, Replace, Which};
}

/// ディスクの中身か名前を変える操作。[`Over::around`] を通るのは、これだけ (読む・見る・時計は通らない)。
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

/// 下のファイルシステム ([`Over::under`]) に頼み、書いた操作だけを変える。[`files`] と組で使う。
#[expect(
    clippy::missing_errors_doc,
    reason = "どの操作も、失敗するときは `Files` の同じ名前のものと同じ"
)]
pub trait Over {
    /// 頼む先。
    fn under(&self) -> &dyn Files {
        &Disk
    }

    /// 変える操作 1 つを、どう行うか。数える・途中で失敗する・前後に何かする身代わりは、これだけを書けばよい。
    /// 操作そのもの (下の `write` など) を書いたものは、ここを通らない。
    fn around<T>(&self, _op: Op, act: impl FnOnce() -> std::io::Result<T>) -> std::io::Result<T> {
        act()
    }

    fn open_folder(&self, which: Which<'_>) -> std::io::Result<Dir> {
        self.under().open_folder(which)
    }

    fn open_file(&self, path: &Path) -> std::io::Result<File> {
        self.under().open_file(path)
    }

    fn metadata(&self, path: &Path) -> std::io::Result<Metadata> {
        self.under().metadata(path)
    }

    fn real_path(&self, path: &Path) -> std::io::Result<PathBuf> {
        self.under().real_path(path)
    }

    fn create(&self, dir: &Dir, name: &OsStr, mode: u32) -> std::io::Result<File> {
        self.around(Op::Create, || self.under().create(dir, name, mode))
    }

    fn read(&self, file: &mut File, buffer: &mut [u8]) -> std::io::Result<usize> {
        self.under().read(file, buffer)
    }

    fn length_of(&self, dir: &Dir, name: &OsStr) -> std::io::Result<Option<(bool, u64)>> {
        self.under().length_of(dir, name)
    }

    fn write(&self, file: &mut File, bytes: &[u8]) -> std::io::Result<()> {
        self.around(Op::Write, || self.under().write(file, bytes))
    }

    fn sync(&self, file: &File) -> std::io::Result<()> {
        self.around(Op::Sync, || self.under().sync(file))
    }

    fn rename(&self, dir: &Dir, from: &OsStr, to: &OsStr, replace: Replace) -> std::io::Result<()> {
        self.around(Op::Rename, || self.under().rename(dir, from, to, replace))
    }

    fn sync_dir(&self, dir: &Dir) -> std::io::Result<()> {
        self.around(Op::SyncDir, || self.under().sync_dir(dir))
    }

    fn relocate(&self, from: &Dir, name: &OsStr, to: &Dir, new: &OsStr) -> std::io::Result<()> {
        self.around(Op::Relocate, || self.under().relocate(from, name, to, new))
    }

    fn unlink(&self, dir: &Dir, name: &OsStr, permit: Permit) -> std::io::Result<()> {
        self.around(Op::Remove, || self.under().unlink(dir, name, permit))
    }

    fn make(&self, dir: &Dir, name: &OsStr) -> std::io::Result<()> {
        self.around(Op::Make, || self.under().make(dir, name))
    }

    fn unlink_folder(&self, dir: &Dir, name: &OsStr, permit: Permit) -> std::io::Result<()> {
        let act = || self.under().unlink_folder(dir, name, permit);
        self.around(Op::RemoveFolder, act)
    }

    fn free(&self, dir: &Dir) -> std::io::Result<u64> {
        self.under().free(dir)
    }

    fn now(&self) -> SystemTime {
        self.under().now()
    }
}

/// [`Over`] を書いた型を [`Files`] にする: `files!(Slow);`、型の引数があれば `files!([F: Fn()] Meddling<F>);`。
///
/// どの `Over` にも実装を 1 度に付けることは、Rust の決まり (孤児規則) でできない。`Files` に操作を足すと、ここが
/// コンパイルできなくなるので、身代わりが新しい操作を黙って素通りさせることはない。
#[macro_export]
macro_rules! files {
    ([$($generics:tt)*] $own:ty) => {
        impl<$($generics)*> $crate::parts::Files for $own {
            fn open_folder(
                &self,
                which: $crate::parts::Which<'_>,
            ) -> $crate::parts::Result<$crate::parts::Dir> {
                $crate::Over::open_folder(self, which)
            }

            fn open_file(
                &self,
                path: &$crate::parts::Path,
            ) -> $crate::parts::Result<$crate::parts::File> {
                $crate::Over::open_file(self, path)
            }

            fn metadata(
                &self,
                path: &$crate::parts::Path,
            ) -> $crate::parts::Result<$crate::parts::Metadata> {
                $crate::Over::metadata(self, path)
            }

            fn real_path(
                &self,
                path: &$crate::parts::Path,
            ) -> $crate::parts::Result<$crate::parts::PathBuf> {
                $crate::Over::real_path(self, path)
            }

            fn create(
                &self,
                dir: &$crate::parts::Dir,
                name: &$crate::parts::OsStr,
                mode: u32,
            ) -> $crate::parts::Result<$crate::parts::File> {
                $crate::Over::create(self, dir, name, mode)
            }

            fn read(
                &self,
                file: &mut $crate::parts::File,
                buffer: &mut [u8],
            ) -> $crate::parts::Result<usize> {
                $crate::Over::read(self, file, buffer)
            }

            fn length_of(
                &self,
                dir: &$crate::parts::Dir,
                name: &$crate::parts::OsStr,
            ) -> $crate::parts::Result<Option<(bool, u64)>> {
                $crate::Over::length_of(self, dir, name)
            }

            fn write(
                &self,
                file: &mut $crate::parts::File,
                bytes: &[u8],
            ) -> $crate::parts::Result<()> {
                $crate::Over::write(self, file, bytes)
            }

            fn sync(&self, file: &$crate::parts::File) -> $crate::parts::Result<()> {
                $crate::Over::sync(self, file)
            }

            fn rename(
                &self,
                dir: &$crate::parts::Dir,
                from: &$crate::parts::OsStr,
                to: &$crate::parts::OsStr,
                replace: $crate::parts::Replace,
            ) -> $crate::parts::Result<()> {
                $crate::Over::rename(self, dir, from, to, replace)
            }

            fn sync_dir(&self, dir: &$crate::parts::Dir) -> $crate::parts::Result<()> {
                $crate::Over::sync_dir(self, dir)
            }

            fn relocate(
                &self,
                from: &$crate::parts::Dir,
                name: &$crate::parts::OsStr,
                to: &$crate::parts::Dir,
                new: &$crate::parts::OsStr,
            ) -> $crate::parts::Result<()> {
                $crate::Over::relocate(self, from, name, to, new)
            }

            fn unlink(
                &self,
                dir: &$crate::parts::Dir,
                name: &$crate::parts::OsStr,
                permit: $crate::parts::Permit,
            ) -> $crate::parts::Result<()> {
                $crate::Over::unlink(self, dir, name, permit)
            }

            fn make(
                &self,
                dir: &$crate::parts::Dir,
                name: &$crate::parts::OsStr,
            ) -> $crate::parts::Result<()> {
                $crate::Over::make(self, dir, name)
            }

            fn unlink_folder(
                &self,
                dir: &$crate::parts::Dir,
                name: &$crate::parts::OsStr,
                permit: $crate::parts::Permit,
            ) -> $crate::parts::Result<()> {
                $crate::Over::unlink_folder(self, dir, name, permit)
            }

            fn free(&self, dir: &$crate::parts::Dir) -> $crate::parts::Result<u64> {
                $crate::Over::free(self, dir)
            }

            fn now(&self) -> $crate::parts::SystemTime {
                $crate::Over::now(self)
            }
        }
    };
    ($own:ty) => {
        $crate::files!([] $own);
    };
}
