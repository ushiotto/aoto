//! アセットのフォルダに書くこと: 排他して、書きかけに写し、読み直して確かめ、中身の名前を付ける。

use std::collections::BTreeMap;
use std::ffi::{OsStr, OsString};
use std::fs::File;
use std::io::{BufReader, ErrorKind, Read, Seek};
use std::path::PathBuf;

use aoto_audiofile::WavReader;
use aoto_core::{asset_file_name, Identity, SampleRate};
use aoto_pcm::HitFinder;

use super::held::Held;
use super::original::{inspect, Facts, Original};
use super::{aside, holds_exactly, AssetError, AssetFolder, Task, IMPORT};
use crate::dir::{Dir, Found, Look};
use crate::identity::{exactly, read_some, Hashing, Stamp};
use crate::progress::{Metered, Part, Progress};
use crate::quarantine::{Entry, Verified};
use crate::removal::Cleared;
use crate::samples::each_block;
use crate::save::{lock, Notes, Place, WriteLock};
use crate::temporary::{Draft, Own, Sealed};
use crate::{moves, quarantine, removal, FileError, Files};

/// 書きかけを隔離する理由。
const INTERRUPTED: &str = "an import stopped before it was finished";

/// 開いて排他した、アセットのフォルダと、この書き手の書きかけ。書くのは、これを持っているあいだだけ。
///
/// 手放すと、まだ名前を付けていない書きかけを消し、書き留めを消してから、排他を手放す。
/// だから、どこでやめても・何が失敗しても、書きかけは残らない (中身の名前の付いたものには触らない)。
pub(super) struct Writing<F: Files> {
    pub(super) files: F,
    pub(super) place: Place,
    pub(super) notes: Notes,
    /// いま写している途中の書きかけ (1 度に 1 つ)。
    pub(super) draft: Option<Draft>,
    /// 写し終えて、まだ名前を付けていない書きかけ。開いてはいない。
    sealed: BTreeMap<OsString, Sealed>,
    /// 作った書きかけの数。
    pub(super) made: u32,
    pub(super) lock: WriteLock,
}

/// 写すもとと、その長さ。`shown` は、読めなかったときに言う場所。
pub(super) struct Input<'a> {
    /// `file` の前に書くもの (ヘッダーのないテイクの、WAV のヘッダー)。
    pub(super) head: &'a [u8],
    pub(super) file: File,
    /// `file` から写す長さの上限。ファイルの終わりまでなら [`u64::MAX`]。
    pub(super) limit: u64,
    /// 写し終えたときの長さ。
    pub(super) length: u64,
    pub(super) part: &'a Part<'a>,
}

impl<F: Files> Writing<F> {
    /// フォルダを押さえて (`held`)、書く権利を取る。止まった書き手の書きかけは、消さずに隔離する
    /// (音声の続きかもしれない)。
    pub(super) fn begin(
        task: Task<'_, F>,
        folder: &AssetFolder,
        held: &mut Held,
    ) -> Result<Self, FileError> {
        let dir = folder.open_or_make(&task.files)?;
        task.patiently(|wait| held.before_writing(&task.files, folder, wait))?;
        Self::on(task, dir)
    }

    /// フォルダ `dir` に書く権利を取る。
    pub(super) fn on(task: Task<'_, F>, dir: Dir) -> Result<Self, FileError> {
        let place = Place::inside(dir, OsStr::new(IMPORT));
        let lock = task.patiently(|wait| lock(&place, wait))?;
        let Task {
            files, progress, ..
        } = task;
        WriteLock::sweep_with(&lock, &files, &place, |found| {
            // 大きさは前もって分からないので、進み具合には数えない。やめると言われたら、書き留めを残して止まる。
            // 1 つずつ開く: 書きかけがいくつ残っていても、開けるファイルの数を使い切らない。
            let part = progress.part(0);
            let changed = || std::io::Error::other("it changed while it was being read");
            let mut entries = Vec::new();
            for (name, stamp) in found {
                let Found::File(file, now) = place.dir().find(&name, None)? else {
                    return Err(changed());
                };
                if Stamp::of(&now) != stamp {
                    return Err(changed());
                }
                let content = exactly(Metered::new(&files, file, &part), stamp.bytes())?;
                let entry = Entry {
                    name: name.to_string_lossy().into_owned(),
                    content: content.ok_or_else(changed)?,
                };
                entries.push(Verified { entry, stamp });
            }
            // 移すのは短い。やめると言われても、途中で分けない。
            let whole = Progress::default();
            quarantine::admit((&files, &whole), place.dir(), &entries, INTERRUPTED).map(drop)
        })?;
        Ok(Self {
            files,
            place,
            notes: Notes::default(),
            draft: None,
            sealed: BTreeMap::new(),
            made: 0,
            lock,
        })
    }

