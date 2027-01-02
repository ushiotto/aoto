//! 大きなファイルを、頭から少しずつ書いて、終わりに置く: 音の書き出し ([`Export`])。
//!
//! 保存 ([`crate::save()`]) と同じ部品 ([`Draft`]、[`crate::moves`]、[`crate::removal`]) を使い、隣の書きかけに書いて、装置に届くまで
//! 書き出してから、名前を付ける。どこで止まっても・失敗しても、もとの名前にあるのは、前の中身の全部か、新しい中身の全部。
//! 手放せば (途中の失敗も)、書きかけは消える。
//!
//! 保存と違うのは、次の 3 つ。書き出したものは、プロジェクトと違って、もう 1 度作れる。
//!
//! - **置いてあるファイルの中身は読まない。** 何 GB もありうるので、始めたときの見た目 (i ノード・長さ・時刻) と比べる。書いている
//!   あいだに誰かが書き換えていたら、置き換えずに断る。直前に見てから置き換えるまでの、わずかなあいだの書き換えは分からない。
//! - **排他の相手は、書き留め** (`.<ファイル名>.export.aoto-note`)。書き終われば消えるので、利用者のフォルダに何も残らない
//!   (`.lock` を残すのは、プロジェクトの隣だけ)。消える相手に掛けるので、掛けたあとで、まだその名前にあるかを確かめる。
//! - **始める前に、空きを見る。**
//!
//! 落ちた書き手の書きかけは、同じ場所への次の書き出しが、書き留めにあるものだけを片付ける ([`WriteLock::sweep`])。

use std::fs::{File, Metadata, Permissions, TryLockError};
use std::io::{Error, ErrorKind, Seek, SeekFrom, Write};
use std::os::unix::fs::{MetadataExt as _, PermissionsExt as _};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::dir::{ours_alone, Found, Look};
use crate::identity::Stamp;
use crate::save::{check_destination, resolve, Notes, Place, Saving, WriteLock};
use crate::temporary::Draft;
use crate::{moves, FileError, Files, Progress};

/// 書き留めの名前の、書き出し先の名前のうしろに付く部分。
pub(crate) const NOTE: &str = ".export.aoto-note";

/// 書き留めを取り合ったとき、いくつまでやり直すか。
const ATTEMPTS: u32 = 64;

/// 書き出せなかった理由。[`ExportError::NotDurable`] のほかは、書き出し先は変わっていない。
#[derive(Debug, thiserror::Error)]
pub enum ExportError {
    #[error(transparent)]
    File(#[from] FileError),
    #[error(
        "{} is the project itself: writing there would replace it. Choose another output file",
        path.display()
    )]
    OverProject { path: PathBuf },
    #[error(
        "{}: another aoto is writing to this file. Nothing was written. Wait for it, or choose another output file",
        path.display()
    )]
    Busy { path: PathBuf },
    #[error(
        "{}: another program changed this file during the export. It was left alone, \
         and the new file was not kept. Choose another output file",
        path.display()
    )]
    Changed { path: PathBuf },
    #[error(
        "{}: there is not enough space: this needs {needed} bytes and {free} are free. Nothing was written",
        path.display()
    )]
    NoRoom {
        path: PathBuf,
        needed: u64,
        free: u64,
    },
    #[error(
        "{}: the file was written and is in place, but the folder could not be flushed to disk ({source}): \
         it may not survive a power loss",
        path.display()
    )]
    NotDurable { path: PathBuf, source: Error },
    #[error(
        "{}: something is already there, and stems are only written to a new folder. Choose another output folder",
        path.display()
    )]
    Exists { path: PathBuf },
    #[error("the export was cancelled. Nothing was changed")]
    Cancelled,
}

/// 書き出しを頼まれたときに、その先にあったもの。
///
/// 書き始める ([`Export::begin`]) のは、頼まれてからしばらくあとのことがある (音を読む、前の書き出しの片付けを待つ)。そのあいだに
/// 置かれたもの (保存したプロジェクトなど) を、頼んだ人が見ていた古いファイルのつもりで置き換えないためのもの。
#[derive(Debug, Clone, Copy)]
pub struct Before(Option<Stamp>);

impl Before {
    /// いま `path` にあるもの。見られないものは、ないとみなす: 書き始めるところで、理由と一緒に断られる。
    #[must_use]
    pub fn at(files: &(impl Files + ?Sized), path: &Path) -> Self {
        Self(files.metadata(path).ok().as_ref().map(Stamp::of))
    }
}

/// 書いている途中の書き出し。[`Write`] と [`Seek`] で書き、[`Export::finish`] で置く。手放すと、なかったことになる。
#[derive(Debug)]
pub struct Export<F: Files> {
    files: F,
    place: Place,
    lock: WriteLock,
    notes: Notes,
    draft: Draft,
    /// 始めたときに置いてあったファイル。なければ `None`。
    seen: Option<Stamp>,
    placed: bool,
    watched: Option<Watched>,
}

/// 進み具合を見せ、やめる合図を聞くもの ([`Export::watched_by`])。
#[derive(Debug)]
pub(crate) struct Watched {
    progress: Arc<Progress>,
    /// まだ書いていないバイト数。頭を直すときに書き直すぶんは、数えない。
    left: u64,
}

