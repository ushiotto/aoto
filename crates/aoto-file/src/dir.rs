//! 開いたまま持つフォルダ ([`Dir`])。保存と復旧用の記録は、ファイルを、パスではなく「このフォルダの、この名前」で指す。
//!
//! パスは、使うたびにたどり直される: 途中のフォルダがシンボリックリンクだと、確かめたときと書くときで、別のフォルダを
//! 指しうる。フォルダを 1 度だけ開いて持てば、そのあとの操作 (作る・読む・置き換える・消す・書き出す) は、
//! パスがどこへ付け替えられても、開いたときのそのフォルダに対して行われる。
//!
//! 名前で開くときは、シンボリックリンクをたどらない (`O_NOFOLLOW`)。名前がリンクに替えられていたら、開けない。

use std::ffi::{OsStr, OsString};
use std::fs::{File, Metadata};
use std::os::fd::{AsFd, BorrowedFd, OwnedFd};
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

use rustix::fs::{AtFlags, Mode, OFlags};
use rustix::io::Errno;

use crate::files::Replace;
use crate::identity::Stamp;
use crate::removal::Permit;
use crate::watched::{touched, touched_open};

/// 排他 (`flock`) を掛けてあるファイル。手放すと、排他をはっきり外す。
///
/// 閉じるだけでは足りない: `flock` は、開いたものと、その写しが全部閉じるまで続く。子プロセスは、始まる途中で、親の開いている
/// ものの写しを少しのあいだ持つので、手放したはずのものを、次の人が「使われている」と断られる (#462)。
#[derive(Debug)]
pub(crate) struct Locked(File);

impl Locked {
    /// もう排他を掛けてある `file` を持つ。
    pub(crate) fn holding(file: File) -> Self {
        Self(file)
    }

    /// 子プロセスが持つのと同じ、開いたファイルの写し。
    #[cfg(test)]
    pub(crate) fn copy_of_a_child(&self) -> File {
        self.0.try_clone().expect("a copy")
    }
}

impl Drop for Locked {
    fn drop(&mut self) {
        touched_open("lock", &self.0);
        let _ = self.0.unlock();
    }
}

/// 開いたまま持つフォルダ。
#[derive(Debug)]
pub struct Dir {
    fd: OwnedFd,
    /// 開いたときのパス。エラーの文に出すためだけのもの (操作には使わない)。
    path: PathBuf,
}

/// 名前で開いて、見つかったもの。
#[derive(Debug)]
pub(crate) enum Found {
    /// その名前のものはない。
    Missing,
    /// ふつうのファイル。
    File(File, Metadata),
    /// ふつうのファイルではない (シンボリックリンク、フォルダ、パイプなど)。中身は、何だったか。
    Other(&'static str),
}

/// 開かずに見て、その名前にあったもの ([`Dir::look`])。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Look {
    Missing,
    /// ふつうのファイルと、その見た目。
    File(Stamp),
    /// ふつうのファイルではない。
    Other,
}

/// 開けるファイルの数・メモリが尽きたための失敗か。「ない」「読めない」とは区別する: 足りないのは、相手ではなくこちら。
pub(crate) fn is_exhausted(error: &std::io::Error) -> bool {
    let code = error.raw_os_error();
    [Errno::MFILE, Errno::NFILE, Errno::NOMEM]
        .iter()
        .any(|errno| code == Some(errno.raw_os_error()))
}

/// 排他を試した結果。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Taken {
    Yes,
    /// ほかの誰かが持っている。
    Busy,
}

/// ファイルを作るときの権限を、OS の型にする。
fn mode(bits: u32) -> Mode {
    Mode::from_bits_truncate(rustix::fs::RawMode::try_from(bits & 0o7777).unwrap_or(0o600))
}

/// `path` のファイルを読むために開く。リンクはたどる。パイプや装置でも、開くときに待たない。
pub(crate) fn open_to_read(path: &Path) -> std::io::Result<File> {
    touched("open", path);
    let flags = OFlags::RDONLY | OFlags::NONBLOCK | OFlags::CLOEXEC;
    Ok(File::from(rustix::fs::open(path, flags, Mode::empty())?))
}

/// `SF_DATALESS` (`sys/stat.h`): 中身が手元にない (iCloud など)。読むと、取り寄せが始まる。
pub(crate) const DATALESS: u32 = 0x4000_0000;