    pub(super) fn dir(&self) -> &Dir {
        self.place.dir()
    }

    /// `input` を、書きかけに写す。確かめておいた長さを超えたら、終わりまで読まずにやめる (`Ok(None)`):
    /// 書き足され続けているファイル (録音中のものなど) を、追いかけない。
    pub(super) fn copy(
        &mut self,
        input: Input<'_>,
    ) -> Result<Option<(Sealed, Identity)>, FileError> {
        let Self {
            files, place, lock, ..
        } = self;
        let io = FileError::io_at_owned(place.dir().path().to_owned());
        let made = self.made;
        self.made = made.saturating_add(1);
        let created = Draft::create(files, place.dir(), place.name(), 0o666, made);
        let draft = match created {
            Ok(draft) => self.draft.insert(draft),
            Err(error) => return Err(io(error)),
        };
        let copied = (|| {
            WriteLock::note(lock, files, place, &mut self.notes, draft)?;
            let mut hashing = Hashing::default();
            let mut buffer = vec![0_u8; 256 * 1024];
            let body = Metered::new(files, input.file, input.part).take(input.limit);
            let mut reader = input.head.chain(body);
            while let Some(read) = read_some(&mut reader, &mut buffer)? {
                hashing.update(read);
                if hashing.bytes() > input.length {
                    return Ok(None);
                }
                draft.write(files, read)?;
            }
            input.part.check()?;
            Ok(Some((draft.seal(files)?, hashing.finish())))
        })();
        if let Ok(Some((sealed, _))) = &copied {
            self.draft = None;
            self.sealed.insert(sealed.name().to_owned(), sealed.clone());
        } else {
            self.drop_draft();
        }
        copied.map_err(io)
    }

    /// 書き終えた書きかけを、装置に届くまで書き出し、読み直して指紋を取る。返すのは、書いたものと、その形。
    pub(super) fn close(
        &mut self,
        read: &Part<'_>,
    ) -> Result<(Sealed, Identity, Facts), FileError> {
        let (files, place) = (&self.files, &self.place);
        let draft = self
            .draft
            .as_ref()
            .ok_or_else(|| changed(self.dir().path().to_owned()))?;
        let shown = place.dir().shown(draft.name());
        read.check().map_err(FileError::io(&shown))?;
        let sealed = draft.seal(files).map_err(FileError::io(&shown))?;
        let found = place.dir().find(sealed.name(), None);
        let Found::File(mut made, found) = found.map_err(FileError::io(&shown))? else {
            return Err(changed(shown));
        };
        if !sealed.is(&Stamp::of(&found)) {
            return Err(changed(shown));
        }
        let facts = inspect(&made, &shown)?;
        // 名前で開き直さない: 指紋は、いま確かめたファイルそのもののもの。
        made.rewind().map_err(FileError::io(&shown))?;
        let content = exactly(Metered::new(files, made, read), found.len());
        let content = content.map_err(FileError::io(&shown))?;
        let content = content.ok_or_else(|| changed(shown))?;
        self.draft = None;
        self.sealed.insert(sealed.name().to_owned(), sealed.clone());
        Ok((sealed, content, facts))
    }