impl Watched {
    pub(crate) fn new(progress: &Arc<Progress>, left: u64) -> Self {
        Self {
            progress: Arc::clone(progress),
            left,
        }
    }

    /// 書く前に: やめると言われていたら、失敗する。
    pub(crate) fn check(own: Option<&Self>) -> std::io::Result<()> {
        match own {
            Some(own) if own.progress.is_cancelled() => Err(Error::other("cancelled")),
            _ => Ok(()),
        }
    }

    /// `bytes` バイト書いた。
    pub(crate) fn wrote(&mut self, bytes: usize) {
        let new = self.left.min(bytes as u64);
        self.left = self.left.saturating_sub(new);
        self.progress.advance(new);
    }
}

/// 2 つのパスが同じファイルを指すか。シンボリックリンクとハードリンクもたどる。
fn is_same_file(files: &impl Files, a: &Path, b: &Path) -> bool {
    let identity = |path: &Path| {
        let found = files.metadata(path).ok();
        found.map(|file| (file.dev(), file.ino()))
    };
    match (identity(a), identity(b)) {
        (Some(a), Some(b)) => a == b,
        // どちらかがまだない。同じ場所を指す名前かどうかだけを見る。
        _ => matches!(
            (std::path::absolute(a), std::path::absolute(b)),
            (Ok(a), Ok(b)) if a == b
        ),
    }
}

/// `place` へ書き出す権利を取り、落ちた書き手の残りを片付ける。返すのは、排他と、新しく作った書き留め。
pub(crate) fn claim(files: &impl Files, place: &Place) -> Result<(WriteLock, Notes), ExportError> {
    let name = place.note_name();
    let io = || FileError::io_at(place.path());
    for _ in 0..ATTEMPTS {
        let (file, is_mine) = match place.dir().find(&name, None).map_err(io())? {
            Found::Missing => match files.create(place.dir(), &name, 0o600) {
                Ok(file) => (file, true),
                Err(error) if error.kind() == ErrorKind::AlreadyExists => continue,
                Err(error) => return Err(io()(error).into()),
            },
            // 開いたのと入れ違いに、前の書き手が書き終えて消した。
            Found::File(_, found) if found.nlink() == 0 => continue,
            Found::File(file, found) => {
                ours_alone(&found).map_err(|what| place.foreign(&name, what))?;
                (file, false)
            }
            Found::Other(what) => return Err(place.foreign(&name, what).into()),
        };
        match file.try_lock() {
            Ok(()) => {}
            Err(TryLockError::WouldBlock) => {
                return Err(ExportError::Busy {
                    path: place.path().to_owned(),
                })
            }
            Err(TryLockError::Error(error)) => return Err(io()(error).into()),
        }
        let locked = Stamp::of(&file.metadata().map_err(io())?);
        // 掛ける前に、前の書き手が書き終えて消した (か、片付けられた) 書き留めなら、もう誰とも排他にならない。
        let named = place.dir().look(&name).map_err(io())?;
        if !matches!(named, Look::File(now) if now.file() == locked.file()) {
            continue;
        }
        if is_mine {
            let held = file.try_clone().map_err(io())?;
            return Ok((WriteLock::holding(held), Notes::made(file)));
        }
        // 持ち主のいない書き留め。書かれている書きかけと一緒に片付けて、自分のものを作り直す。
        WriteLock::sweep(&WriteLock::holding(file), files, place)?;
    }
    Err(ExportError::Busy {
        path: place.path().to_owned(),
    })
}

fn permissions(found: &Metadata) -> u32 {
    found.mode() & 0o7777
}

/// いま `place` にあるものを確かめて、隣に書きかけを作る。
///
/// 排他を取ったあとで見る: 先に見ると、待たずに入れ替わった前の書き手の書いたものを、「誰かが変えた」と取り違える。
fn start(files: &impl Files, place: &Place) -> Result<(Option<Metadata>, Draft), ExportError> {
    let io = || FileError::io_at(place.path());
    let there = place.open()?.map(|(_, found)| found);
    if there.is_some() {
        // 書き込めないファイル (読み取り専用にしてある) は、置き換えずに断る。
        place.dir().check_writable(place.name()).map_err(io())?;
    }
    let mode = there.as_ref().map_or(0o666, permissions);
    let draft = Draft::create(files, place.dir(), place.name(), mode, 0).map_err(io())?;
    Ok((there, draft))
}