/// 開いたもの、見たものの、BSD の旗。
#[cfg(target_os = "macos")]
pub(crate) fn flags(found: &Metadata) -> u32 {
    std::os::macos::fs::MetadataExt::st_flags(found)
}

#[cfg(not(target_os = "macos"))]
pub(crate) fn flags(_found: &Metadata) -> u32 {
    0
}

/// [`flags`] と同じものを、開かずに見た結果から。
#[cfg(target_os = "macos")]
pub(crate) fn flags_of_stat(found: &rustix::fs::Stat) -> u32 {
    found.st_flags
}

#[cfg(not(target_os = "macos"))]
pub(crate) fn flags_of_stat(_found: &rustix::fs::Stat) -> u32 {
    0
}

/// いまのプロセスの利用者。
pub(crate) fn user() -> u32 {
    rustix::process::getuid().as_raw()
}

/// [`Dir::lineage`] が、いくつ上までたどるか (パスの長さの上限 1024 バイトに入る深さより多い)。
const MOST_ANCESTORS: usize = 1024;

/// 「なければ作って開く」を、いくつまで試すか ([`Dir::open_read_only`])。
const CREATE_ATTEMPTS: u32 = 16;

impl Dir {
    /// `path` のフォルダを開く。途中のシンボリックリンクは、ここで 1 度だけたどる。
    ///
    /// # Errors
    ///
    /// フォルダがない・開けないとき。
    pub fn open(path: &Path) -> std::io::Result<Self> {
        touched("open", path);
        let flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC;
        let fd = rustix::fs::open(path, flags, Mode::empty())?;
        Ok(Self {
            fd,
            path: path.to_owned(),
        })
    }

    /// `path` のフォルダを開く。`path` そのものがシンボリックリンクなら、開かない。
    pub(crate) fn open_exactly(path: &Path) -> std::io::Result<Self> {
        touched("open", path);
        let flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC;
        let fd = rustix::fs::open(path, flags, Mode::empty())?;
        Ok(Self {
            fd,
            path: path.to_owned(),
        })
    }

    /// 絶対パス `path` のフォルダを開く。途中のどこかがシンボリックリンクなら、開かない。
    #[cfg(target_os = "macos")]
    pub(crate) fn open_whole(path: &Path) -> std::io::Result<Self> {
        /// `O_NOFOLLOW_ANY` (`sys/fcntl.h`): パスのどの部分も、リンクならたどらずに失敗する。
        const NOFOLLOW_ANY: OFlags = OFlags::from_bits_retain(0x2000_0000);
        touched("open", path);
        let flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC | NOFOLLOW_ANY;
        let fd = rustix::fs::open(path, flags, Mode::empty())?;
        Ok(Self {
            fd,
            path: path.to_owned(),
        })
    }

    /// 絶対パス `path` のフォルダを開く。途中のどこかがシンボリックリンクなら、開かない。
    #[cfg(not(target_os = "macos"))]
    pub(crate) fn open_whole(path: &Path) -> std::io::Result<Self> {
        let mut dir = Self::open(Path::new("/"))?;
        for part in path.components() {
            match part {
                std::path::Component::RootDir => {}
                std::path::Component::Normal(name) => dir = dir.enter_exactly(name)?,
                _ => return Err(std::io::ErrorKind::InvalidInput.into()),
            }
        }
        Ok(dir)
    }

    /// どのフォルダか (デバイスと i ノード)。
    pub(crate) fn id(&self) -> std::io::Result<(u64, u64)> {
        touched("look", &self.path);
        Ok(Stamp::of_stat(&rustix::fs::fstat(&self.fd)?).file())
    }

    /// このフォルダと、それが入っているフォルダを上までたどった、それぞれがどのフォルダか。パスの書き方によらない。
    pub(crate) fn lineage(&self) -> std::io::Result<Vec<(u64, u64)>> {
        touched("look", &self.path);
        let mut found = vec![self.id()?];
        let mut up = PathBuf::from("..");
        while found.len() < MOST_ANCESTORS {
            let next = rustix::fs::statat(&self.fd, &up, AtFlags::SYMLINK_NOFOLLOW)?;
            let next = Stamp::of_stat(&next).file();
            // いちばん上の `..` は、それ自身。
            if found.last() == Some(&next) {
                // `/Users` などは、`/` にも、書き込めるほうのボリュームにも入っている (firmlink)。`..` で着くのは `/` だけ。
                let data = rustix::fs::lstat("/System/Volumes/Data");
                found.extend(data.map(|data| Stamp::of_stat(&data).file()));
                return Ok(found);
            }
            found.push(next);
            up.push("..");
        }
        Err(std::io::Error::other("it is nested too deeply"))
    }

