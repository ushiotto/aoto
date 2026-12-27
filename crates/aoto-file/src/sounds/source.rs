//! 利用者の音のフォルダを、読むためだけに開いたもの ([`Source`])。書く・作る・名前を変える・消す口は、ない。
//!
//! 音のフォルダに触るのは、ここだけ (`aoto-harness/tests/layering.rs` が見る)。
//!
//! 根のフォルダは、パスのどの部分もリンクでないときだけ開く。中へは、開いて持っているフォルダから、名前 1 つずつ、リンクを
//! たどらずに入る。手元にないもの (iCloud など) は、開く前にも、開いてからも確かめ、読まない: 読むと、取り寄せが始まる。

use std::ffi::{OsStr, OsString};
use std::io::{Read, Seek, SeekFrom};
use std::os::fd::AsFd as _;
use std::os::unix::ffi::OsStrExt as _;
use std::path::Path;

use rustix::fs::{AtFlags, FileType, Stat};
use rustix::io::Errno;

use crate::dir::{flags, flags_of_stat, Dir, Found, DATALESS};
use crate::identity::Stamp;
use crate::Files;

/// 開いた、利用者のフォルダ。
pub(super) struct Source(Dir);

/// 開かずに見たもの。
pub(super) struct Seen {
    pub(super) kind: Kind,
    pub(super) stamp: Stamp,
    /// Finder で隠してある。
    pub(super) hidden: bool,
    /// 中身が手元にない (iCloud など)。開くと、取り寄せを待つ。
    pub(super) not_downloaded: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    Folder,
    File,
    Link,
    Other,
}

impl Seen {
    fn of(found: &Stat) -> Self {
        let kind = match FileType::from_raw_mode(found.st_mode) {
            FileType::Directory => Kind::Folder,
            FileType::RegularFile => Kind::File,
            FileType::Symlink => Kind::Link,
            _ => Kind::Other,
        };
        Self {
            kind,
            stamp: Stamp::of_stat(found),
            hidden: flags_of_stat(found) & HIDDEN != 0,
            not_downloaded: flags_of_stat(found) & DATALESS != 0,
        }
    }
}

/// `UF_HIDDEN` (`sys/stat.h`)。
const HIDDEN: u32 = 0x8000;

/// 開いて、読もうとした結果。
pub(super) enum Opened<'a, F> {
    /// ファイルの、頭からを読む読み手と、開いたものの見た目。
    File(Header<'a, F>, Stamp),
    /// もうない。ファイルでなくなっている。
    Gone,
    NotDownloaded,
}

impl Source {
    /// 根のフォルダ `path` を開く。途中のどこかがリンクに替わっていたら、開かない。
    pub(super) fn open(path: &Path) -> std::io::Result<Self> {
        Dir::open_whole(path).map(Self)
    }

    /// 開いたこのフォルダそのものを見る。
    pub(super) fn see(&self) -> std::io::Result<Seen> {
        Ok(Seen::of(&rustix::fs::fstat(self.0.as_fd())?))
    }

    /// いまも、開いたときの場所にあるか。OS に、開いてあるもののいまのパスを 1 度だけ尋ねるので、安い。
    /// `false` は「違う」とは限らない: 尋ねられない・書き方の違うパスが返ったときは、名前をたどって確かめる。
    #[cfg(target_os = "macos")]
    pub(super) fn is_where_it_was(&self) -> bool {
        let now = rustix::fs::getpath(self.0.as_fd());
        now.is_ok_and(|now| now.to_bytes() == self.0.path().as_os_str().as_bytes())
    }

    /// ほかの OS では、いつも名前をたどる。
    #[cfg(not(target_os = "macos"))]
    #[expect(clippy::unused_self, reason = "macOS と同じ形にする")]
    pub(super) fn is_where_it_was(&self) -> bool {
        false
    }

    /// このフォルダと、それが入っているフォルダ。
    pub(super) fn lineage(&self) -> std::io::Result<Vec<(u64, u64)>> {
        self.0.lineage()
    }

    /// この中の `name` のフォルダを開く。リンクに替わっていたら、開かない。
    pub(super) fn enter(&self, name: &OsStr) -> std::io::Result<Self> {
        self.0.enter_exactly(name).map(Self)
    }

    /// この中の `name` を、開かずに見る。なくなっていれば `None`。
    pub(super) fn look(&self, name: &OsStr) -> std::io::Result<Option<Seen>> {
        match rustix::fs::statat(self.0.as_fd(), name, AtFlags::SYMLINK_NOFOLLOW) {
            Ok(found) => Ok(Some(Seen::of(&found))),
            Err(Errno::NOENT) => Ok(None),
            Err(error) => Err(error.into()),
        }
    }

    /// この中の名前。1 つずつ読むので、いくつあっても、まとめて持たない。
    pub(super) fn names(&self) -> std::io::Result<impl Iterator<Item = std::io::Result<OsString>>> {
        let names = rustix::fs::Dir::read_from(self.0.as_fd())?;
        Ok(names.filter_map(|entry| match entry {
            Ok(entry) => {
                let name = entry.file_name().to_bytes();
                (name != b"." && name != b"..").then(|| Ok(OsStr::from_bytes(name).to_owned()))
            }
            Err(error) => Some(Err(error.into())),
        }))
    }

    /// この中の `name` のファイルを、頭から `limit` バイトぶんまで読むために開く。
    pub(super) fn read<'a, F: Files>(
        &self,
        name: &OsStr,
        files: &'a F,
        limit: u64,
    ) -> std::io::Result<Opened<'a, F>> {
        Ok(match self.0.find(name, None)? {
            Found::File(_, found) if flags(&found) & DATALESS != 0 => Opened::NotDownloaded,
            Found::File(file, found) => {
                let header = Header {
                    files,
                    file,
                    left: limit,
                    exhausted: false,
                };
                Opened::File(header, Stamp::of(&found))
            }
            Found::Missing | Found::Other(_) => Opened::Gone,
        })
    }
}

/// 読むバイト数に上限のある読み手。飛ばしたところは、数えない。
pub(super) struct Header<'a, F> {
    files: &'a F,
    file: std::fs::File,
    left: u64,
    /// 上限に達して、読まずに断った。
    exhausted: bool,
}

impl<F> Header<'_, F> {
    pub(super) fn left(&self) -> u64 {
        self.left
    }

    pub(super) fn is_exhausted(&self) -> bool {
        self.exhausted
    }
}

impl<F: Files> Read for Header<'_, F> {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        let room = usize::try_from(self.left).unwrap_or(usize::MAX);
        let Some(buffer) = buffer.get_mut(..room.min(buffer.len())) else {
            return Ok(0);
        };
        if buffer.is_empty() {
            self.exhausted = true;
            return Err(std::io::Error::other("the header is too long"));
        }
        let read = self.files.read(&mut self.file, buffer)?;
        self.left = self.left.saturating_sub(read as u64);
        Ok(read)
    }
}

impl<F> Seek for Header<'_, F> {
    fn seek(&mut self, to: SeekFrom) -> std::io::Result<u64> {
        self.file.seek(to)
    }
}