    /// もとのファイルを写し、写したものが、確かめたとおりのものかを見る。
    pub(super) fn copy_original(
        &mut self,
        original: &Original,
        part: &Part<'_>,
    ) -> Result<(Sealed, Identity), FileError> {
        use std::io::Seek as _;
        let io = || FileError::io(&original.path);
        let mut file = original.file.try_clone().map_err(io())?;
        file.rewind().map_err(io())?;
        let length = original.length;
        let copied = self.copy(Input {
            head: &original.head,
            file,
            limit: original.limit,
            length,
            part,
        })?;
        let (sealed, content) = copied.ok_or_else(|| original.changed())?;
        let shown = self.dir().shown(sealed.name());
        let found = self.dir().find(sealed.name(), None);
        let Found::File(file, found) = found.map_err(FileError::io(&shown))? else {
            return Err(changed(shown));
        };
        // 開き直したのが、いま写したものでなければ (名前を替えられた)、ヘッダーを読んでも意味がない。
        if !sealed.is(&Stamp::of(&found)) {
            return Err(changed(shown));
        }
        let same = content.bytes() == length
            && original.is_untouched().map_err(io())?
            && inspect(&file, &shown).is_ok_and(|facts| facts == original.facts);
        if same {
            Ok((sealed, content))
        } else {
            Err(original.changed())
        }
    }

    /// 書きかけを捨てる。消せなければ、覚えたままにする (書き留めが残り、次の書き手が片付ける)。
    pub(super) fn discard(&mut self, sealed: &Sealed) {
        let cleared = removal::own_temporary(&self.files, self.place.dir(), sealed);
        if matches!(cleared, Ok(Cleared::Gone)) {
            self.sealed.remove(sealed.name());
        }
    }

    /// 写している途中の書きかけを捨てる。消せなければ、覚えたままにする。
    fn drop_draft(&mut self) {
        let Some(draft) = &self.draft else { return };
        let cleared = removal::own_temporary(&self.files, self.place.dir(), draft);
        if matches!(cleared, Ok(Cleared::Gone)) {
            self.draft = None;
        }
    }

    /// `original` を写し終えた書きかけ `sealed` の音の、打音の頭。頭から 1 度だけ読む。
    pub(super) fn hits(
        &self,
        sealed: &Sealed,
        original: &Original,
        part: &Part<'_>,
    ) -> Result<Vec<u32>, FileError> {
        let shown = self.dir().shown(sealed.name());
        let broken = || AssetError::Broken {
            path: original.path.clone(),
        };
        let found = self.dir().find(sealed.name(), None);
        let Found::File(file, found) = found.map_err(FileError::io(&shown))? else {
            return Err(changed(shown));
        };
        if !sealed.is(&Stamp::of(&found)) {
            return Err(changed(shown));
        }
        let (channels, rate, _) = original.shape();
        let rate = SampleRate::new(rate).map_err(|_| broken())?;
        let mut finder = HitFinder::new(channels, rate).ok_or_else(broken)?;
        let input = Metered::new(&self.files, file, part);
        let read = WavReader::forward(BufReader::with_capacity(64 * 1024, input))
            .and_then(|wav| each_block(wav, |samples| finder.push(samples)));
        match read {
            Ok(_) => Ok(finder.finish()),
            Err(aoto_audiofile::Error::Io(error)) if error.kind() != ErrorKind::UnexpectedEof => {
                Err(FileError::io(&shown)(error))
            }
            Err(_) => Err(broken().into()),
        }
    }

    /// 中身の名前に、いま何があるか。中身まで読んで確かめる。
    pub(super) fn examine(&self, content: &Identity, part: &Part<'_>) -> Result<There, FileError> {
        let name = OsString::from(asset_file_name(content));
        let io = || FileError::io_at_owned(self.dir().shown(&name));
        Ok(match self.dir().find(&name, None).map_err(io())? {
            Found::Missing => There::Nothing,
            Found::File(file, found) => {
                let stamp = Stamp::of(&found);
                if holds_exactly(&self.files, file, &found, content, part).map_err(io())? {
                    There::Same(stamp)
                } else {
                    There::Wrong(Some(stamp))
                }
            }
            Found::Other("a folder") => There::Folder,
            Found::Other(_) => There::Wrong(None),
        })
    }