    /// このフォルダから見た `relative` のフォルダを開く (絶対パスなら、そのフォルダ)。
    pub(crate) fn enter(&self, relative: &Path) -> std::io::Result<Self> {
        touched("open", &self.path);
        let flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC;
        let fd = rustix::fs::openat(&self.fd, relative, flags, Mode::empty())?;
        Ok(Self {
            fd,
            path: self.path.join(relative),
        })
    }

    /// このフォルダの `name` のフォルダを開く。`name` がシンボリックリンクなら、開かない。
    pub(crate) fn enter_exactly(&self, name: &OsStr) -> std::io::Result<Self> {
        touched("open", &self.path);
        let flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC;
        let fd = rustix::fs::openat(&self.fd, name, flags, Mode::empty())?;
        Ok(Self {
            fd,
            path: self.path.join(name),
        })
    }

    /// `name` という空のフォルダを作る。その名前に何かあれば失敗する (`AlreadyExists`)。
    pub(crate) fn make(&self, name: &OsStr) -> std::io::Result<()> {
        touched("make", &self.path);
        Ok(rustix::fs::mkdirat(&self.fd, name, mode(0o777))?)
    }

    /// `name` の空のフォルダを消す。許しを持っているのは [`crate::removal`] だけ。
    pub(crate) fn unlink_folder(&self, name: &OsStr, _permit: Permit) -> std::io::Result<()> {
        touched("remove", &self.path);
        Ok(rustix::fs::unlinkat(&self.fd, name, AtFlags::REMOVEDIR)?)
    }

    /// `name` にあるものを、開かずに見る (ファイルを開ける数を使わない)。リンクはたどらない。
    pub(crate) fn look(&self, name: &OsStr) -> std::io::Result<Look> {
        touched("look", &self.path);
        match rustix::fs::statat(&self.fd, name, AtFlags::SYMLINK_NOFOLLOW) {
            Ok(found) if rustix::fs::FileType::from_raw_mode(found.st_mode).is_file() => {
                Ok(Look::File(Stamp::of_stat(&found)))
            }
            Ok(_) => Ok(Look::Other),
            Err(Errno::NOENT) => Ok(Look::Missing),
            Err(error) => Err(error.into()),
        }
    }

    /// `name` の中身が、手元にないか ([`DATALESS`])。開かずに見る。なければ `false`。
    pub(crate) fn is_dataless(&self, name: &OsStr) -> std::io::Result<bool> {
        touched("look", &self.path);
        match rustix::fs::statat(&self.fd, name, AtFlags::SYMLINK_NOFOLLOW) {
            Ok(found) => Ok(flags_of_stat(&found) & DATALESS != 0),
            Err(Errno::NOENT) => Ok(false),
            Err(error) => Err(error.into()),
        }
    }

    /// `name` がフォルダか (リンクは違う)。
    pub(crate) fn is_folder(&self, name: &OsStr) -> bool {
        touched("look", &self.path);
        rustix::fs::statat(&self.fd, name, AtFlags::SYMLINK_NOFOLLOW)
            .is_ok_and(|found| rustix::fs::FileType::from_raw_mode(found.st_mode).is_dir())
    }

    /// `name` の長さを、開かずに見る。なければ `None`。ふつうのファイルか (リンクは違う) と、長さ。
    pub(crate) fn length_of(&self, name: &OsStr) -> std::io::Result<Option<(bool, u64)>> {
        Ok(match self.look(name)? {
            Look::Missing => None,
            Look::File(stamp) => Some((true, stamp.bytes())),
            Look::Other => Some((false, 0)),
        })
    }

    /// 開いたときのパス (エラーの文に出すためのもの)。
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// このフォルダの `name` を、エラーの文に出すパスにする。
    #[must_use]
    pub fn shown(&self, name: &OsStr) -> PathBuf {
        self.path.join(name)
    }

    /// このフォルダのあるボリュームで、この利用者があと何バイト書けるか。
    pub(crate) fn free(&self) -> std::io::Result<u64> {
        /// OS ごとに幅と符号の違う数。
        fn count(value: impl TryInto<u64>) -> u64 {
            value.try_into().unwrap_or(0)
        }
        touched("look", &self.path);
        let found = rustix::fs::fstatfs(&self.fd)?;
        Ok(count(found.f_bavail).saturating_mul(count(found.f_bsize)))
    }

