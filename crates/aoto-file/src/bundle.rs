//! いくつもの大きなファイルを、新しいフォルダ 1 つにまとめて置く: ステムの書き出し ([`Bundle`])。
//!
//! 隣の隠しフォルダに書き、すべてを装置に届くまで書き出してから、1 度の付け替えで名前を付ける。だから、その名前にあるのは、全部か、何もない。
//! 置くのは、何もないところだけ: もうあるフォルダには、中身が何でも、書き足さず、置き換えない。
//!
//! 排他と書き留めは [`crate::export`] と同じ。書き留めには、フォルダと、中に作る名前を、作る前に書く。落ちた書き手の残りは、同じ場所への
//! 次の書き出しが片付ける: 消すのは、そのフォルダの、書き留めにある名前のファイルだけ。ほかのものが入っていたら、フォルダごと、見える名前で残す。

use std::ffi::{OsStr, OsString};
use std::fs::File;
use std::io::{ErrorKind, Seek, SeekFrom, Write};
use std::path::Path;
use std::sync::Arc;

use crate::dir::{Dir, Look};
use crate::export::{claim, ExportError, Watched, NOTE};
use crate::save::{check_destination, resolve, temporary_name, Notes, Place, WriteLock};
use crate::temporary::Draft;
use crate::{moves, removal, FileError, Files, Progress};

/// 隠しフォルダの名前を、いくつまで試すか。
const ATTEMPTS: u32 = 1024;

/// 書いている途中のフォルダ。[`Bundle::parts`] に書き、[`Bundle::finish`] で置く。手放すと、なかったことになる。
#[derive(Debug)]
pub struct Bundle<F: Files> {
    files: F,
    place: Place,
    lock: WriteLock,
    notes: Notes,
    name: OsString,
    dir: Dir,
    drafts: Vec<Draft>,
    placed: bool,
    progress: Option<Arc<Progress>>,
    /// ファイル 1 つに、多くて何バイト書くか。
    most: u64,
}

/// [`Bundle`] の中の、書いている途中のファイル 1 つ。
#[derive(Debug)]
pub struct Part<'a, F: Files> {
    files: &'a F,
    draft: &'a mut Draft,
    watched: Option<Watched>,
}

/// `place` の隣に、空の隠しフォルダを作る。
fn make(files: &impl Files, place: &Place) -> std::io::Result<(OsString, Dir)> {
    for attempt in 0..ATTEMPTS {
        let name = temporary_name(place.name(), attempt);
        match files.make(place.dir(), &name) {
            Ok(()) => {
                let dir = place.dir().enter_exactly(&name)?;
                return Ok((name, dir));
            }
            Err(error) if error.kind() == ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error),
        }
    }
    Err(ErrorKind::AlreadyExists.into())
}

impl<F: Files> Bundle<F> {
    /// `path` に、`names` のファイルの入ったフォルダを書き始める。ファイル 1 つに、多くて `most` バイト書く。
    ///
    /// # Errors
    ///
    /// `path` に何かあるとき ([`ExportError::Exists`])。aoto が片付けるフォルダの中のとき。書けないとき。空きが足りないとき。
    /// ほかの aoto が同じところへ書き出しているとき。
    pub fn begin(files: F, path: &Path, names: &[String], most: u64) -> Result<Self, ExportError> {
        check_destination(&files, path, None)?;
        let place = resolve(&files, path)?.with_note(NOTE);
        let io = || FileError::io_at(path);
        let vacant = |place: &Place| match place.dir().look(place.name()) {
            Ok(Look::Missing) => Ok(()),
            Ok(_) => Err(ExportError::Exists {
                path: path.to_owned(),
            }),
            Err(error) => Err(io()(error).into()),
        };
        vacant(&place)?;
        let needed = most.saturating_mul(names.len() as u64);
        if let Some(free) = files.free(place.dir()).ok().filter(|free| *free < needed) {
            return Err(ExportError::NoRoom {
                path: path.to_owned(),
                needed,
                free,
            });
        }
        let (lock, mut notes) = claim(&files, &place)?;
        // 待たずに入れ替わった前の書き手が、いま置いたばかりかもしれない。
        let made = vacant(&place).and_then(|()| Ok(make(&files, &place).map_err(io())?));
        let (name, dir) = match made {
            Ok(made) => made,
            Err(error) => {
                WriteLock::forget(&lock, &place, &mut notes);
                return Err(error);
            }
        };
        // ここから先は、失敗しても、手放すところで片付く。
        let mut own = Self {
            files,
            place,
            lock,
            notes,
            name,
            dir,
            drafts: Vec::new(),
            placed: false,
            progress: None,
            most,
        };
        own.fill(names).map_err(io())?;
        Ok(own)
    }