impl<F: Files> Export<F> {
    /// `path` への書き出しを始める。多くて `most` バイト書く。`project` は、鳴らすプロジェクトのファイル (あれば)。
    ///
    /// # Errors
    ///
    /// `path` が `project` か、aoto が片付けるフォルダの中のとき。ふつうのファイルでないものがあるとき。書けないとき。
    /// 空きが足りないとき。ほかの aoto が同じところへ書き出しているとき。
    pub fn begin(
        files: F,
        path: &Path,
        project: Option<&Path>,
        most: u64,
    ) -> Result<Self, ExportError> {
        if project.is_some_and(|project| is_same_file(&files, path, project)) {
            return Err(ExportError::OverProject {
                path: path.to_owned(),
            });
        }
        check_destination(&files, path, None)?;
        let place = resolve(&files, path)?.with_note(NOTE);
        let io = || FileError::io_at(path);
        // 空きを答えないファイルシステムでは、書いてみるまで分からない。
        if let Some(free) = files.free(place.dir()).ok().filter(|free| *free < most) {
            return Err(ExportError::NoRoom {
                path: path.to_owned(),
                needed: most,
                free,
            });
        }
        let (lock, notes) = claim(&files, &place)?;
        let (there, draft) = match start(&files, &place) {
            Ok(started) => started,
            Err(error) => {
                WriteLock::forget(&lock, &place, &mut { notes });
                return Err(error);
            }
        };
        let mode = there.as_ref().map(permissions);
        // ここから先は、失敗しても、手放すところで片付く。
        let mut own = Self {
            files,
            place,
            lock,
            notes,
            draft,
            seen: there.as_ref().map(Stamp::of),
            placed: false,
            watched: None,
        };
        WriteLock::note(
            &own.lock,
            &own.files,
            &own.place,
            &mut own.notes,
            &own.draft,
        )
        .map_err(io())?;
        if let Some(mode) = mode {
            let set = own
                .draft
                .file()
                .set_permissions(Permissions::from_mode(mode));
            set.map_err(io())?;
        }
        Ok(own)
    }

    /// 置き換えてよいのは、`before` のときにあったものだけ。
    ///
    /// # Errors
    ///
    /// そのあとで、誰かが書き換えたか、作ったか、消したとき。書きかけは残らない。
    pub fn over(self, before: Before) -> Result<Self, ExportError> {
        let is_same = match (before.0, &self.seen) {
            (None, None) => true,
            (Some(before), Some(seen)) => seen.is_untouched_since(&before),
            _ => false,
        };
        if is_same {
            return Ok(self);
        }
        Err(ExportError::Changed {
            path: self.place.path().to_owned(),
        })
    }

    /// `progress` に、`total` バイトのうちどこまで書いたかを見せる。やめると言われたら、次に書くところで失敗し、置かない。
    /// `ahead` は、書き始める前にする仕事を、書くバイト数に直したもの: 合計に足すだけで、進めるのは呼ぶ側 ([`Progress::advance`])。
    #[must_use]
    pub fn watched_by(mut self, progress: Arc<Progress>, total: u64, ahead: u64) -> Self {
        progress.expect(total.saturating_add(ahead));
        self.watched = Some(Watched::new(&progress, total));
        self
    }

    /// 書き終えた。装置に届くまで書き出して、`path` に置く。
    ///
    /// # Errors
    ///
    /// やめると言われていたとき ([`ExportError::Cancelled`])。書き出せないとき、置けないとき。始めたあとで、誰かが `path` を書き換えたか、作ったとき。
    pub fn finish(mut self) -> Result<(), ExportError> {
        let (dir, name) = (self.place.dir(), self.place.name());
        let io = || FileError::io_at(self.place.path());
        let changed = || ExportError::Changed {
            path: self.place.path().to_owned(),
        };
        let sealed = self.draft.seal(&self.files).map_err(io())?;
        // ここから先は、やめられない。
        if (self.watched.as_ref()).is_some_and(|own| !own.progress.commit()) {
            return Err(ExportError::Cancelled);
        }
        let put = match (self.seen, dir.look(name).map_err(io())?) {
            (None, _) => {
                let aside = |attempt| self.place.other_version(attempt);
                moves::promote(&self.files, dir, &sealed, name, aside)
            }
            // 印を付けた・場所を移しただけの違いは、中身の変化ではない。
            (Some(seen), Look::File(now)) if now.is_untouched_since(&seen) => {
                moves::overwrite(&self.files, dir, &sealed, name, Some(now))
            }
            (Some(_), _) => return Err(changed()),
        };
        put.map_err(|error| match error.kind() {
            ErrorKind::AlreadyExists | ErrorKind::NotFound => changed(),
            _ => io()(error).into(),
        })?;
        self.placed = true;
        let synced = self.files.sync_dir(self.place.dir());
        synced.map_err(|source| ExportError::NotDurable {
            path: self.place.path().to_owned(),
            source,
        })
    }
}

impl<F: Files> Write for Export<F> {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        Watched::check(self.watched.as_ref())?;
        self.draft.write(&self.files, bytes)?;
        if let Some(own) = &mut self.watched {
            own.wrote(bytes.len());
        }
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl<F: Files> Seek for Export<F> {
    fn seek(&mut self, to: SeekFrom) -> std::io::Result<u64> {
        let mut file: &File = self.draft.file();
        file.seek(to)
    }
}

impl<F: Files> Drop for Export<F> {
    fn drop(&mut self) {
        let mut saving = Saving {
            files: &self.files,
            lock: &self.lock,
            place: &self.place,
            notes: std::mem::take(&mut self.notes),
        };
        if self.placed {
            saving.forget();
        } else {
            saving.discard(&self.draft);
        }
    }
}