    /// `content` の書きかけ `sealed` を、名前を付けるばかりにする。
    pub(super) fn piece(
        &self,
        content: Identity,
        sealed: Option<Sealed>,
        there: There,
        wrong: Wrong,
    ) -> Result<Piece, FileError> {
        let foreign = |problem: &str| FileError::Foreign {
            path: self.dir().shown(OsStr::new(&asset_file_name(&content))),
            problem: problem.to_owned(),
        };
        match there {
            // フォルダは、よけない: 中に何があるか分からない。
            There::Folder => Err(foreign("a folder")),
            There::Wrong(_) if wrong == Wrong::Refuse => {
                Err(foreign("a file whose content does not match its name"))
            }
            _ => Ok(Piece {
                content,
                sealed,
                there,
            }),
        }
    }

    /// 中身の名前にあるものが、準備で確かめたときのままか。中身は読まない (名前と見た目だけ)。
    pub(super) fn recheck(&self, piece: &Piece) -> Result<Act, FileError> {
        let name = OsString::from(asset_file_name(&piece.content));
        let shown = self.dir().shown(&name);
        let now = match self.dir().look(&name).map_err(FileError::io(&shown))? {
            Look::Missing => None,
            Look::File(now) => Some(Some(now)),
            Look::Other if self.dir().is_folder(&name) => return Err(changed(shown)),
            Look::Other => Some(None),
        };
        match (now, piece.there, &piece.sealed) {
            // 確かめたあとで消えていても、写したものがあれば、それを置ける。
            (None, _, Some(_)) => Ok(Act::Place),
            (Some(Some(now)), There::Same(then), _) if now == then => Ok(Act::Use),
            (Some(now), There::Wrong(then), Some(_)) if now == then => Ok(Act::SetAsideAndPlace),
            _ => Err(changed(shown)),
        }
    }

    /// 書きかけに、中身の名前を付ける。
    pub(super) fn place(&mut self, piece: &Piece, act: Act) -> Result<(), FileError> {
        let name = OsString::from(asset_file_name(&piece.content));
        let io = || FileError::io_at_owned(self.place.dir().shown(&name));
        let Some(sealed) = &piece.sealed else {
            return Ok(());
        };
        if act == Act::Use {
            self.discard(sealed);
            return Ok(());
        }
        let (files, dir) = (&self.files, self.place.dir());
        let aside = |attempt| aside(&name, attempt);
        if act == Act::SetAsideAndPlace {
            // 誰かのものかもしれないので、消さない。
            moves::set_aside(files, dir, &name, aside).map_err(io())?;
        }
        match moves::promote(files, dir, sealed, &name, aside) {
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                return Err(changed(dir.shown(&name)));
            }
            done => done.map_err(io())?,
        }
        self.sealed.remove(sealed.name());
        Ok(())
    }
}

impl<F: Files> Drop for Writing<F> {
    fn drop(&mut self) {
        self.drop_draft();
        let sealed: Vec<Sealed> = self.sealed.values().cloned().collect();
        for sealed in &sealed {
            self.discard(sealed);
        }
        if self.draft.is_none() && self.sealed.is_empty() {
            WriteLock::forget(&self.lock, &self.place, &mut self.notes);
        }
    }
}

pub(super) fn changed(path: PathBuf) -> FileError {
    AssetError::DestinationChanged { path }.into()
}

/// 中身の名前にあったもの。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum There {
    Nothing,
    /// 名前どおりの中身のファイルと、そのときの見た目。
    Same(Stamp),
    /// 名前と中身の合わないもの (`None` は、ふつうのファイルではないもの)。
    Wrong(Option<Stamp>),
    Folder,
}

/// 中身の名前に、違う中身のファイルがあったとき。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Wrong {
    /// 触らずに断る。
    Refuse,
    /// 別の名前によける (消さない)。
    SetAside,
}

/// 確定で、中身の名前にすること。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Act {
    /// もうあるものを使う。
    Use,
    Place,
    SetAsideAndPlace,
}

/// 名前を付けるばかりになった中身 1 つ。
#[derive(Debug)]
pub(super) struct Piece {
    pub(super) content: Identity,
    /// 書きかけ。もうあるものを使うなら `None`。
    pub(super) sealed: Option<Sealed>,
    /// 準備で確かめたときに、中身の名前にあったもの。
    pub(super) there: There,
}