    /// 中に作る名前を書き留めてから、作る。
    fn fill(&mut self, names: &[String]) -> std::io::Result<()> {
        let folder = (self.name.as_os_str(), self.dir.id()?);
        let (files, place) = (&self.files, &self.place);
        WriteLock::note_folder(&self.lock, files, place, &mut self.notes, folder, names)?;
        for name in names {
            let draft = Draft::named(&self.files, &self.dir, OsStr::new(name), 0o666)?;
            self.drafts.push(draft);
        }
        Ok(())
    }

    /// `progress` に、全部のファイルを合わせて、どこまで書いたかを見せる。やめると言われたら、次に書くところで失敗し、置かない。
    /// `ahead` は、[`crate::Export::watched_by`] と同じ。
    #[must_use]
    pub fn watched_by(mut self, progress: Arc<Progress>, ahead: u64) -> Self {
        let total = self.most.saturating_mul(self.drafts.len() as u64);
        progress.expect(total.saturating_add(ahead));
        self.progress = Some(progress);
        self
    }

    /// 中のファイル (頼んだ名前の順)。
    pub fn parts(&mut self) -> Vec<Part<'_, F>> {
        let (files, progress, most) = (&self.files, &self.progress, self.most);
        let parts = self.drafts.iter_mut().map(|draft| Part {
            files,
            draft,
            watched: progress.as_ref().map(|own| Watched::new(own, most)),
        });
        parts.collect()
    }

    /// 書き終えた。すべてを装置に届くまで書き出して、`path` に置く。
    ///
    /// # Errors
    ///
    /// やめると言われていたとき ([`ExportError::Cancelled`])。書き出せないとき、置けないとき。始めたあとで、誰かが `path` に何か作ったとき。
    pub fn finish(mut self) -> Result<(), ExportError> {
        let path = self.place.path().to_owned();
        let io = || FileError::io_at(&path);
        for draft in &self.drafts {
            draft.seal(&self.files).map_err(io())?;
        }
        self.files.sync_dir(&self.dir).map_err(io())?;
        // ここから先は、やめられない。
        if self.progress.as_ref().is_some_and(|own| !own.commit()) {
            return Err(ExportError::Cancelled);
        }
        let (dir, name) = (self.place.dir(), self.place.name());
        let aside = |attempt| self.place.other_version(attempt);
        let put = moves::promote_folder(&self.files, dir, (&self.name, &self.dir), name, aside);
        put.map_err(|error| match error.kind() {
            ErrorKind::AlreadyExists => ExportError::Exists { path: path.clone() },
            _ => io()(error).into(),
        })?;
        self.placed = true;
        let synced = self.files.sync_dir(dir);
        synced.map_err(|source| ExportError::NotDurable { path, source })
    }

    /// 書いたものとフォルダを消す。消しきれたか、ほかの人のものと一緒に見える名前でよけたら、真。
    fn discard(&self) -> bool {
        let clear = |draft| removal::own_temporary(&self.files, &self.dir, draft).is_ok();
        // 1 つ消せなくても、残りは消す。
        let cleared = self.drafts.iter().map(clear).filter(|done| !done).count() == 0;
        let (dir, aside) = (self.place.dir(), |attempt| {
            self.place.other_version(attempt)
        });
        cleared && removal::emptied_bundle(&self.files, dir, (&self.name, &self.dir), aside).is_ok()
    }
}

impl<F: Files> Write for Part<'_, F> {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        Watched::check(self.watched.as_ref())?;
        self.draft.write(self.files, bytes)?;
        if let Some(own) = &mut self.watched {
            own.wrote(bytes.len());
        }
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl<F: Files> Seek for Part<'_, F> {
    fn seek(&mut self, to: SeekFrom) -> std::io::Result<u64> {
        let mut file: &File = self.draft.file();
        file.seek(to)
    }
}

impl<F: Files> Drop for Bundle<F> {
    fn drop(&mut self) {
        // 消しきれなければ、書き留めを残す: 次の書き手が片付ける。
        if self.placed || self.discard() {
            WriteLock::forget(&self.lock, &self.place, &mut self.notes);
        }
    }
}
