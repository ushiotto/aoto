//! 書きかけ: この書き手が新しく作り、まだ正式な名前を付けていないファイル。
//!
//! **誰のものかは、名前ではなく実体で決める。** 名前は、作ったあとで、ほかの誰かのファイルに替わりうる。書いているあいだ
//! ([`Draft`]) は開いたファイルそのもの、書き終えたあと ([`Sealed`]) はそのときの見た目 ([`Stamp`]) を持ち、消す
//! ([`crate::removal::own_temporary`]) ときも、名前を付ける ([`crate::moves`]) ときも、その名前にあるものと比べる。
//! 正式な名前を付けられるのは [`Sealed`] だけで、[`Sealed`] を作れるのは、装置に届くまで書き出した [`Draft::seal`] だけ。

use std::ffi::{OsStr, OsString};
use std::fs::File;

use crate::dir::Dir;
use crate::identity::Stamp;
use crate::save::temporary_name;
use crate::watched::touched_open;
use crate::Files;

/// 書きかけを置く名前を、いくつまで試すか。
const ATTEMPTS: u32 = 1024;

/// この書き手が作ったもの。
pub(crate) trait Own {
    fn name(&self) -> &OsStr;

    /// 名前にあるもの (`now`) が、この書き手の作ったもので、書いたときのままか。
    fn is(&self, now: &Stamp) -> bool;

    /// `now` が、この書き手の作ったファイルか (中身は、誰かがその場で書き換えたかもしれない)。
    fn is_file(&self, now: &Stamp) -> bool;
}

/// 書いている途中の書きかけ。
#[derive(Debug)]
pub(crate) struct Draft {
    name: OsString,
    file: File,
}

impl Draft {
    /// `target` を置き換えるための書きかけを、`dir` に新しく作る。すでにある名前は使わず、別の名前を試す。
    /// だから、返したファイルはこの呼び出しが作ったもので、ほかの誰のものでもない。
    /// `first` は、最初に試す番号 (いくつも作る書き手は、作った数を渡す)。
    pub(crate) fn create(
        files: &(impl Files + ?Sized),
        dir: &Dir,
        target: &OsStr,
        mode: u32,
        first: u32,
    ) -> std::io::Result<Self> {
        let mut taken = None;
        for attempt in first..first.saturating_add(ATTEMPTS) {
            let name = temporary_name(target, attempt);
            match files.create(dir, &name, mode) {
                Ok(file) => return Ok(Self { name, file }),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                    taken = Some(error);
                }
                Err(error) => return Err(error),
            }
        }
        Err(taken.unwrap_or_else(|| std::io::ErrorKind::AlreadyExists.into()))
    }

    /// 隠しフォルダ `dir` の中に、はじめから正式な名前 `name` で作る ([`crate::bundle`])。もうあれば失敗する (`AlreadyExists`)。
    pub(crate) fn named(
        files: &(impl Files + ?Sized),
        dir: &Dir,
        name: &OsStr,
        mode: u32,
    ) -> std::io::Result<Self> {
        let file = files.create(dir, name, mode)?;
        Ok(Self {
            name: name.to_owned(),
            file,
        })
    }

    pub(crate) fn file(&self) -> &File {
        &self.file
    }

    pub(crate) fn write(
        &mut self,
        files: &(impl Files + ?Sized),
        bytes: &[u8],
    ) -> std::io::Result<()> {
        files.write(&mut self.file, bytes)
    }

    /// 書き終えた。装置に届くまで書き出し、そのときの見た目を覚える。
    pub(crate) fn seal(&self, files: &(impl Files + ?Sized)) -> std::io::Result<Sealed> {
        files.sync(&self.file)?;
        touched_open("look", &self.file);
        Ok(Sealed {
            name: self.name.clone(),
            stamp: Stamp::of(&self.file.metadata()?),
        })
    }

    /// このファイルに、まだ名前があるか (どこかに移されただけで、消されても、上書きされてもいない)。
    pub(crate) fn is_named(&self) -> bool {
        use std::os::unix::fs::MetadataExt as _;
        touched_open("look", &self.file);
        self.file.metadata().is_ok_and(|found| found.nlink() > 0)
    }

    /// 開いたままのファイルだけを残す (名前は、もう付け替えてある)。
    pub(crate) fn into_file(self) -> File {
        self.file
    }
}

impl Own for Draft {
    fn name(&self) -> &OsStr {
        &self.name
    }

    fn is(&self, now: &Stamp) -> bool {
        self.is_file(now)
    }

    fn is_file(&self, now: &Stamp) -> bool {
        touched_open("look", &self.file);
        let mine = self.file.metadata();
        mine.is_ok_and(|mine| Stamp::of(&mine).file() == now.file())
    }
}

/// 書き終えて、装置に届いた書きかけ。開いてはいない (いくつあっても、開けるファイルの数を使わない)。
#[derive(Debug, Clone)]
pub(crate) struct Sealed {
    name: OsString,
    stamp: Stamp,
}

impl Sealed {
    /// 名前を付け替えたあとの、この書きかけ (`now` が、書き終えたときの中身のままなら)。
    pub(crate) fn moved(&self, now: &Stamp) -> Option<Self> {
        now.is_untouched_since(&self.stamp).then(|| Self {
            name: self.name.clone(),
            stamp: *now,
        })
    }
}

impl Sealed {
    /// `now` が、この書きかけに名前を付けたもので、書き換えられていないか。
    pub(crate) fn is_unaltered(&self, now: &Stamp) -> bool {
        now.is_untouched_since(&self.stamp)
    }
}

impl Own for Sealed {
    fn name(&self) -> &OsStr {
        &self.name
    }

    fn is(&self, now: &Stamp) -> bool {
        self.stamp == *now
    }

    fn is_file(&self, now: &Stamp) -> bool {
        self.stamp.file() == now.file()
    }
}
