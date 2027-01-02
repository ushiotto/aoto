//! ファイルシステムに触る操作の口 ([`Files`]) と、本物のディスク ([`Disk`])。
//!
//! 名前を付け替えるのは [`crate::moves`]、消すのは [`crate::removal`] だけが呼ぶ (`aoto-harness/tests/layering.rs` が見る)。

use std::ffi::OsStr;
use std::fs::{File, Metadata};
use std::io::{Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

use crate::dir::{durable, Dir};
use crate::removal::Permit;
use crate::watched::{touched, touched_open};
use crate::Progress;

/// 置き換えるとき、置き換える先にもうあるものをどうするか。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Replace {
    /// あれば、置き換える。あったものは、なくなる。
    Existing,
    /// あるものと、入れ替える: あったものは、もとの名前のほうに残る。何もなければ失敗する (`NotFound`)。
    /// 入れ替えを 1 つの操作でできないファイルシステムでは、何もせずに失敗する (`Unsupported`)。
    Swap,
    /// 何かあれば、置き換えずに失敗する (`AlreadyExists`)。
    Never,
}

/// どのフォルダを開くか ([`Files::open_folder`])。
#[derive(Debug, Clone, Copy)]
pub enum Which<'a> {
    /// このパスのフォルダ。途中のリンクも、最後のリンクもたどる。
    At(&'a Path),
    /// このパスのフォルダ。最後がリンクなら、開かない。
    Exactly(&'a Path),
    /// 開いてあるフォルダから見た、このパスのフォルダ。リンクはたどる。
    From(&'a Dir, &'a Path),
    /// 開いてあるフォルダの中の、この名前のフォルダ。リンクなら、開かない。
    Inside(&'a Dir, &'a OsStr),
}

/// 保存がファイルシステムに頼む操作。どれも、開いてあるフォルダ ([`Dir`]) の中の名前に対して行う。
///
/// ふだんの実装は [`Disk`]。テストは、これを包んで、決めた操作で失敗する・止まる実装を作る (`aoto-props` の `Over`)。
/// どの操作にも、もとの実装はない: 包むものが 1 つ頼み忘れると、包んだ先を黙って素通りするので、コンパイルで止める。
pub trait Files {
    /// フォルダを開く。答えないボリュームでは、いつまでも返らないことがある。
    ///
    /// # Errors
    ///
    /// フォルダがない・開けないとき。
    fn open_folder(&self, which: Which<'_>) -> std::io::Result<Dir>;

    /// パス `path` のファイルを、読むために開く。リンクはたどる。
    ///
    /// # Errors
    ///
    /// ファイルがない・開けないとき。
    fn open_file(&self, path: &Path) -> std::io::Result<File>;

    /// パス `path` にあるもの。リンクはたどる。
    ///
    /// # Errors
    ///
    /// 何もない・見られないとき。
    fn metadata(&self, path: &Path) -> std::io::Result<Metadata>;

    /// パス `path` の、リンクをすべてたどった書き方。
    ///
    /// # Errors
    ///
    /// 何もない・たどれないとき。
    fn real_path(&self, path: &Path) -> std::io::Result<PathBuf>;

    /// `dir` の `name` に、新しいファイルを権限 `mode` で作る。その名前にもう何かあれば失敗する (`AlreadyExists`)。
    ///
    /// # Errors
    ///
    /// 作れないとき。
    fn create(&self, dir: &Dir, name: &OsStr, mode: u32) -> std::io::Result<File>;

    /// ファイル `file` (音声と、比べるプロジェクトファイル) の続きを、`buffer` に入るだけ読む。返すのは、読んだ長さ (終わりなら 0)。
    ///
    /// # Errors
    ///
    /// 読めないとき。
    fn read(&self, file: &mut File, buffer: &mut [u8]) -> std::io::Result<usize>;

    /// `dir` の `name` の長さを、開かずに見る。なければ `None`。ふつうのファイルか (リンクは違う) と、長さ。
    ///
    /// # Errors
    ///
    /// 見られないとき。
    fn length_of(&self, dir: &Dir, name: &OsStr) -> std::io::Result<Option<(bool, u64)>>;

    /// `bytes` をすべて書く。
    ///
    /// # Errors
    ///
    /// 書ききれないとき (ディスクがいっぱいなど)。
    fn write(&self, file: &mut File, bytes: &[u8]) -> std::io::Result<()>;

    /// ファイルの中身を、装置に届くまで書き出す (`F_FULLFSYNC`)。
    ///
    /// # Errors
    ///
    /// 書き出せないとき。
    fn sync(&self, file: &File) -> std::io::Result<()>;

    /// `dir` の `from` を `to` という名前にする。`to` にあるものは、`replace` のとおりに扱う。呼ぶのは [`crate::moves`] だけ。
    ///
    /// # Errors
    ///
    /// 置き換えられないとき。
    fn rename(&self, dir: &Dir, from: &OsStr, to: &OsStr, replace: Replace) -> std::io::Result<()>;

    /// フォルダ `dir` の中の名前の変更を、装置に届くまで書き出す。
    ///
    /// # Errors
    ///
    /// 書き出せないとき。
    fn sync_dir(&self, dir: &Dir) -> std::io::Result<()>;

    /// `from` の `name` を、別のフォルダ `to` の `new` という名前にする。そこに何かあれば失敗する (`AlreadyExists`)。
    ///
    /// # Errors
    ///
    /// 移せないとき。その場合、もとのまま。
    fn relocate(&self, from: &Dir, name: &OsStr, to: &Dir, new: &OsStr) -> std::io::Result<()>;

    /// `dir` の `name` のファイルを消す。`permit` を作れるのは [`crate::removal`] だけ。
    ///
    /// # Errors
    ///
    /// 消せないとき。
    fn unlink(&self, dir: &Dir, name: &OsStr, permit: Permit) -> std::io::Result<()>;

    /// `dir` の `name` に、空のフォルダを作る。その名前にもう何かあれば失敗する (`AlreadyExists`)。
    ///
    /// # Errors
    ///
    /// 作れないとき。
    fn make(&self, dir: &Dir, name: &OsStr) -> std::io::Result<()>;

    /// `dir` の `name` の空のフォルダを消す。`permit` を作れるのは [`crate::removal`] だけ。
    ///
    /// # Errors
    ///
    /// 消せないとき。空でないとき (`DirectoryNotEmpty`)。
    fn unlink_folder(&self, dir: &Dir, name: &OsStr, permit: Permit) -> std::io::Result<()>;

    /// `dir` のあるボリュームで、この利用者があと何バイト書けるか。
    ///
    /// # Errors
    ///
    /// 分からないとき。
    fn free(&self, dir: &Dir) -> std::io::Result<u64>;

    /// いまの時刻。隔離した日付と、その期限を数えるのに使う。
    fn now(&self) -> SystemTime;
}

/// `files` に頼み、読み書きが 1 つ終わるたびに、`progress` に伝える ([`Progress::answers`])。
pub struct Heard<F> {
    pub files: F,
    pub progress: Arc<Progress>,
}

impl<F> Heard<F> {
    fn answered<T>(&self, answer: std::io::Result<T>) -> std::io::Result<T> {
        self.progress.answer();
        answer
    }
}

impl<F: Files> Files for Heard<F> {
    fn open_folder(&self, which: Which<'_>) -> std::io::Result<Dir> {
        self.answered(self.files.open_folder(which))
    }

    fn open_file(&self, path: &Path) -> std::io::Result<File> {
        self.answered(self.files.open_file(path))
    }

    fn metadata(&self, path: &Path) -> std::io::Result<Metadata> {
        self.answered(self.files.metadata(path))
    }

    fn real_path(&self, path: &Path) -> std::io::Result<PathBuf> {
        self.answered(self.files.real_path(path))
    }

    fn create(&self, dir: &Dir, name: &OsStr, mode: u32) -> std::io::Result<File> {
        self.answered(self.files.create(dir, name, mode))
    }

    fn read(&self, file: &mut File, buffer: &mut [u8]) -> std::io::Result<usize> {
        self.answered(self.files.read(file, buffer))
    }

    fn length_of(&self, dir: &Dir, name: &OsStr) -> std::io::Result<Option<(bool, u64)>> {
        self.answered(self.files.length_of(dir, name))
    }

    fn write(&self, file: &mut File, bytes: &[u8]) -> std::io::Result<()> {
        self.answered(self.files.write(file, bytes))
    }

    fn sync(&self, file: &File) -> std::io::Result<()> {
        self.answered(self.files.sync(file))
    }

    fn rename(&self, dir: &Dir, from: &OsStr, to: &OsStr, replace: Replace) -> std::io::Result<()> {
        self.answered(self.files.rename(dir, from, to, replace))
    }

    fn sync_dir(&self, dir: &Dir) -> std::io::Result<()> {
        self.answered(self.files.sync_dir(dir))
    }

    fn relocate(&self, from: &Dir, name: &OsStr, to: &Dir, new: &OsStr) -> std::io::Result<()> {
        self.answered(self.files.relocate(from, name, to, new))
    }

    fn unlink(&self, dir: &Dir, name: &OsStr, permit: Permit) -> std::io::Result<()> {
        self.answered(self.files.unlink(dir, name, permit))
    }

    fn make(&self, dir: &Dir, name: &OsStr) -> std::io::Result<()> {
        self.answered(self.files.make(dir, name))
    }

    fn unlink_folder(&self, dir: &Dir, name: &OsStr, permit: Permit) -> std::io::Result<()> {
        self.answered(self.files.unlink_folder(dir, name, permit))
    }

    fn free(&self, dir: &Dir) -> std::io::Result<u64> {
        self.answered(self.files.free(dir))
    }

    fn now(&self) -> SystemTime {
        self.files.now()
    }
}

/// 指す先のファイルシステムに、そのまま頼む (借りたもの、スレッドの間で分け合うもの)。
macro_rules! forward {
    ($pointer:ty) => {
        impl<F: Files + ?Sized> Files for $pointer {
            fn open_folder(&self, which: Which<'_>) -> std::io::Result<Dir> {
                (**self).open_folder(which)
            }

            fn open_file(&self, path: &Path) -> std::io::Result<File> {
                (**self).open_file(path)
            }

            fn metadata(&self, path: &Path) -> std::io::Result<Metadata> {
                (**self).metadata(path)
            }

            fn real_path(&self, path: &Path) -> std::io::Result<PathBuf> {
                (**self).real_path(path)
            }

            fn create(&self, dir: &Dir, name: &OsStr, mode: u32) -> std::io::Result<File> {
                (**self).create(dir, name, mode)
            }

            fn read(&self, file: &mut File, buffer: &mut [u8]) -> std::io::Result<usize> {
                (**self).read(file, buffer)
            }

            fn length_of(&self, dir: &Dir, name: &OsStr) -> std::io::Result<Option<(bool, u64)>> {
                (**self).length_of(dir, name)
            }

            fn write(&self, file: &mut File, bytes: &[u8]) -> std::io::Result<()> {
                (**self).write(file, bytes)
            }

            fn sync(&self, file: &File) -> std::io::Result<()> {
                (**self).sync(file)
            }

            fn rename(
                &self,
                dir: &Dir,
                from: &OsStr,
                to: &OsStr,
                replace: Replace,
            ) -> std::io::Result<()> {
                (**self).rename(dir, from, to, replace)
            }

            fn sync_dir(&self, dir: &Dir) -> std::io::Result<()> {
                (**self).sync_dir(dir)
            }

            fn relocate(
                &self,
                from: &Dir,
                name: &OsStr,
                to: &Dir,
                new: &OsStr,
            ) -> std::io::Result<()> {
                (**self).relocate(from, name, to, new)
            }

            fn unlink(&self, dir: &Dir, name: &OsStr, permit: Permit) -> std::io::Result<()> {
                (**self).unlink(dir, name, permit)
            }

            fn make(&self, dir: &Dir, name: &OsStr) -> std::io::Result<()> {
                (**self).make(dir, name)
            }

            fn unlink_folder(
                &self,
                dir: &Dir,
                name: &OsStr,
                permit: Permit,
            ) -> std::io::Result<()> {
                (**self).unlink_folder(dir, name, permit)
            }

            fn free(&self, dir: &Dir) -> std::io::Result<u64> {
                (**self).free(dir)
            }

            fn now(&self) -> SystemTime {
                (**self).now()
            }
        }
    };
}

forward!(&F);
forward!(Box<F>);
forward!(Arc<F>);

/// 本物のファイルシステム。
#[derive(Debug, Clone, Copy, Default)]
pub struct Disk;

impl Files for Disk {
    fn open_folder(&self, which: Which<'_>) -> std::io::Result<Dir> {
        match which {
            Which::At(path) => Dir::open(path),
            Which::Exactly(path) => Dir::open_exactly(path),
            Which::From(dir, relative) => dir.enter(relative),
            Which::Inside(dir, name) => dir.enter_exactly(name),
        }
    }

    fn open_file(&self, path: &Path) -> std::io::Result<File> {
        touched("open", path);
        File::open(path)
    }

    fn metadata(&self, path: &Path) -> std::io::Result<Metadata> {
        touched("look", path);
        std::fs::metadata(path)
    }

    fn real_path(&self, path: &Path) -> std::io::Result<PathBuf> {
        touched("look", path);
        std::fs::canonicalize(path)
    }

    fn create(&self, dir: &Dir, name: &OsStr, mode: u32) -> std::io::Result<File> {
        dir.create(name, mode)
    }

    fn write(&self, file: &mut File, bytes: &[u8]) -> std::io::Result<()> {
        touched_open("write", &*file);
        file.write_all(bytes)
    }

    fn sync(&self, file: &File) -> std::io::Result<()> {
        touched_open("sync", file);
        durable(file)
    }

    fn rename(&self, dir: &Dir, from: &OsStr, to: &OsStr, replace: Replace) -> std::io::Result<()> {
        dir.rename(from, to, replace)
    }

    fn sync_dir(&self, dir: &Dir) -> std::io::Result<()> {
        dir.sync()
    }

    fn relocate(&self, from: &Dir, name: &OsStr, to: &Dir, new: &OsStr) -> std::io::Result<()> {
        from.relocate(name, to, new)
    }

    fn unlink(&self, dir: &Dir, name: &OsStr, permit: Permit) -> std::io::Result<()> {
        dir.unlink(name, permit)
    }

    fn read(&self, file: &mut File, buffer: &mut [u8]) -> std::io::Result<usize> {
        touched_open("read", &*file);
        file.read(buffer)
    }

    fn length_of(&self, dir: &Dir, name: &OsStr) -> std::io::Result<Option<(bool, u64)>> {
        dir.length_of(name)
    }

    fn make(&self, dir: &Dir, name: &OsStr) -> std::io::Result<()> {
        dir.make(name)
    }

    fn unlink_folder(&self, dir: &Dir, name: &OsStr, permit: Permit) -> std::io::Result<()> {
        dir.unlink_folder(name, permit)
    }

    fn free(&self, dir: &Dir) -> std::io::Result<u64> {
        dir.free()
    }

    fn now(&self) -> SystemTime {
        SystemTime::now()
    }
}