    pub(crate) fn metadata(&self) -> std::io::Result<Metadata> {
        touched("look", &self.path);
        File::from(self.fd.try_clone()?).metadata()
    }

    /// 同じフォルダか (デバイスと i ノード)。
    pub(crate) fn is_same(&self, other: &Self) -> bool {
        let id = |dir: &Self| dir.metadata().map(|found| (found.dev(), found.ino()));
        matches!((id(self), id(other)), (Ok(a), Ok(b)) if a == b)
    }

    /// このフォルダを、共有で押さえる。待たない。独り占めしていたら、共有に戻す。
    pub(crate) fn share(&self) -> std::io::Result<Taken> {
        self.flock(rustix::fs::FlockOperation::NonBlockingLockShared)
    }

    /// このフォルダを独り占めする。待たない。取れなければ、共有に戻す。
    pub(crate) fn claim(&self) -> std::io::Result<Taken> {
        let taken = self.flock(rustix::fs::FlockOperation::NonBlockingLockExclusive);
        if !matches!(taken, Ok(Taken::Yes)) {
            // 取れなかったとき、持っていた共有が外れることがある。
            let _ = self.share();
        }
        taken
    }

    /// 押さえていたのを、いま外す。閉じるだけでは足りないわけは、[`Locked`]。
    pub(crate) fn unlock(&self) {
        let _ = self.flock(rustix::fs::FlockOperation::Unlock);
    }

    /// 子プロセスが持つのと同じ、この開いたフォルダの写し。
    #[cfg(test)]
    pub(crate) fn copy_of_a_child(&self) -> std::os::fd::OwnedFd {
        self.fd.try_clone().expect("a copy")
    }

    fn flock(&self, operation: rustix::fs::FlockOperation) -> std::io::Result<Taken> {
        touched("lock", &self.path);
        loop {
            match rustix::fs::flock(&self.fd, operation) {
                Ok(()) => return Ok(Taken::Yes),
                Err(Errno::INTR) => {}
                Err(Errno::WOULDBLOCK) => return Ok(Taken::Busy),
                Err(error) => return Err(error.into()),
            }
        }
    }

    /// `name` に、新しいファイルを作って、書くために開く。その名前にもう何かあれば (リンクでも) 失敗する (`AlreadyExists`)。
    /// 権限は、作るときに決まる (あとから変えない)。
    pub(crate) fn create(&self, name: &OsStr, permissions: u32) -> std::io::Result<File> {
        touched("create", &self.path);
        let flags =
            OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC;
        let fd = rustix::fs::openat(&self.fd, name, flags, mode(permissions))?;
        Ok(File::from(fd))
    }

    /// `name` のファイルを、うしろに足すために開く (前の中身には書けない)。リンクはたどらず、なければ失敗する。
    pub(crate) fn open_to_append(&self, name: &OsStr) -> std::io::Result<File> {
        touched("open", &self.path);
        let flags = OFlags::WRONLY | OFlags::APPEND | OFlags::NOFOLLOW | OFlags::CLOEXEC;
        let fd = rustix::fs::openat(&self.fd, name, flags, Mode::empty())?;
        Ok(File::from(fd))
    }

    /// `name` を、読むためだけに開く。リンクはたどらず、パイプでも待たない。なければ作る (`create` のとき)。
    /// 返したファイルには、書けない。
    fn open_read_only(&self, name: &OsStr, create: Option<u32>) -> Result<OwnedFd, Errno> {
        touched("open", &self.path);
        let mut flags = OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC;
        if create.is_some() {
            flags |= OFlags::CREATE;
        }
        // 「なければ作る」が、ほかの誰かが同じ名前を作っている最中だと「ない」で失敗することがある (macOS)。
        // そのときは、相手が作り終えている。
        let mut attempts = if create.is_some() { CREATE_ATTEMPTS } else { 1 };
        loop {
            attempts -= 1;
            match rustix::fs::openat(&self.fd, name, flags, mode(create.unwrap_or(0))) {
                Err(Errno::NOENT) if attempts > 0 => std::thread::yield_now(),
                done => return done,
            }
        }
    }

    /// `name` にあるものを、読むためだけに開いて確かめる。`create` があれば、なければその権限で作る。
    pub(crate) fn find(&self, name: &OsStr, create: Option<u32>) -> std::io::Result<Found> {
        let fd = match self.open_read_only(name, create) {
            Ok(fd) => fd,
            Err(Errno::NOENT) => return Ok(Found::Missing),
            Err(Errno::LOOP | Errno::MLINK) => return Ok(Found::Other("a symbolic link")),
            Err(Errno::ISDIR) => return Ok(Found::Other("a folder")),
            Err(error) => return Err(error.into()),
        };
        let file = File::from(fd);
        let found = file.metadata()?;
        Ok(if found.is_file() {
            Found::File(file, found)
        } else if found.is_dir() {
            Found::Other("a folder")
        } else {
            Found::Other("a pipe, a device or a socket")
        })
    }

    /// `name` のファイルに書き込めるか (中身は変えない)。
    pub(crate) fn check_writable(&self, name: &OsStr) -> std::io::Result<()> {
        touched("open", &self.path);
        let flags = OFlags::WRONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC;
        rustix::fs::openat(&self.fd, name, flags, Mode::empty())?;
        Ok(())
    }

    /// `name` がシンボリックリンクなら、その先。リンクでなければ (なくても) `None`。
    pub(crate) fn link(&self, name: &OsStr) -> std::io::Result<Option<PathBuf>> {
        touched("look", &self.path);
        match rustix::fs::readlinkat(&self.fd, name, Vec::new()) {
            Ok(to) => Ok(Some(PathBuf::from(OsString::from_vec(to.into_bytes())))),
            Err(Errno::INVAL | Errno::NOENT) => Ok(None),
            Err(error) => Err(error.into()),
        }
    }

    /// `from` を `to` という名前にする。`to` にもう何かあるときのことは、`replace` のとおり。
    pub(crate) fn rename(&self, from: &OsStr, to: &OsStr, replace: Replace) -> std::io::Result<()> {
        touched("rename", &self.path);
        let flags = match replace {
            Replace::Existing => return Ok(rustix::fs::renameat(&self.fd, from, &self.fd, to)?),
            Replace::Never => rustix::fs::RenameFlags::NOREPLACE,
            Replace::Swap => rustix::fs::RenameFlags::EXCHANGE,
        };
        match rustix::fs::renameat_with(&self.fd, from, &self.fd, to, flags) {
            Ok(()) => Ok(()),
            Err(Errno::NOTSUP | Errno::INVAL | Errno::NOSYS) if replace == Replace::Swap => {
                Err(std::io::ErrorKind::Unsupported.into())
            }
            // 「なければ」を 1 つの操作でできないファイルシステム。見てから付け替える (あいだは、守れない)。
            Err(Errno::NOTSUP | Errno::INVAL | Errno::NOSYS) => match self.look(to)? {
                Look::Missing => Ok(rustix::fs::renameat(&self.fd, from, &self.fd, to)?),
                Look::File(_) | Look::Other => Err(std::io::ErrorKind::AlreadyExists.into()),
            },
            Err(error) => Err(error.into()),
        }
    }

    /// `from` を、別のフォルダ `to_dir` の `to` という名前にする。`to` に何かあれば失敗する (`AlreadyExists`)。
    /// 「なければ」を 1 つの操作でできないファイルシステムと、ボリュームをまたぐときは、何もせずに失敗する。
    pub(crate) fn relocate(&self, from: &OsStr, to_dir: &Self, to: &OsStr) -> std::io::Result<()> {
        touched("rename", &self.path);
        let flags = rustix::fs::RenameFlags::NOREPLACE;
        Ok(rustix::fs::renameat_with(
            &self.fd, from, &to_dir.fd, to, flags,
        )?)
    }

    /// `name` のファイルを消す (リンクなら、リンクを消す)。許しを持っているのは [`crate::removal`] だけ。
    pub(crate) fn unlink(&self, name: &OsStr, _permit: Permit) -> std::io::Result<()> {
        touched("remove", &self.path);
        Ok(rustix::fs::unlinkat(&self.fd, name, AtFlags::empty())?)
    }

    /// このフォルダの中の名前の変更 (作った・置き換えた・消した) を、ディスクに届くまで書き出す。
    pub(crate) fn sync(&self) -> std::io::Result<()> {
        touched("sync", &self.path);
        durable(&self.fd)
    }

    /// フォルダの中の名前 (`.` と `..` は除く)。
    ///
    /// # Errors
    ///
    /// 読めないとき。
    pub fn names(&self) -> std::io::Result<Vec<OsString>> {
        touched("list", &self.path);
        let mut names = Vec::new();
        for entry in rustix::fs::Dir::read_from(&self.fd)? {
            let entry = entry?;
            let name = entry.file_name().to_bytes();
            if name != b"." && name != b".." {
                names.push(OsStr::from_bytes(name).to_owned());
            }
        }
        Ok(names)
    }
}

/// 閉じるのも、答えないドライブでは返らないことがある。数えるのは、テストだけ。
#[cfg(feature = "watched")]
impl Drop for Dir {
    fn drop(&mut self) {
        touched("close", &self.path);
    }
}

impl AsFd for Dir {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.fd.as_fd()
    }
}

/// 開いているファイル (フォルダ) に書いたものを、**装置に届くまで**書き出す。保存と記録の「ディスクに届いた」は、これだけが言う。
///
/// macOS の `fsync` は、OS から装置へ渡すところまでしか待たない (装置の中の書き込みキャッシュに残りうる)。
/// 装置に、キャッシュを書き出すところまで頼むのが `F_FULLFSYNC`。ここは、それを直接呼ぶ
/// (固定しているツールチェーンの `File::sync_all` も macOS では同じものを呼ぶが、それは std の中の話で、ここからは
/// 見えない。だから、意味をここに書き、ほかの呼び出しに置き換えられないようにする: aoto-file の `clippy.toml` が、
/// `sync_all`・`sync_data`・`fsync` を止める)。
///
/// 保証するのは、「この呼び出しが成功を返したなら、OS は装置にキャッシュの書き出しを頼み、装置は済んだと答えた」まで。
/// 装置がその答えを守るかどうかは、確かめられない。`F_FULLFSYNC` を受けないボリューム (ネットワークの共有など) では、
/// `fsync` までしかできない: そこでは、装置のキャッシュに残った書き込みは、電源が切れると失われうる。
///
/// aoto は macOS のアプリ。ほかの OS (CI がテストを走らせる Linux) には `F_FULLFSYNC` がなく、そこでは `fsync` を呼ぶ
/// (Linux の `fsync` は、装置のキャッシュの書き出しまで頼む)。
#[cfg(target_vendor = "apple")]
pub(crate) fn durable(file: impl AsFd) -> std::io::Result<()> {
    loop {
        match rustix::fs::fcntl_fullfsync(&file) {
            Err(Errno::INTR) => {}
            Err(Errno::NOTSUP | Errno::NOTTY | Errno::INVAL | Errno::NODEV) => {
                return flushed(&file)
            }
            done => return Ok(done?),
        }
    }
}

#[cfg(not(target_vendor = "apple"))]
pub(crate) fn durable(file: impl AsFd) -> std::io::Result<()> {
    flushed(file)
}

/// `F_FULLFSYNC` がないところ (それを受けないボリューム、macOS でない OS) での書き出し。
#[expect(
    clippy::disallowed_methods,
    reason = "F_FULLFSYNC がないところでは、fsync が、できるいちばん強い書き出し"
)]
fn flushed(file: impl AsFd) -> std::io::Result<()> {
    loop {
        match rustix::fs::fsync(&file) {
            Err(Errno::INTR) => {}
            done => return Ok(done?),
        }
    }
}

/// ふつうのファイルで、名前が 1 つだけ (ハードリンクがない) で、持ち主がこの利用者か。違えば、何が違うか。
pub(crate) fn ours_alone(found: &Metadata) -> Result<(), &'static str> {
    if found.nlink() != 1 {
        return Err("a file with more than one name (a hard link)");
    }
    if found.uid() != user() {
        return Err("a file of another user");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 子プロセスが写しをまだ持っていても、手放した排他は、すぐに次の人が取れる (#462)。
    #[test]
    fn a_lock_let_go_is_free_even_while_a_child_still_holds_a_copy() {
        let path = aoto_cases::Folder::new("dir-child").holding("lock");
        let open = || {
            let file = File::create(&path).expect("open");
            file.try_lock().map(|()| Locked::holding(file))
        };
        let held = open().expect("the first");
        let copy = held.copy_of_a_child();
        assert!(open().is_err(), "持っているあいだは、取れない");
        drop(held);
        open().expect("free as soon as it is let go");
        drop(copy);
    }
}
