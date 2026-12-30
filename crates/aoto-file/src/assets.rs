//! プロジェクトが使う音声ファイル (アセット) を置くフォルダ。取り込む・持っていく・確かめる・片付ける。
//!
//! # 置く場所と名前
//!
//! `song.aoto` のアセットは、隣の `song.aoto.assets/` に置く ([`AssetFolder::of_project`])。フォルダごと動かせば、一緒に動く。
//! まだ保存していないプロジェクトのものは、復旧用の記録の隣 ([`AssetFolder::staging`]) に置き、最初の保存が持っていく ([`prepare_bring`])。
//!
//! 名前は `<SHA-256>.wav`: **中身から決まる**。同じ中身は 1 つのファイルで済み、違う中身が同じ名前になることはない。
//! 名前と中身が合わないファイルがあったら (書き換えられた、別のものが置かれた)、それは上書きも削除もしない。
//!
//! # 準備と確定
//!
//! 中身を読み書きする仕事は、どれも 2 つに分かれている。**準備** (`prepare_*`) は長い: 写す・指紋を取る・装置に届かせる。
//! どのロックも (排他はフォルダのものだけ) アプリの状態も要らず、ほかのスレッドで行え、[`Progress`] で進み具合を言い、途中でやめられる。
//! **確定** (`commit`・`purge`・`list`) は短い: 名前と見た目を確かめて、名前を付け替えるだけで、中身は読まない。
//! 準備したものを手放せば、書きかけは消える ([`Ready`])。
//!
//! # 取り込みの手順 ([`prepare_import`])
//!
//! 1. もとのファイルを開き、ヘッダーと大きさを確かめる。通らなければ、ここで断る (フォルダも作らない)。
//! 2. フォルダを作り (なければ)、その中の `.import.lock` を排他する。止まった書き手の書きかけを片付ける
//!    (`.import.aoto-note` に書き留めてあって、i ノードも合うものだけ。[`crate::save`] と同じ決まり)。
//! 3. 書きかけ (`.import.aoto-tmp-<pid>-<番号>`) に、指紋を計算しながら写し、装置に届くまで書き出す。
//! 4. **写したもの**のヘッダーを、もう 1 度読む。もとのファイルの大きさ・時刻と、ヘッダーが、写す前と同じでなければ断る。
//!    だから、指紋と形式は、フォルダに置いた中身そのもののもので、写しているあいだに変わったファイルの混ぜものにはならない。
//! 5. ここから確定 ([`Ready::commit`])。中身の名前に rename し (「なければ」)、フォルダを書き出す。同じ中身がもうあれば、書きかけを捨てて、それを使う。
//!
//! 参照をプロジェクトに足すのは、このあと。どこで止まっても、中身の名前にあるのは書き終えたファイルだけで、
//! 残りうるのは、書きかけか、どこからも使われていない完全なファイル ([`Survey::list`] に出る)。
//!
//! # 消さない
//!
//! 要らないと確かめられない音声は、消さない。間違えても、戻せる。
//!
//! - 使われていないファイルは、消さずに隔離する ([`Survey::purge`]、[`crate::quarantine`])。消すのは [`crate::removal`] だけ。
//! - 候補は、名前と中身が合うふつうのファイルだけ。ほかのものは残して、理由を言う ([`LeftFile`])。
//! - 何が使われているかは、排他を取ってから、移す直前に数え直す。分からないことが 1 つでもあれば、何も変えずに断る
//!   ([`AssetError::NotPurged`])。
//! - 文書を開いているあいだ、フォルダを共有で押さえる ([`Held`])。片付けは、ほかの誰も押さえていないときだけ進む。

mod several;

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::{OsStr, OsString};
use std::fs::{File, Metadata};
use std::io::{BufReader, ErrorKind, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use aoto_audiofile::{Encoding, Format, WavReader, WavWriter};
use aoto_core::{
    asset_file_name, AssetSource, Identity, SampleRate, MAX_ASSET_BYTES, MAX_ASSET_NAME_BYTES,
};
use aoto_pcm::HitFinder;

use crate::dir::{is_exhausted, ours_alone, Dir, Found, Look, Taken};
use crate::identity::{exactly, read_some, Hashing, Stamp};
use crate::progress::{Metered, Part, Progress};
use crate::quarantine::{self, Entry, Quarantined, Verified};
use crate::removal::{self, Cleared, Expired};
use crate::samples::each_block;
use crate::save::{is_temporary_of, lock, Notes, Place, WriteLock};
use crate::sounds::Token;
use crate::takes::Sound;
use crate::temporary::{Draft, Own, Sealed};
use crate::{moves, Disk, FileError, Files};

pub use several::prepare_import_several;

/// 取り込みが断った理由。どれも、プロジェクトは変わらず、中身の名前のファイルも増えていない。
#[derive(Debug, thiserror::Error)]
pub enum AssetError {
    #[error("{}: not a regular file", path.display())]
    NotAFile { path: PathBuf },
    #[error("{}: this WAV encoding is not supported (16, 24 or 32 bit integer, or 32 bit float)", path.display())]
    Unsupported { path: PathBuf },
    /// WAV ではない、途中で切れている、ヘッダーが中身と合わない。
    #[error("{}: not a complete WAV file (it is truncated, or its header does not match its content)", path.display())]
    Broken { path: PathBuf },
    #[error("{}: {bytes} bytes is more than the limit of {MAX_ASSET_BYTES} bytes", path.display())]
    TooLarge { path: PathBuf, bytes: u64 },
    /// 音声ではないファイルを読む依頼の上限 ([`crate::read_whole`])。
    #[error("{}: {bytes} bytes is more than the limit of {most} bytes", path.display())]
    OverLimit {
        path: PathBuf,
        bytes: u64,
        most: u64,
    },
    /// チャンネル数・レート・長さが範囲の外。
    #[error("{}: {problem}", path.display())]
    OutOfRange { path: PathBuf, problem: String },
    /// 索引で見つけた音 ([`crate::sounds::Token`]) が、もうそこにない。
    #[error("{}: this sound is no longer there (it was moved, renamed or deleted after the folder was scanned, or its volume is gone). It was not used. Scan the folders again (`aoto sound-scan`)", path.display())]
    SoundGone { path: PathBuf },
    /// 索引で見つけた音の場所に、いまは別のものがある。
    #[error("{}: this is not the sound that was listed: the file was changed or replaced after the folder was scanned. It was not used. Scan the folders again (`aoto sound-scan`) and look at it before you use it", path.display())]
    SoundChanged { path: PathBuf },
    /// 索引で見つけた音の中身が、手元にない (iCloud など)。
    #[error("{}: this sound is not downloaded to this Mac, and aoto does not start the download. It was not used. Download it in the Finder, then scan the folders again (`aoto sound-scan`)", path.display())]
    SoundNotDownloaded { path: PathBuf },
    /// まとめて取り込むファイルのうち、取り込めないもののすべて。
    #[error("{} of {of} files cannot be imported, so nothing was imported: {}", refused.len(), reasons(refused))]
    Several { of: usize, refused: Vec<FileError> },
    #[error("{}: the file changed while it was being copied. Nothing was imported. Try again", path.display())]
    SourceChanged { path: PathBuf },
    /// 探しているアセットの中身ではない。
    #[error(
        "{}: this is {found}, not the content of the asset ({expected}). Nothing was changed. \
         To use this file instead, say so with --replace",
        path.display()
    )]
    Different {
        path: PathBuf,
        expected: Identity,
        found: Identity,
    },
    /// 保存していないプロジェクトの音声ファイルを置く場所がない (復旧用のフォルダを使えないアプリ)。
    #[error("this project has no file yet, and this aoto has no folder for unsaved work: save the project first, then import")]
    NoFolder,
    /// 何が使われているかを言い切れない。だから、何も移していないし、消していない。
    #[error("nothing was moved or removed: {reason}")]
    NotPurged { reason: String },
    /// 確かめたあと、確定するまでのあいだに、行き先のものが変わった (aoto ではない誰かが触った)。
    #[error("{}: it changed while aoto was working on it. Nothing was replaced. Try again", path.display())]
    DestinationChanged { path: PathBuf },
    /// 写した先が、いまの文書のフォルダではない (別の場所に保存した、フォルダが動かされた)。
    #[error("{}: this is not the folder that the audio files were prepared in (the project was saved elsewhere, or the folder was moved). Nothing was changed. Try again", path.display())]
    FolderChanged { path: PathBuf },
    /// 保存のために写しているあいだに、文書が、写していない音声ファイルを使うようになった。
    #[error("the project gained audio files while its files were being copied. Nothing was saved. Try again")]
    MoreAssets,
    /// プリセットが使う音が、あるはずのところにない (書き換えられている)。
    #[error("the sound {name:?} is not usable in {}: {reason}. Nothing was changed", path.display())]
    NoSound {
        name: String,
        path: PathBuf,
        reason: String,
    },
    /// 隔離のフォルダに、その名前のものがない。
    #[error("there is no quarantine folder named {folder} (`aoto --live asset-unused` lists the ones that exist)")]
    NoQuarantine { folder: String },
}

impl AssetError {
    /// 片付けを断る。
    pub fn not_purged(reason: impl Into<String>) -> Self {
        Self::NotPurged {
            reason: reason.into(),
        }
    }
}

/// アセット 1 つの、フォルダの中での状態。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AssetCheck {
    /// ある。[`Depth::Quick`] なら長さまで、[`Depth::Full`] なら中身まで合っている。
    Ok,
    /// ない。
    Missing,
    /// その名前に、違うものがある。
    Changed,
    /// 読めない (権限がない、など)。
    Unreadable,
}

/// どこまで確かめるか。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Depth {
    /// あるかと、長さ。アセット 1 つにつき `fstatat` 1 回で、中身は読まない。長さを変えずに書き換えられたことは分からない。
    Quick,
    /// 中身をすべて読んで、指紋を比べる。かかる時間は、アセットの大きさの合計に比例する。
    Full,
}

/// どこからも使われていないファイル。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnusedFile {
    pub name: String,
    pub bytes: u64,
}

/// 触らずに残したファイルと、その理由。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LeftFile {
    pub name: String,
    pub reason: String,
}

impl LeftFile {
    pub(crate) fn new(name: &OsStr, reason: impl Into<String>) -> Self {
        Self {
            name: name.to_string_lossy().into_owned(),
            reason: reason.into(),
        }
    }
}

/// いま使われているもの。片付けが、移す直前に数える。
#[derive(Debug, Clone, Default)]
pub struct References {
    /// どこかから指されているもの (履歴・やり直しの中のものも)。
    pub keep: BTreeSet<Identity>,
    /// プロジェクトがいま使っているもの。1 つでもなければ、フォルダが合っていないかもしれないので、片付けない。
    pub needed: BTreeSet<Identity>,
}

/// [`Survey::list`] が並べたもの、または [`Survey::purge`] がしたこと。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Unused {
    /// どこからも使われていないファイル。[`Survey::purge`] なら、隔離に移したもの。
    pub files: Vec<UnusedFile>,
    /// [`Survey::purge`] が移した先の、隔離のフォルダの名前。
    pub moved_to: Option<String>,
    /// アセットではない・確かめられないので、触らなかったもの。
    pub left: Vec<LeftFile>,
    /// 隔離の期限が来ていたので、消したもの。
    pub removed: Vec<UnusedFile>,
    /// いま隔離にあるもの。
    pub quarantine: Vec<Quarantined>,
}

/// アセットのフォルダ。まだないこともある。
#[derive(Debug)]
pub struct AssetFolder {
    parent: Dir,
    name: OsString,
}

/// 取り込みの排他・書きかけ・書き留めの名前のもと (`.import.lock` など)。
pub(crate) const IMPORT: &str = "import";

/// 取り込みの排他のファイル。
pub(crate) const LOCK_FILE: &str = ".import.lock";

/// 写せなかったものを、片付けずに残すという書き付け ([`keep_behind`])。
const KEPT: &str = "kept.json";

/// 中身の名前 `name` にあった、中身の違うファイルをよける名前。
fn aside(name: &OsStr, attempt: u32) -> OsString {
    let mut aside = name.to_owned();
    aside.push(format!(".aside-{attempt}"));
    aside
}

impl AssetFolder {
    /// プロジェクトファイル `project` のアセットのフォルダ: `<ファイル名>.assets`。
    /// `project` がシンボリックリンクなら、リンクの先の隣 (保存が置き換える場所と同じ)。
    ///
    /// # Errors
    ///
    /// プロジェクトファイルのフォルダを開けないとき。
    pub fn of_project(project: &Path) -> Result<Self, FileError> {
        crate::save::resolve(project)?.assets()
    }

    /// まだ保存していない文書 `document` のアセットのフォルダ: `parent` (復旧用のフォルダ) の `<document>.assets`。
    ///
    /// # Errors
    ///
    /// `parent` を開けないとき。
    pub fn staging(parent: &Path, document: &str) -> Result<Self, FileError> {
        let dir = Dir::open_exactly(parent).map_err(FileError::io(parent))?;
        Ok(Self::beside(dir, OsStr::new(document)))
    }

    /// `parent` の中の `<name>.assets`。
    pub(crate) fn beside(parent: Dir, name: &OsStr) -> Self {
        let mut folder = name.to_owned();
        folder.push(".assets");
        Self {
            parent,
            name: folder,
        }
    }

    /// `path` にあるフォルダ (見つかった、前のアセットのフォルダなど)。
    ///
    /// # Errors
    ///
    /// `path` が名前で終わっていないとき、それが入っているフォルダを開けないとき。
    pub fn at(path: &Path) -> Result<Self, FileError> {
        let not_a_name = || FileError::NotAFileName {
            path: path.to_owned(),
        };
        let name = path.file_name().ok_or_else(not_a_name)?.to_owned();
        let parent = Dir::open(crate::save::folder(path)).map_err(FileError::io(path))?;
        Ok(Self { parent, name })
    }

    /// 開いてあるフォルダ `parent` の中の `name`。
    pub(crate) fn within(parent: Dir, name: &str) -> Self {
        Self {
            parent,
            name: OsString::from(name),
        }
    }

    /// 人に見せるパス (途中の `/./` は除く)。
    #[must_use]
    pub fn path(&self) -> PathBuf {
        self.parent.shown(&self.name).components().collect()
    }

    /// フォルダがあるか。
    ///
    /// # Errors
    ///
    /// その名前にあるものが、フォルダとして開けないとき。
    pub fn exists(&self) -> Result<bool, FileError> {
        self.open().map(|dir| dir.is_some())
    }

    /// フォルダを開く。なければ `None`。シンボリックリンクはたどらない (アセットを、プロジェクトの外に置かせない)。
    pub(crate) fn open(&self) -> Result<Option<Dir>, FileError> {
        match self.parent.enter_exactly(&self.name) {
            Ok(dir) => Ok(Some(dir)),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(error) if error.kind() == std::io::ErrorKind::NotADirectory => {
                Err(self.not_a_folder())
            }
            Err(error) if self.parent.link(&self.name).ok().flatten().is_some() => {
                drop(error);
                Err(self.not_a_folder())
            }
            Err(error) => Err(FileError::io(&self.path())(error)),
        }
    }

    fn not_a_folder(&self) -> FileError {
        FileError::Foreign {
            path: self.path(),
            problem: "not a folder (a file or a symbolic link)".to_owned(),
        }
    }

    /// フォルダを開く。なければ作り、作ったことを装置に届くまで書き出す。
    pub(crate) fn open_or_make(&self, files: &(impl Files + ?Sized)) -> Result<Dir, FileError> {
        if let Some(dir) = self.open()? {
            return Ok(dir);
        }
        let shown = self.path();
        match self.parent.make(&self.name) {
            Err(error) if error.kind() != std::io::ErrorKind::AlreadyExists => {
                return Err(FileError::io(&shown)(error));
            }
            _ => {}
        }
        files
            .sync_dir(&self.parent)
            .map_err(FileError::io(&shown))?;
        self.open()?.ok_or_else(|| self.not_a_folder())
    }

    /// `content` が、隔離に移してあるか。
    #[must_use]
    pub fn is_quarantined(&self, content: &Identity) -> bool {
        let name = OsString::from(asset_file_name(content));
        let Some(dir) = self.open().ok().flatten() else {
            return false;
        };
        let batches = quarantine::batch_names(&dir).unwrap_or_default();
        batches.iter().any(|batch| {
            let within = Path::new(batch).join(&name);
            matches!(dir.look(within.as_os_str()), Ok(Look::File(now)) if now.bytes() == content.bytes())
        })
    }

    /// `contents` の状態を、同じ順で返す。フォルダは 1 度だけ開き、同じ中身は 1 度だけ読む。
    #[must_use]
    pub fn check<'a>(
        &self,
        contents: impl IntoIterator<Item = &'a Identity>,
        depth: Depth,
    ) -> Vec<AssetCheck> {
        let dir = self.open();
        let progress = Progress::default();
        once_each(contents, |content| {
            let part = progress.part(content.bytes());
            match &dir {
                Ok(Some(dir)) => {
                    check_one(&Disk, dir, content, depth, &part).unwrap_or(AssetCheck::Unreadable)
                }
                Ok(None) => AssetCheck::Missing,
                Err(_) => AssetCheck::Unreadable,
            }
        })
    }

    /// `contents` の中身を、すべて読んで確かめる ([`Depth::Full`])。長くかかるので、`progress` を進めながら。
    ///
    /// # Errors
    ///
    /// やめると言われたとき。開けるファイルの数が尽きたとき (「ない」「読めない」と、言わない)。
    pub fn verify(
        &self,
        files: &(impl Files + ?Sized),
        contents: &BTreeSet<Identity>,
        progress: &Progress,
    ) -> Result<BTreeMap<Identity, AssetCheck>, FileError> {
        progress.expect(total_bytes(contents));
        let dir = self.open();
        let mut checks = BTreeMap::new();
        for content in contents {
            let part = progress.part(content.bytes());
            let check = match &dir {
                Ok(Some(dir)) => match check_one(files, dir, content, Depth::Full, &part) {
                    Err(error) if is_exhausted(&error) => {
                        return Err(FileError::io_at_owned(self.path())(error));
                    }
                    check => check.unwrap_or(AssetCheck::Unreadable),
                },
                Ok(None) => AssetCheck::Missing,
                Err(FileError::Io { source, .. }) if is_exhausted(source) => {
                    return dir.map(|_| checks)
                }
                Err(_) => AssetCheck::Unreadable,
            };
            part.check().map_err(FileError::io_at_owned(self.path()))?;
            checks.insert(*content, check);
        }
        Ok(checks)
    }

    /// `dir` が、いまこのフォルダか。
    fn is_at(&self, dir: &Dir) -> bool {
        matches!(self.open(), Ok(Some(now)) if now.is_same(dir))
    }
}

/// `contents` の長さの合計。
fn total_bytes<'a>(contents: impl IntoIterator<Item = &'a Identity>) -> u64 {
    let bytes = contents.into_iter().map(Identity::bytes);
    bytes.fold(0, u64::saturating_add)
}

fn check_one(
    files: &(impl Files + ?Sized),
    dir: &Dir,
    content: &Identity,
    depth: Depth,
    part: &Part<'_>,
) -> std::io::Result<AssetCheck> {
    let name = OsString::from(asset_file_name(content));
    let same = match dir.length_of(&name)? {
        None => return Ok(AssetCheck::Missing),
        Some(found) if found != (true, content.bytes()) => false,
        Some(_) if depth == Depth::Quick => true,
        Some(_) => match dir.find(&name, None)? {
            Found::File(file, found) => holds_exactly(files, file, &found, content, part)?,
            Found::Missing => return Ok(AssetCheck::Missing),
            Found::Other(_) => false,
        },
    };
    Ok(if same {
        AssetCheck::Ok
    } else {
        AssetCheck::Changed
    })
}

/// `contents` の答えを、同じ順で返す。同じ中身のことは、1 度だけきく。
fn once_each<'a>(
    contents: impl IntoIterator<Item = &'a Identity>,
    mut ask: impl FnMut(&Identity) -> AssetCheck,
) -> Vec<AssetCheck> {
    let mut known = std::collections::BTreeMap::new();
    let contents = contents.into_iter();
    contents
        .map(|content| *known.entry(*content).or_insert_with(|| ask(content)))
        .collect()
}

/// 開いたファイルの中身が `content` か。長さが違えば読まず、合っていても、長さの 1 つ先で読むのをやめる。
fn holds_exactly(
    files: &(impl Files + ?Sized),
    file: File,
    found: &Metadata,
    content: &Identity,
    part: &Part<'_>,
) -> std::io::Result<bool> {
    let input = Metered::new(files, file, part);
    Ok(found.len() == content.bytes() && exactly(input, content.bytes())? == Some(*content))
}

/// `dir` の `name` が、名前どおりの中身のアセットなら、その中身と、読み始めたときの見た目。違えば、その理由。
///
/// 失敗 (外側の `Err`) は、やめると言われたとき、開けるファイルの数が尽きたとき: そのファイルのせいではない。
pub(crate) fn identify_by_name(
    files: &(impl Files + ?Sized),
    dir: &Dir,
    name: &OsStr,
    part: &Part<'_>,
) -> std::io::Result<Result<Verified, String>> {
    let found = match dir.find(name, None) {
        Err(error) if is_exhausted(&error) => return Err(error),
        found => found.map_err(|error| error.to_string()),
    };
    let verified = found.and_then(|found| identify(files, found, name, part));
    part.check()?;
    Ok(verified)
}

fn identify(
    files: &(impl Files + ?Sized),
    found: Found,
    name: &OsStr,
    part: &Part<'_>,
) -> Result<Verified, String> {
    let (file, found) = match found {
        Found::File(file, found) => (file, found),
        Found::Missing => return Err("it is gone".to_owned()),
        Found::Other(what) => return Err(format!("it is {what}")),
    };
    if !is_asset_name(name) {
        return Err("aoto does not give files this name".to_owned());
    }
    ours_alone(&found).map_err(|what| format!("it is {what}"))?;
    if found.len() > MAX_ASSET_BYTES {
        return Err("it is larger than any file aoto imports".to_owned());
    }
    let input = Metered::new(files, file, part);
    let content = exactly(input, found.len()).map_err(|error| error.to_string())?;
    let content = content.ok_or("it changed while it was being read")?;
    let asset = asset_file_name(&content);
    if name == OsStr::new(&asset) {
        Ok(Verified {
            entry: Entry {
                name: asset,
                content,
            },
            stamp: Stamp::of(&found),
        })
    } else {
        Err("its content does not match its name".to_owned())
    }
}

/// 開いている文書の、アセットのフォルダを共有で押さえておくもの。
///
/// 掛ける相手は、開いたフォルダそのもの (`flock`)。ファイルは増えない。持っているあいだ、ほかの aoto の片付けは進まない。
#[derive(Debug, Default)]
pub struct Held {
    dir: Option<Dir>,
    /// 押さえられなかった理由 (ほかの aoto が片付けている最中、排他のできないファイルシステム)。
    problem: Option<String>,
}

impl Held {
    /// `folder` を押さえる。もう押さえてあるなら、何もしない。まだないフォルダなら、何も押さえない。
    /// 待たない。押さえられなければ、次に呼ばれたときにまた試す。
    pub fn follow(&mut self, folder: &AssetFolder) {
        let _ = self.take(folder);
    }

    /// 何も押さえない。
    pub fn release(&mut self) {
        *self = Self::default();
    }

    /// [`Held::follow`] と同じ。返すのは、ほかの誰かが片付けている最中でないか。
    fn take(&mut self, folder: &AssetFolder) -> bool {
        let Ok(Some(dir)) = folder.open() else {
            self.release();
            return true;
        };
        if self.dir.as_ref().is_some_and(|held| held.is_same(&dir)) {
            return true;
        }
        let (dir, problem, free) = match dir.share() {
            Ok(Taken::Yes) => (Some(dir), None, true),
            Ok(Taken::Busy) => (None, Some("another aoto is clearing it".to_owned()), false),
            Err(error) => (None, Some(cannot_lock(&error)), true),
        };
        *self = Self { dir, problem };
        free
    }

    /// 書く前に押さえる。片付けの最中なら、`wait` まで待つ: 写し終えたばかりのものを、片付けられないように。
    fn before_writing(&mut self, folder: &AssetFolder, wait: Duration) -> Result<(), FileError> {
        let started = std::time::Instant::now();
        while !self.take(folder) {
            if started.elapsed() >= wait {
                return Err(FileError::Locked {
                    path: folder.path(),
                    waited: wait,
                });
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        Ok(())
    }

    /// ほかの誰も押さえていないと確かめて、独り占めする。返したものを手放すと、共有に戻る。
    fn exclusively(&mut self, folder: &AssetFolder) -> Result<Exclusive<'_>, AssetError> {
        self.take(folder);
        let path = folder.path();
        let refuse = |why: &str| AssetError::not_purged(format!("{}: {why}", path.display()));
        let problem = self.problem.as_deref();
        let dir = self
            .dir
            .as_ref()
            .ok_or_else(|| refuse(problem.unwrap_or("it cannot be opened")))?;
        match why_not_alone(dir.claim()) {
            None => Ok(Exclusive(dir)),
            Some(why) => Err(refuse(&why)),
        }
    }
}

/// 独り占めを試した結果 `taken` から、独り占めできたと言えない理由。
fn why_not_alone(taken: std::io::Result<Taken>) -> Option<String> {
    match taken {
        Ok(Taken::Yes) => None,
        Ok(Taken::Busy) => Some(
            "another aoto has this project open, and may use files that this one cannot see. \
             Close it there first"
                .to_owned(),
        ),
        Err(error) => Some(cannot_lock(&error)),
    }
}

fn cannot_lock(error: &std::io::Error) -> String {
    format!(
        "this file system cannot lock a folder ({error}), so whether another aoto uses it is unknown"
    )
}

/// 独り占めしているフォルダ。
struct Exclusive<'a>(&'a Dir);

impl Drop for Exclusive<'_> {
    fn drop(&mut self) {
        let _ = self.0.share();
    }
}

/// WAV のヘッダーから読んだこと。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Facts {
    pub(crate) channels: u16,
    pub(crate) sample_rate: u32,
    pub(crate) frames: u64,
}

/// 長さ `length` の `input` が、取り込めるファイルか。断る理由は、取り込み ([`prepare_import`]) と同じ。
pub(crate) fn examine(
    input: impl Read + Seek,
    path: &Path,
    length: u64,
) -> Result<Facts, FileError> {
    if length > MAX_ASSET_BYTES {
        return Err(AssetError::TooLarge {
            path: path.to_owned(),
            bytes: length,
        }
        .into());
    }
    let facts = inspect(input, path)?;
    source(path, facts, Identity::from_digest(length, [0; 32]))?;
    Ok(facts)
}

/// `path` のファイルの、参照に書く中身。範囲の外なら断る。
fn source(path: &Path, facts: Facts, content: Identity) -> Result<AssetSource, FileError> {
    let source = AssetSource {
        name: display_name(path),
        content,
        channels: facts.channels,
        sample_rate: facts.sample_rate,
        frames: facts.frames,
    };
    let out_of_range = |error: aoto_core::CommandError| AssetError::OutOfRange {
        path: path.to_owned(),
        problem: error.to_string(),
    };
    source.check().map_err(out_of_range)?;
    Ok(source)
}

/// ヘッダーを読む。読む量は、ファイルの大きさによらず上限つき ([`WavReader::new`])。
fn inspect(file: impl Read + Seek, path: &Path) -> Result<Facts, FileError> {
    let broken = || AssetError::Broken {
        path: path.to_owned(),
    };
    // ヘッダーのチャンクを飛び越えるたびに読み直すので、先読みは小さくする。
    let wav = WavReader::new(BufReader::with_capacity(64, file)).map_err(|error| match error {
        aoto_audiofile::Error::Io(error) if error.kind() != std::io::ErrorKind::UnexpectedEof => {
            FileError::io(path)(error)
        }
        aoto_audiofile::Error::Unsupported => AssetError::Unsupported {
            path: path.to_owned(),
        }
        .into(),
        _ => broken().into(),
    })?;
    if !matches!(
        wav.encoding(),
        Encoding::Int(16 | 24 | 32) | Encoding::Float(32)
    ) {
        return Err(AssetError::Unsupported {
            path: path.to_owned(),
        }
        .into());
    }
    Ok(Facts {
        channels: wav.channels(),
        sample_rate: wav.sample_rate(),
        frames: wav.frames(),
    })
}

/// ヘッダーを読むあいだも、読み終えたことを伝え、やめると言われたら止まる `file`。
struct Header<'a> {
    progress: &'a Progress,
    file: &'a File,
}

impl Read for Header<'_> {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        if self.progress.is_cancelled() {
            return Err(std::io::Error::other("cancelled"));
        }
        let mut file = self.file;
        let read = file.read(buffer);
        self.progress.answer();
        read
    }
}

impl Seek for Header<'_> {
    fn seek(&mut self, to: SeekFrom) -> std::io::Result<u64> {
        let mut file = self.file;
        file.seek(to)
    }
}

/// 取り込むファイル。開いて、ヘッダーと大きさを確かめてある。
pub(crate) struct Original {
    file: File,
    path: PathBuf,
    found: Metadata,
    facts: Facts,
    /// ファイルの前に付けるヘッダーと、ファイルから写す長さ ([`Input`])。ふつうの取り込みでは、空と、全部。
    head: Vec<u8>,
    limit: u64,
    /// 写したものの長さ。
    length: u64,
}

impl Original {
    pub(crate) fn open(progress: &Progress, path: &Path) -> Result<Self, FileError> {
        let file = crate::dir::open_to_read(path).map_err(FileError::io(path))?;
        let found = file.metadata().map_err(FileError::io(path))?;
        Self::of_file(progress, file, found, path)
    }

    /// 索引で見つけた音。写す・読むのは、開いて、しるしと比べたファイルそのもの。
    pub(crate) fn listed(
        progress: &Progress,
        path: &Path,
        seen: &Token,
    ) -> Result<Self, FileError> {
        let (file, found) = open_listed(path, seen)?;
        Self::of_file(progress, file, found, path)
    }

    /// 開いてある `file` と、そのとき見た `found`。写し終えたあとで、この `found` のままかを確かめる
    /// ([`Original::is_untouched`]) ので、ここで見直さない。`path` は、断るときに言う場所。
    fn of_file(
        progress: &Progress,
        file: File,
        found: Metadata,
        path: &Path,
    ) -> Result<Self, FileError> {
        if !found.is_file() {
            return Err(AssetError::NotAFile {
                path: path.to_owned(),
            }
            .into());
        }
        if found.len() > MAX_ASSET_BYTES {
            return Err(AssetError::TooLarge {
                path: path.to_owned(),
                bytes: found.len(),
            }
            .into());
        }
        let facts = inspect(
            Header {
                progress,
                file: &file,
            },
            path,
        )?;
        let length = found.len();
        let original = Self {
            file,
            path: path.to_owned(),
            found,
            facts,
            head: Vec::new(),
            limit: u64::MAX,
            length,
        };
        original.check_range()?;
        Ok(original)
    }

    /// テイクの音 `sound` の、頭から `sound.frames` フレーム。`shown` は、参照に書く名前と、断るときに言う場所。
    fn of_take(sound: Sound, shown: PathBuf) -> Result<Self, FileError> {
        let Sound {
            file,
            channels,
            rate,
            frames,
        } = sound;
        let io = || FileError::io(&shown);
        let found = file.metadata().map_err(io())?;
        let limit = frames.saturating_mul(u64::from(channels) * 4);
        let too_large = |bytes| AssetError::TooLarge {
            path: shown.clone(),
            bytes,
        };
        let head = u32::try_from(limit)
            .ok()
            .and_then(|bytes| {
                aoto_audiofile::header(channels, rate, aoto_audiofile::Format::F32, bytes).ok()
            })
            .ok_or_else(|| too_large(limit))?;
        let length = limit.saturating_add(head.len() as u64);
        if length > MAX_ASSET_BYTES {
            return Err(too_large(length).into());
        }
        let original = Self {
            file,
            found,
            facts: Facts {
                channels,
                sample_rate: rate,
                frames,
            },
            path: shown,
            head,
            limit,
            length,
        };
        original.check_range()?;
        Ok(original)
    }

    /// 指紋はまだないので、長さだけを入れて、範囲を確かめる。
    fn check_range(&self) -> Result<(), FileError> {
        self.source(Identity::from_digest(self.length, [0; 32]))
            .map(drop)
    }

    fn source(&self, content: Identity) -> Result<AssetSource, FileError> {
        source(&self.path, self.facts, content)
    }

    fn changed(&self) -> FileError {
        AssetError::SourceChanged {
            path: self.path.clone(),
        }
        .into()
    }

    /// 頼まれた場所。
    pub(crate) fn path(&self) -> &Path {
        &self.path
    }

    pub(crate) fn length(&self) -> u64 {
        self.length
    }

    /// チャンネル数、サンプリングレート、長さ (フレーム)。
    pub(crate) fn shape(&self) -> (u16, u32, u64) {
        let facts = &self.facts;
        (facts.channels, facts.sample_rate, facts.frames)
    }

    /// 頭から読む読み手。読んだぶんだけ `part` を進める。
    pub(crate) fn reader<'a, F: Files + ?Sized>(
        &self,
        files: &'a F,
        part: &'a Part<'a>,
    ) -> Result<impl Read + Seek + 'a, FileError> {
        let io = || FileError::io(&self.path);
        let mut file = self.file.try_clone().map_err(io())?;
        file.rewind().map_err(io())?;
        let metered = Metered::new(files, file, part);
        Ok(BufReader::with_capacity(64 * 1024, metered))
    }

    /// 開いてから、書き換えられていないか (大きさ・更新時刻・状態の変更時刻)。
    pub(crate) fn is_untouched(&self) -> std::io::Result<bool> {
        Ok(Stamp::of(&self.file.metadata()?) == Stamp::of(&self.found))
    }
}

/// 索引で見つけた音 `path` を開く。しるし `seen` のファイルでなければ、その理由で断る。
fn open_listed(path: &Path, seen: &Token) -> Result<(File, Metadata), FileError> {
    let gone = |error: std::io::Error| match error.kind() {
        ErrorKind::NotFound | ErrorKind::NotADirectory => AssetError::SoundGone {
            path: path.to_owned(),
        }
        .into(),
        _ => FileError::io(path)(error),
    };
    // 索引にあるのは、リンクをたどり終えた場所。同じファイルを、リンクを通って指していてもよい。
    let real = std::fs::canonicalize(path).map_err(gone)?;
    let changed = || AssetError::SoundChanged {
        path: path.to_owned(),
    };
    let (Some(folder), Some(name)) = (real.parent(), real.file_name()) else {
        return Err(changed().into());
    };
    // たどり終えたあとで途中がリンクに替わっていたら、開かない。
    let folder = Dir::open_whole(folder).map_err(gone)?;
    let away = || AssetError::SoundNotDownloaded {
        path: path.to_owned(),
    };
    if folder.is_dataless(name).map_err(FileError::io(path))? {
        return Err(away().into());
    }
    let (file, found) = match folder.find(name, None).map_err(gone)? {
        Found::File(file, found) => (file, found),
        Found::Missing => return Err(gone(ErrorKind::NotFound.into())),
        Found::Other(_) => return Err(changed().into()),
    };
    if crate::dir::flags(&found) & crate::dir::DATALESS != 0 {
        return Err(away().into());
    }
    if Token::of(&real, &Stamp::of(&found)) != *seen {
        return Err(changed().into());
    }
    Ok((file, found))
}

/// `path` が、いまも、しるし `seen` のファイルか。読み始めるときと同じように場所からたどり直すので、開いたファイルがよそへ動いたことも分かる。
///
/// # Errors
///
/// なくなった・替わった・手元にないなら、その理由。
pub(crate) fn still_listed(path: &Path, seen: &Token) -> Result<(), FileError> {
    open_listed(path, seen).map(drop)
}

/// 表示する名前: もとのファイルの名前。長すぎれば、文字の境目で切る。
fn display_name(path: &Path) -> String {
    let name = path.file_name().unwrap_or(path.as_os_str());
    let mut name = name.to_string_lossy().into_owned();
    while name.len() > MAX_ASSET_NAME_BYTES {
        name.pop();
    }
    name
}

/// 書きかけを隔離する理由。
const INTERRUPTED: &str = "an import stopped before it was finished";

/// 準備 (長い読み書き) に要るもの: ファイルシステム、排他を待つ時間の上限、進み具合とやめる合図。
#[derive(Debug, Clone, Copy)]
pub struct Task<'a, F> {
    pub files: F,
    pub wait: Duration,
    pub progress: &'a Progress,
}

/// 排他を待つあいだ、やめる合図を見る間隔。
const CANCEL_POLL: Duration = Duration::from_millis(50);

impl<F: Files> Task<'_, F> {
    /// `take` を、取れるか、待つ時間を過ぎるか、やめると言われるまで、短く待っては繰り返す。
    pub(crate) fn patiently<T>(
        &self,
        mut take: impl FnMut(Duration) -> Result<T, FileError>,
    ) -> Result<T, FileError> {
        let started = std::time::Instant::now();
        loop {
            let left = self.wait.saturating_sub(started.elapsed());
            match take(left.min(CANCEL_POLL)) {
                Err(FileError::Locked { .. })
                    if left > CANCEL_POLL && !self.progress.is_cancelled() => {}
                Err(FileError::Locked { path, .. }) => {
                    return Err(FileError::Locked {
                        path,
                        waited: self.wait,
                    });
                }
                done => return done,
            }
        }
    }
}

/// 開いて排他した、アセットのフォルダと、この書き手の書きかけ。書くのは、これを持っているあいだだけ。
///
/// 手放すと、まだ名前を付けていない書きかけを消し、書き留めを消してから、排他を手放す。
/// だから、どこでやめても・何が失敗しても、書きかけは残らない (中身の名前の付いたものには触らない)。
struct Writing<F: Files> {
    files: F,
    place: Place,
    notes: Notes,
    /// いま写している途中の書きかけ (1 度に 1 つ)。
    draft: Option<Draft>,
    /// 写し終えて、まだ名前を付けていない書きかけ。開いてはいない。
    sealed: BTreeMap<OsString, Sealed>,
    /// 作った書きかけの数。
    made: u32,
    lock: WriteLock,
}

/// 写すもとと、その長さ。`shown` は、読めなかったときに言う場所。
struct Input<'a> {
    /// `file` の前に書くもの (ヘッダーのないテイクの、WAV のヘッダー)。
    head: &'a [u8],
    file: File,
    /// `file` から写す長さの上限。ファイルの終わりまでなら [`u64::MAX`]。
    limit: u64,
    /// 写し終えたときの長さ。
    length: u64,
    part: &'a Part<'a>,
}

impl<F: Files> Writing<F> {
    /// フォルダを押さえて (`held`)、書く権利を取る。止まった書き手の書きかけは、消さずに隔離する
    /// (音声の続きかもしれない)。
    fn begin(task: Task<'_, F>, folder: &AssetFolder, held: &mut Held) -> Result<Self, FileError> {
        let dir = folder.open_or_make(&task.files)?;
        task.patiently(|wait| held.before_writing(folder, wait))?;
        Self::on(task, dir)
    }

    /// フォルダ `dir` に書く権利を取る。
    fn on(task: Task<'_, F>, dir: Dir) -> Result<Self, FileError> {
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
            quarantine::admit(&files, place.dir(), &entries, INTERRUPTED).map(drop)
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

    fn dir(&self) -> &Dir {
        self.place.dir()
    }

    /// `input` を、書きかけに写す。確かめておいた長さを超えたら、終わりまで読まずにやめる (`Ok(None)`):
    /// 書き足され続けているファイル (録音中のものなど) を、追いかけない。
    fn copy(&mut self, input: Input<'_>) -> Result<Option<(Sealed, Identity)>, FileError> {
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

    /// 書きかけを 1 つ作って、書き手ごと、書く口にする。
    fn into_pen(mut self) -> Result<Pen<F>, FileError> {
        let number = self.made;
        self.made = number.saturating_add(1);
        let (files, place, lock) = (&self.files, &self.place, &self.lock);
        let io = FileError::io_at_owned(place.dir().path().to_owned());
        let created = Draft::create(files, place.dir(), place.name(), 0o666, number);
        let draft = self.draft.insert(created.map_err(io)?);
        let noted = WriteLock::note(lock, files, place, &mut self.notes, draft);
        noted.map_err(FileError::io(place.dir().path()))?;
        Ok(Pen(self))
    }

    /// 書き終えた書きかけを、装置に届くまで書き出し、読み直して指紋を取る。返すのは、書いたものと、その形。
    fn close(&mut self, read: &Part<'_>) -> Result<(Sealed, Identity, Facts), FileError> {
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
    fn copy_original(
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
    fn discard(&mut self, sealed: &Sealed) {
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
    fn hits(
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
    fn examine(&self, content: &Identity, part: &Part<'_>) -> Result<There, FileError> {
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
    fn piece(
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
    fn recheck(&self, piece: &Piece) -> Result<Act, FileError> {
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
    fn place(&mut self, piece: &Piece, act: Act) -> Result<(), FileError> {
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

fn changed(path: PathBuf) -> FileError {
    AssetError::DestinationChanged { path }.into()
}

/// 中身の名前にあったもの。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum There {
    Nothing,
    /// 名前どおりの中身のファイルと、そのときの見た目。
    Same(Stamp),
    /// 名前と中身の合わないもの (`None` は、ふつうのファイルではないもの)。
    Wrong(Option<Stamp>),
    Folder,
}

/// 中身の名前に、違う中身のファイルがあったとき。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Wrong {
    /// 触らずに断る。
    Refuse,
    /// 別の名前によける (消さない)。
    SetAside,
}

/// 確定で、中身の名前にすること。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Act {
    /// もうあるものを使う。
    Use,
    Place,
    SetAsideAndPlace,
}

/// 名前を付けるばかりになった中身 1 つ。
#[derive(Debug)]
struct Piece {
    content: Identity,
    /// 書きかけ。もうあるものを使うなら `None`。
    sealed: Option<Sealed>,
    /// 準備で確かめたときに、中身の名前にあったもの。
    there: There,
}

/// 写し終えて、中身の名前を付けるばかりになったファイル。フォルダの排他と、押さえも持っている。
///
/// 名前を付けるのは [`Ready::commit`] だけで、これを使い切る (2 度は確定できない)。確定せずに手放すと、
/// 書きかけは消える。
#[must_use]
pub struct Ready<F: Files> {
    // 手放す順: 書きかけ、排他、押さえ。
    writing: Option<Writing<F>>,
    pieces: Vec<Piece>,
    left: Vec<LeftFile>,
    asked: BTreeSet<Identity>,
    held: Held,
}

/// 断ったわけを、1 行に並べたもの。
fn reasons(refused: &[FileError]) -> String {
    let each: Vec<_> = refused.iter().map(ToString::to_string).collect();
    each.join("; ")
}

impl<F: Files> Ready<F> {
    /// `contents` が、どれも準備したものに入っているか (写せなかったと分かっているものも含む)。
    #[must_use]
    pub fn covers(&self, contents: &BTreeSet<Identity>) -> bool {
        contents.is_subset(&self.asked)
    }

    /// 書きかけに、中身の名前を付ける。返すのは、写せなかったもの。
    ///
    /// 短い: 中身は読まない・書かない。ファイル 1 つにつき、確かめる 1 回と rename 1 回、最後にフォルダの書き出しが 1 回。
    ///
    /// `folder` は、**いま**参照を足す文書のフォルダ。写した先と違えば (別の場所に保存した、フォルダが動かされた)、断る。
    ///
    /// # Errors
    ///
    /// 写した先が `folder` でないとき ([`AssetError::FolderChanged`])、行き先にあったものが準備のときから変わったとき
    /// ([`AssetError::DestinationChanged`])。どちらも、何も名前を付けていない。名前を付けられない・書き出せないとき
    /// (付けた名前は取り下げる。それもできなければ、どこからも使われていない完全なファイルとして残りうる)。
    pub fn commit(self, folder: &AssetFolder) -> Result<Vec<LeftFile>, FileError> {
        self.place(folder).map(Placed::keep)
    }

    /// [`Ready::commit`] と同じく名前を付けるが、参照を足すまでは、仮のもの: [`Placed::keep`] せずに手放すと、取り下げる。
    ///
    /// # Errors
    ///
    /// [`Ready::commit`] と同じ。
    pub fn place(self, folder: &AssetFolder) -> Result<Placed<F>, FileError> {
        let Self {
            writing,
            pieces,
            left,
            asked: _,
            held,
        } = self;
        let mut placed = Placed {
            put: Vec::new(),
            writing,
            left,
            _held: held,
        };
        let Some(writing) = &mut placed.writing else {
            return Ok(placed);
        };
        belongs(folder, writing.dir())?;
        let acts = pieces.iter().map(|piece| writing.recheck(piece));
        let acts = acts.collect::<Result<Vec<Act>, FileError>>()?;
        for (piece, act) in pieces.iter().zip(acts) {
            // 失敗したら、ここまでに付けた名前は、`placed` を手放すときに取り下げる。
            writing.place(piece, act)?;
            if let Some(sealed) = piece.sealed.clone().filter(|_| act != Act::Use) {
                placed.put.push((piece.content, sealed));
            }
        }
        if pieces.iter().any(|piece| piece.sealed.is_some()) {
            let synced = writing.files.sync_dir(writing.place.dir());
            synced.map_err(FileError::io(writing.place.dir().path()))?;
        }
        Ok(placed)
    }
}

/// 中身の名前を付けたが、まだどこからも使われていないファイル。フォルダの排他も、押さえも、持ったまま。
///
/// [`Placed::keep`] すれば残る。手放せば、**この手が付けた名前だけ**を取り下げる: もとからあったファイル (ほかの文書と
/// 分け合っているもの) は、そのまま使うので、ここには入らない。
#[must_use]
pub struct Placed<F: Files> {
    /// 名前を付けたもの。
    put: Vec<(Identity, Sealed)>,
    // 手放す順: 名前 (`Drop`)、書きかけと排他、押さえ。
    writing: Option<Writing<F>>,
    left: Vec<LeftFile>,
    _held: Held,
}

impl<F: Files> Placed<F> {
    /// 名前を付けた先が、いまの `folder` か。
    ///
    /// # Errors
    ///
    /// 違うとき ([`AssetError::FolderChanged`])。
    pub fn is_in(&self, folder: &AssetFolder) -> Result<(), FileError> {
        match &self.writing {
            Some(writing) => belongs(folder, writing.dir()),
            None => Ok(()),
        }
    }

    /// 残す。参照を足したあとに呼ぶ。返すのは、写せなかったもの。
    pub fn keep(mut self) -> Vec<LeftFile> {
        self.put.clear();
        std::mem::take(&mut self.left)
    }
}

impl<F: Files> Drop for Placed<F> {
    fn drop(&mut self) {
        let Some(writing) = &self.writing else { return };
        for (content, sealed) in &self.put {
            let name = OsString::from(asset_file_name(content));
            // 消せなければ、どこからも使われていない、完全なファイルとして残る (`asset-unused` に出る)。
            let _ = removal::taken_back(&writing.files, writing.dir(), &name, sealed);
        }
    }
}

/// `dir` が、いまの `folder` か。
fn belongs(folder: &AssetFolder, dir: &Dir) -> Result<(), FileError> {
    if folder.is_at(dir) {
        return Ok(());
    }
    Err(AssetError::FolderChanged {
        path: folder.path(),
    }
    .into())
}

/// `path` の WAV を `folder` に取り込む準備をする (モジュールの先頭の手順の 4 まで)。返すのは、参照に書く中身。
/// `held` は、`folder` を押さえておくもの (写し始める前から、確定するか手放すまで)。`seen` があれば、索引で見つけた音の
/// しるし: いまもそのファイルのときだけ、取り込む ([`AssetError::SoundGone`]、[`AssetError::SoundChanged`])。
///
/// # Errors
///
/// 取り込めないファイルのとき ([`AssetError`])、読めない・書けないとき、排他を取れないとき、やめると言われたとき。
/// どの場合も、書きかけも、中身の名前のファイルも、増えていない。
pub fn prepare_import<F: Files>(
    task: Task<'_, F>,
    folder: &AssetFolder,
    held: Held,
    path: &Path,
    seen: Option<&Token>,
) -> Result<(AssetSource, Ready<F>), FileError> {
    let original = match seen {
        Some(seen) => Original::listed(task.progress, path, seen)?,
        None => Original::open(task.progress, path)?,
    };
    let (content, ready) = copied(task, folder, held, &original, |_| Ok(Wrong::Refuse))?;
    Ok((original.source(content)?, ready))
}

/// [`prepare_import`] に加えて、音の中の打音の頭 ([`HitFinder`]) も見つける。頭を探すのは、もとのファイルではなく、いま写したもの:
/// 見つけた頭は、いつも、参照に書く中身のもの。持つのは、ひとかたまりと頭だけで、ファイルの長さによらない。
///
/// # Errors
///
/// [`prepare_import`] と同じ。音のデータが途中で切れているときも。
pub fn prepare_import_with_hits<F: Files>(
    task: Task<'_, F>,
    folder: &AssetFolder,
    held: Held,
    path: &Path,
    seen: Option<&Token>,
) -> Result<(AssetSource, Vec<u32>, Ready<F>), FileError> {
    let original = match seen {
        Some(seen) => Original::listed(task.progress, path, seen)?,
        None => Original::open(task.progress, path)?,
    };
    let progress = task.progress;
    let mut hits = Vec::new();
    let look = |writing: &Writing<F>, sealed: &Sealed, _: &Identity| {
        let part = progress.part(original.length);
        hits = writing.hits(sealed, &original, &part)?;
        Ok(Wrong::Refuse)
    };
    let (content, ready) = copied_and_read(task, folder, held, &original, original.length, look)?;
    Ok((original.source(content)?, hits, ready))
}

/// 録音したテイクの音 `sound` を、WAV として `folder` に取り込む準備をする。`name` は、参照に書く名前。
/// テイクのファイルには触らない (ヘッダーは、写す先にだけ書く)。
///
/// # Errors
///
/// [`prepare_import`] と同じ。
pub fn prepare_take<F: Files>(
    task: Task<'_, F>,
    folder: &AssetFolder,
    held: Held,
    sound: Sound,
    name: &str,
) -> Result<(AssetSource, Ready<F>), FileError> {
    let original = Original::of_take(sound, PathBuf::from(name))?;
    let (content, ready) = copied(task, folder, held, &original, |_| Ok(Wrong::Refuse))?;
    Ok((original.source(content)?, ready))
}

/// 作る音のチャンネルの数。
const MADE_CHANNELS: u16 = 2;

/// 書きかけに書く口。手放すと、書きかけは消える ([`Writing`])。
struct Pen<F: Files>(Writing<F>);

impl<F: Files> Pen<F> {
    fn draft(&self) -> std::io::Result<&Draft> {
        let draft = self.0.draft.as_ref();
        draft.ok_or_else(|| std::io::Error::other("the file is already closed"))
    }
}

impl<F: Files> Write for Pen<F> {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.draft()?;
        if let Some(draft) = &mut self.0.draft {
            draft.write(&self.0.files, bytes)?;
        }
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl<F: Files> Seek for Pen<F> {
    fn seek(&mut self, to: SeekFrom) -> std::io::Result<u64> {
        self.draft()?.file().seek(to)
    }
}

/// 作っている途中の音 ([`prepare_made`])。
///
/// フォルダを開く (なければ作る) のは、はじめて 0 でない音が来たとき。それまでの無音は、数えておいて、そこで書く。
/// だから、終わりまで無音だったと分かって断るときには、フォルダも、排他のファイルも、できていない。
/// (できたものを消して戻すのでは、足りない: 排他のファイルを消すと、それを待っている別の aoto が、消えたものを排他する。)
pub struct Making<'a, F: Files> {
    // 手放す順: 書きかけと排他、押さえ。
    writer: Option<WavWriter<Pen<F>>>,
    held: Held,
    /// まだ開いていなければ、開くのに要るもの。
    task: Option<Task<'a, F>>,
    folder: &'a AssetFolder,
    rate: u32,
    /// まだ書いていない、先頭の無音 (チャンネルごとに数えた値の数)。
    silent: usize,
    shown: PathBuf,
    part: Part<'a>,
}

impl<F: Files> Making<'_, F> {
    /// 続きの音 (ステレオ interleaved) を書く。先頭の無音の `-0.0` は、`0.0` になる。
    ///
    /// # Errors
    ///
    /// フォルダを開けないとき、排他を取れないとき、書けないとき、やめると言われたとき。
    pub fn write(&mut self, samples: &[f32]) -> Result<(), FileError> {
        self.pass()?;
        if self.writer.is_none() && samples.iter().all(|x| *x == 0.0) {
            self.silent = self.silent.saturating_add(samples.len());
        } else {
            self.open()?;
            self.put(samples)?;
        }
        self.part.advance(size_of_val(samples) as u64);
        Ok(())
    }

    /// まだ何も書かないところで、やめると言われたかを見る。
    ///
    /// # Errors
    ///
    /// やめると言われたとき。
    pub fn pass(&self) -> Result<(), FileError> {
        self.part.check().map_err(FileError::io(&self.shown))
    }

    /// まだなら、フォルダを開いて、書きかけを作り、先頭の無音を書く。
    fn open(&mut self) -> Result<(), FileError> {
        let Some(task) = self.task.take() else {
            return Ok(());
        };
        let pen = Writing::begin(task, self.folder, &mut self.held)?.into_pen()?;
        let draft = pen.draft().map_err(FileError::io(&self.shown))?;
        self.shown = pen.0.dir().shown(draft.name());
        let writer = WavWriter::new(pen, MADE_CHANNELS, self.rate, Format::F32);
        self.writer = Some(writer.map_err(|error| unwritten(&self.shown, error))?);
        let zeros = [0.0; 1024];
        while self.silent > 0 {
            self.pass()?;
            let now = zeros.split_at(self.silent.min(zeros.len())).0;
            self.put(now)?;
            self.silent -= now.len();
        }
        Ok(())
    }

    fn put(&mut self, samples: &[f32]) -> Result<(), FileError> {
        let failed = || std::io::Error::other("the file could not be made");
        let written = match &mut self.writer {
            Some(writer) => writer.write(samples),
            None => Err(aoto_audiofile::Error::Io(failed())),
        };
        written.map_err(|error| unwritten(&self.shown, error))
    }

    /// 書き終えて、ヘッダーに長さを書く。
    fn finish(mut self) -> Result<(Writing<F>, Held), FileError> {
        self.open()?;
        let failed = || changed(self.shown.clone());
        let pen = self.writer.take().ok_or_else(failed)?.finish();
        let pen = pen.map_err(|error| unwritten(&self.shown, error))?;
        Ok((pen.0, self.held))
    }
}

fn unwritten(shown: &Path, error: aoto_audiofile::Error) -> FileError {
    let error = match error {
        aoto_audiofile::Error::Io(error) => error,
        other => std::io::Error::other(other),
    };
    FileError::io(shown)(error)
}

/// `fill` の作る音 (ステレオ、32-bit float、多くても `most` フレーム) を、`folder` のアセットにする準備をする。`name` は、参照に書く名前。
/// 進み具合の合計は、書くのと読み直すのとで、音の大きさの 2 つぶん。
///
/// # Errors
///
/// アセットの上限を超える長さのとき ([`AssetError::TooLarge`]。`fill` は呼ばない)、`fill` が失敗したとき、書けないとき、排他を取れないとき、
/// やめると言われたとき。どの場合も、書きかけも、中身の名前のファイルも、増えていない。0 でない音を書く前に失敗したのなら、
/// フォルダもできていない ([`Making`])。
pub fn prepare_made<F: Files, E: From<FileError>>(
    task: Task<'_, F>,
    folder: &AssetFolder,
    held: Held,
    (name, rate, most): (&str, u32, u64),
    fill: impl FnOnce(&mut Making<'_, F>) -> Result<(), E>,
) -> Result<(AssetSource, Ready<F>), E> {
    let bytes = most.saturating_mul(u64::from(MADE_CHANNELS) * 4);
    let whole = Format::F32.file_bytes(MADE_CHANNELS, most);
    if !whole.is_ok_and(|whole| whole <= MAX_ASSET_BYTES) {
        let path = PathBuf::from(name);
        return Err(FileError::from(AssetError::TooLarge { path, bytes }).into());
    }
    let progress = task.progress;
    progress.expect(bytes.saturating_mul(2));
    let mut making = Making {
        writer: None,
        held,
        task: Some(task),
        folder,
        rate,
        silent: 0,
        shown: folder.path(),
        part: progress.part(bytes),
    };
    fill(&mut making)?;
    let (mut writing, held) = making.finish()?;
    let (sealed, content, facts) = writing.close(&progress.part(bytes))?;
    let source = source(Path::new(name), facts, content)?;
    let there = writing.examine(&content, &progress.part(0))?;
    let piece = writing.piece(content, Some(sealed), there, Wrong::Refuse)?;
    let ready = Ready {
        writing: Some(writing),
        pieces: vec![piece],
        left: Vec::new(),
        asked: BTreeSet::from([content]),
        held,
    };
    Ok((source, ready))
}

/// 音のファイルを読んで分かったこと。読んだところより先のことは、言わない。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    /// ヘッダーが使えないので、そこでやめた。その先は読んでいない。
    BadHeader,
    /// 終わりまで読んだ。言われた中身ではなかった。
    WrongContent,
    /// 終わりまで読んだ。言われた中身だった。
    RightContent,
}

/// 読んだファイルの見た目と、分かったこと。作るのは、読んだところ ([`copy_all_and_judge`]) だけ。
#[derive(Debug, Clone, Copy)]
pub(crate) struct Judged {
    stamp: Stamp,
    verdict: Verdict,
}

impl Judged {
    /// いまの見た目が `now` のファイルについて、言えること。読んだときのままでなければ、ない。
    pub(crate) fn of(&self, now: &Stamp) -> Option<Verdict> {
        (self.stamp == *now).then_some(self.verdict)
    }
}

/// アセット `wanted` を `from` から `to` に写す準備をする (プロジェクトとライブラリの間)。返すのは、参照に書く中身。
/// 中身の指紋が合わなければ写さない: プリセットが、違う音を鳴らすことはない。
/// 行き先の名前に違うファイルがあれば、確定のときに、消さずによける。
///
/// # Errors
///
/// [`prepare_import`] と同じ。音がない・書き換えられているとき ([`AssetError::NoSound`])。
pub fn prepare_copy<F: Files>(
    task: Task<'_, F>,
    from: &AssetFolder,
    to: &AssetFolder,
    held: Held,
    wanted: &AssetSource,
) -> Result<(AssetSource, Ready<F>), FileError> {
    let (mut sources, ready) =
        copy_all_and_judge(task, from, to, held, &[wanted], &mut Vec::new())?;
    let source = sources.pop();
    let source = source.ok_or_else(|| lost(wanted, from, "it was not read"))?;
    Ok((source, ready))
}

/// [`prepare_copy`] を、いくつもの音に。1 つの排他の中で写し、確定もまとめて 1 度: 名前は、どれも付くか、どれも付かない。
/// もとのファイルは 1 つずつ開く。返す中身は、`wanted` の順 (同じ中身は、2 度書かない)。
///
/// 読んで分かったことは、断るときも、`judged` に入れる。
pub(crate) fn copy_all_and_judge<F: Files>(
    task: Task<'_, F>,
    from: &AssetFolder,
    to: &AssetFolder,
    mut held: Held,
    wanted: &[&AssetSource],
    judged: &mut Vec<(Identity, Judged)>,
) -> Result<(Vec<AssetSource>, Ready<F>), FileError> {
    let progress = task.progress;
    let asked: BTreeSet<Identity> = wanted.iter().map(|own| own.content).collect();
    progress.expect(total_bytes(&asked));
    let (mut task, mut writing) = (Some(task), None);
    let (mut sources, mut pieces) = (Vec::new(), Vec::new());
    for wanted in wanted {
        let lost = |reason: &str| lost(wanted, from, reason);
        let (original, stamp) = open_wanted(progress, from, wanted, judged)?;
        // 1 つめを確かめるまで、フォルダも作らない。
        let writing = match (&mut writing, task.take()) {
            (Some(writing), _) => writing,
            (none, Some(task)) => none.insert(Writing::begin(task, to, &mut held)?),
            (None, None) => return Err(lost("it was not read").into()),
        };
        let part = progress.part(original.length);
        let (sealed, content) = writing.copy_original(&original, &part)?;
        let right = content == wanted.content;
        let verdict = if right {
            Verdict::RightContent
        } else {
            Verdict::WrongContent
        };
        judged.push((wanted.content, Judged { stamp, verdict }));
        if !right {
            return Err(lost("its content was changed").into());
        }
        let there = writing.examine(&content, &part)?;
        pieces.push(writing.piece(content, Some(sealed), there, Wrong::SetAside)?);
        sources.push(AssetSource {
            name: wanted.name.clone(),
            ..original.source(content)?
        });
    }
    let ready = Ready {
        writing,
        pieces,
        left: Vec::new(),
        asked,
        held,
    };
    Ok((sources, ready))
}

/// `wanted` を `from` から渡せない理由。
fn lost(wanted: &AssetSource, from: &AssetFolder, reason: &str) -> AssetError {
    AssetError::NoSound {
        name: wanted.name.clone(),
        path: from.path(),
        reason: reason.to_owned(),
    }
}

/// `from` にある `wanted` のファイル。ヘッダーまで読む。
fn open_wanted(
    progress: &Progress,
    from: &AssetFolder,
    wanted: &AssetSource,
    judged: &mut Vec<(Identity, Judged)>,
) -> Result<(Original, Stamp), FileError> {
    let name = OsString::from(asset_file_name(&wanted.content));
    let shown = from.path().join(&name);
    let found = match from.open()? {
        Some(dir) => dir.find(&name, None).map_err(FileError::io(&shown))?,
        None => Found::Missing,
    };
    let (file, found) = match found {
        Found::File(file, found) => (file, found),
        Found::Missing => return Err(lost(wanted, from, "it is not there").into()),
        Found::Other(what) => return Err(lost(wanted, from, &format!("it is {what}")).into()),
    };
    let stamp = Stamp::of(&found);
    let original = Original::of_file(progress, file, found, &shown).inspect_err(|error| {
        if let FileError::Asset(
            AssetError::Broken { .. }
            | AssetError::Unsupported { .. }
            | AssetError::OutOfRange { .. },
        ) = error
        {
            let verdict = Verdict::BadHeader;
            judged.push((wanted.content, Judged { stamp, verdict }));
        }
    })?;
    Ok((original, stamp))
}

/// `original` を `folder` に写し、名前を付けるばかりにする。`accept` は、写した中身を受け付けるかを決める。
fn copied<F: Files>(
    task: Task<'_, F>,
    folder: &AssetFolder,
    held: Held,
    original: &Original,
    accept: impl FnOnce(&Identity) -> Result<Wrong, FileError>,
) -> Result<(Identity, Ready<F>), FileError> {
    let accept = |_: &_, _: &_, content: &_| accept(content);
    copied_and_read(task, folder, held, original, 0, accept)
}

/// [`copied`] と同じ。`accept` は、写した書きかけを `more` バイト読んでよい。
fn copied_and_read<F: Files>(
    task: Task<'_, F>,
    folder: &AssetFolder,
    mut held: Held,
    original: &Original,
    more: u64,
    accept: impl FnOnce(&Writing<F>, &Sealed, &Identity) -> Result<Wrong, FileError>,
) -> Result<(Identity, Ready<F>), FileError> {
    let progress = task.progress;
    progress.expect(original.length.saturating_add(more));
    let mut writing = Writing::begin(task, folder, &mut held)?;
    let part = progress.part(original.length);
    let (sealed, content) = writing.copy_original(original, &part)?;
    let wrong = accept(&writing, &sealed, &content)?;
    let there = writing.examine(&content, &part)?;
    let piece = writing.piece(content, Some(sealed), there, wrong)?;
    let ready = Ready {
        writing: Some(writing),
        pieces: vec![piece],
        left: Vec::new(),
        asked: BTreeSet::from([content]),
        held,
    };
    Ok((content, ready))
}

/// [`prepare_locate`] の結果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Located {
    /// 探していた中身だった。参照は変わらない。
    Found,
    /// 違う中身だったが、それに替えると言われていた。確定したら、参照を、これに替える。
    Replacement(AssetSource),
}

/// なくなった (書き換えられた) アセット `wanted` を、`path` のファイルから戻す準備をする。
///
/// 中身が同じファイルだけを受け付ける。違う中身は、`replace` のときだけ、新しいアセットとして取り込む。
/// 中身の名前に違うファイルがあれば、確定のときに、消さずによける。フォルダがあれば、触らずに断る。
///
/// # Errors
///
/// [`prepare_import`] と同じ。中身が違うのに `replace` でないとき ([`AssetError::Different`])。
pub fn prepare_locate<F: Files>(
    task: Task<'_, F>,
    folder: &AssetFolder,
    held: Held,
    path: &Path,
    wanted: &Identity,
    replace: bool,
) -> Result<(Located, Ready<F>), FileError> {
    let original = Original::open(task.progress, path)?;
    let accept = |found: &Identity| {
        if found == wanted || replace {
            return Ok(Wrong::SetAside);
        }
        Err(AssetError::Different {
            path: path.to_owned(),
            expected: *wanted,
            found: *found,
        }
        .into())
    };
    let (content, ready) = copied(task, folder, held, &original, accept)?;
    let located = if content == *wanted {
        Located::Found
    } else {
        Located::Replacement(original.source(content)?)
    };
    Ok((located, ready))
}

/// もとのフォルダの中の、アセットがありうる場所: フォルダそのもの (`None`) と、その隔離 (名前)。
type Spot = Option<OsString>;

/// `source` の `spots` のうち、`content` の名前と長さのファイルがあるところ。1 つもなければ、内側の `Err` に理由。
/// 開かずに見る (中身が合っているかは、写しながら確かめる)。だから、いくつ候補があっても、開けるファイルの数を使わない。
fn candidates<'a>(
    source: &Dir,
    spots: &'a [Spot],
    content: &Identity,
) -> std::io::Result<Result<Vec<&'a Spot>, String>> {
    let name = asset_file_name(content);
    let mut reason = "it is not there".to_owned();
    let mut found = Vec::new();
    for spot in spots {
        let within = Path::new(spot.as_deref().unwrap_or(OsStr::new("."))).join(&name);
        match source.look(within.as_os_str()) {
            Ok(Look::File(it)) if it.bytes() == content.bytes() => found.push(spot),
            Ok(Look::File(_)) => "its content was changed".clone_into(&mut reason),
            Ok(Look::Missing) => {}
            Ok(Look::Other) => "there is something else in its place".clone_into(&mut reason),
            Err(error) if is_exhausted(&error) => return Err(error),
            Err(error) => reason = format!("it cannot be read: {error}"),
        }
    }
    Ok(if found.is_empty() {
        Err(reason)
    } else {
        Ok(found)
    })
}

/// `source` の `spot` にある `content` のファイルを、読むために開く。もうなければ `None`。
fn open_at(source: &Dir, spot: &Spot, content: &Identity) -> std::io::Result<Option<File>> {
    let name = OsString::from(asset_file_name(content));
    let found = match spot {
        None => source.find(&name, None),
        Some(batch) => source
            .enter_exactly(batch)
            .and_then(|batch| batch.find(&name, None)),
    };
    match found {
        Ok(Found::File(file, _)) => Ok(Some(file)),
        Err(error) if is_exhausted(&error) => Err(error),
        _ => Ok(None),
    }
}

/// `contents` を `from` (か、その隔離) から `to` に写す準備をする。保存先が変わるとき、プロジェクトファイルを書く前に呼ぶ。
/// `held` は、`to` を押さえておくもの。
///
/// 確定が返すのは、**写せなかったもの**。返さなかったものは、どれも、名前どおりの中身で `to` にある
/// (写しながら指紋を取ったか、もとからあったものを読んで確かめた)。行き先にもとからあったものも、もとのフォルダにあるか
/// どうかによらず、確定で見た目を確かめ直す: 変わっていれば、プロジェクトファイルは書かれない。
/// ない・書き換えられているものは写さないが、保存は止めない。
/// 中身の名前に**違う中身**があれば、置き換えずに断る
/// (プロジェクトファイルを置き換えてよいと言われていても、それはアセットへの同意ではない)。
///
/// # Errors
///
/// 書けないとき、行き先の名前に違う中身があるとき ([`FileError::Foreign`])、開けるファイルの数が尽きたとき、
/// やめると言われたとき。写し終えていたものも、行き先に残らない。
pub fn prepare_bring<F: Files>(
    task: Task<'_, F>,
    from: &AssetFolder,
    to: &AssetFolder,
    mut held: Held,
    contents: &BTreeSet<Identity>,
) -> Result<Ready<F>, FileError> {
    let behind = |content: &Identity, reason: String| {
        LeftFile::new(OsStr::new(&asset_file_name(content)), reason)
    };
    let nothing = |left: Vec<LeftFile>, held: Held| Ready {
        writing: None,
        pieces: Vec::new(),
        left,
        asked: contents.clone(),
        held,
    };
    if contents.is_empty() {
        return Ok(nothing(Vec::new(), held));
    }
    let source = from.open()?;
    if source.as_ref().is_some_and(|source| to.is_at(source)) {
        let states = to.check(contents, Depth::Quick);
        let missing = contents.iter().zip(states);
        let missing = missing.filter(|(_, state)| *state != AssetCheck::Ok);
        let left = missing.map(|(content, _)| behind(content, "it is not there".to_owned()));
        return Ok(nothing(left.collect(), held));
    }
    let io = || FileError::io_at_owned(from.path());
    let progress = task.progress;
    progress.expect(total_bytes(contents));
    let mut spots: Vec<Spot> = vec![None];
    if let Some(source) = &source {
        let batches = quarantine::batch_names(source).map_err(io())?;
        spots.extend(batches.into_iter().map(Some));
    }
    let mut found = Vec::new();
    for content in contents {
        found.push(match &source {
            Some(source) => candidates(source, &spots, content).map_err(io())?,
            None => Err(format!("{} is not there", from.path().display())),
        });
    }
    if !to.exists()? && found.iter().all(Result::is_err) {
        let left = contents.iter().zip(found);
        let left = left.filter_map(|(content, found)| Some(behind(content, found.err()?)));
        return Ok(nothing(left.collect(), held));
    }
    let (mut left, mut pieces) = (Vec::new(), Vec::new());
    let mut writing = Writing::begin(task, to, &mut held)?;
    for (content, found) in contents.iter().zip(found) {
        let part = progress.part(content.bytes());
        let there = writing.examine(content, &part);
        let (there, found) = match (there, found) {
            (Err(FileError::Io { path, source }), Err(reason)) if !is_exhausted(&source) => {
                // もとにもなく、行き先のものも読めない。やめると言われたのでなければ、ないのと同じ。
                part.check().map_err(FileError::io_at_owned(path))?;
                left.push(behind(content, reason));
                continue;
            }
            // もとになくても、行き先にあれば足りている。
            (Ok(there @ There::Same(_)), Err(_)) => (there, Vec::new()),
            (Ok(_), Err(reason)) => {
                left.push(behind(content, reason));
                continue;
            }
            (there, found) => (there?, found.unwrap_or_default()),
        };
        let mut sealed = None;
        if !matches!(there, There::Same(_)) {
            for spot in found {
                let Some(source) = &source else { break };
                let Some(file) = open_at(source, spot, content).map_err(io())? else {
                    continue;
                };
                let input = Input {
                    head: &[],
                    limit: u64::MAX,
                    file,
                    length: content.bytes(),
                    part: &part,
                };
                match writing.copy(input)? {
                    Some((copied, it)) if it == *content => {
                        sealed = Some(copied);
                        break;
                    }
                    Some((copied, _)) => writing.discard(&copied),
                    None => {}
                }
            }
        }
        // 違う中身があるなら、写せたかどうかによらず断る。
        let piece = writing.piece(*content, sealed, there, Wrong::Refuse)?;
        if piece.sealed.is_none() && piece.there == There::Nothing {
            left.push(behind(content, "its content was changed".to_owned()));
        } else {
            pieces.push(piece);
        }
    }
    Ok(Ready {
        writing: Some(writing),
        pieces,
        left,
        asked: contents.clone(),
        held,
    })
}

/// 名前が、中身から決まる形 (`<小文字の 16 進 64 桁>.wav`) か。
fn is_asset_name(name: &OsStr) -> bool {
    let hex = name.to_str().and_then(|name| name.strip_suffix(".wav"));
    hex.is_some_and(|hex| Identity::from_parts(0, hex).is_ok())
}

/// アセットのフォルダに aoto が置く、音声ではないもの。
fn is_furniture(name: &OsStr) -> bool {
    [LOCK_FILE, ".import.aoto-note", KEPT, ".DS_Store"]
        .iter()
        .any(|own| name == *own)
        || is_temporary_of(name, OsStr::new(IMPORT))
        || quarantine::is_batch_name(name)
}

/// `dir` にあって、名前が `keep` にないもの。隔離してよいもの (名前と中身が合うアセット) と、触らずに残すものに分ける。
/// 中身を読むのは、合わせて `limit` バイトを超えるまで (残りは、次のときに)。
fn survey(
    files: &(impl Files + ?Sized),
    dir: &Dir,
    keep: &BTreeSet<String>,
    limit: u64,
    progress: &Progress,
) -> std::io::Result<(Vec<Verified>, Vec<LeftFile>)> {
    let mut names = dir.names()?;
    names.retain(|name| {
        !is_furniture(name) && !name.to_str().is_some_and(|name| keep.contains(name))
    });
    names.sort();
    let (mut unused, mut left, mut read) = (Vec::new(), Vec::new(), 0_u64);
    for name in names {
        if read >= limit {
            break;
        }
        let part = progress.part(length_of(dir, &name));
        match identify_by_name(files, dir, &name, &part)? {
            Ok(found) => {
                read = read.saturating_add(found.entry.content.bytes());
                unused.push(found);
            }
            Err(reason) => left.push(LeftFile::new(&name, reason)),
        }
    }
    Ok((unused, left))
}

/// 進み具合の合計に数える、`name` の長さ。アセットの名前でないものは、読まない。
pub(crate) fn length_of(dir: &Dir, name: &OsStr) -> u64 {
    match dir.length_of(name) {
        Ok(Some((true, bytes))) if is_asset_name(name) && bytes <= MAX_ASSET_BYTES => bytes,
        _ => 0,
    }
}

/// `dir` の、`keep` にないものを確かめるときに読む長さの合計。
fn to_survey(dir: &Dir, keep: &BTreeSet<String>) -> std::io::Result<u64> {
    let names = dir.names()?;
    let names = names
        .iter()
        .filter(|name| !name.to_str().is_some_and(|name| keep.contains(name)));
    let lengths = names.map(|name| length_of(dir, name));
    Ok(lengths.fold(0, u64::saturating_add))
}

fn names_of(contents: &BTreeSet<Identity>) -> BTreeSet<String> {
    contents.iter().map(asset_file_name).collect()
}

/// どこからも使われていないファイルを、中身まで読んで確かめた結果。フォルダがなければ、何もない。
///
/// 何が使われているかは、準備のあとで増えうる。だから、答えるとき ([`Survey::list`]) も、移すとき ([`Survey::purge`]) も、
/// そのとき使われているものを数え直して除く。
#[must_use]
pub struct Survey<F: Files> {
    found: Option<Surveyed<F>>,
}

struct Surveyed<F: Files> {
    dir: Dir,
    unused: Vec<Verified>,
    left: Vec<LeftFile>,
    /// 片付ける用意: 書く権利と、期限の来た隔離のうち、中身を確かめたもの。並べるだけなら `None`。
    purging: Option<(Writing<F>, Expired)>,
}

/// `folder` にあって、`keep` のほかのファイルを確かめる。`purging` なら、書く権利を取り、期限の来た隔離も確かめる。
///
/// # Errors
///
/// フォルダを読めないとき、排他を取れないとき、やめると言われたとき。
pub fn prepare_survey<F: Files + Clone>(
    task: Task<'_, F>,
    folder: &AssetFolder,
    keep: &BTreeSet<Identity>,
    purging: bool,
) -> Result<Survey<F>, FileError> {
    let Some(dir) = folder.open()? else {
        return Ok(Survey { found: None });
    };
    let io = || FileError::io_at_owned(folder.path());
    let (files, progress) = (task.files.clone(), task.progress);
    let writing = if purging {
        Some(Writing::on(task, folder.open_or_make(&files)?)?)
    } else {
        None
    };
    let names = names_of(keep);
    let mut total = to_survey(&dir, &names).map_err(io())?;
    if purging {
        let expiring = quarantine::overdue_bytes(&files, &dir, keep, progress).map_err(io())?;
        total = total.saturating_add(expiring);
    }
    progress.expect(total);
    let (unused, left) = survey(&files, &dir, &names, u64::MAX, progress).map_err(io())?;
    let expired = if purging {
        quarantine::check_overdue(&files, &dir, keep, progress).map_err(io())?
    } else {
        Expired::default()
    };
    Ok(Survey {
        found: Some(Surveyed {
            dir,
            unused,
            left,
            purging: writing.map(|writing| (writing, expired)),
        }),
    })
}

/// 片付けてよいかを、短く確かめる: ほかの誰も `folder` を押さえておらず、プロジェクトの使うものがそろっているか。
/// 確定 ([`Survey::purge`]) も、同じことを確かめる。ここで断るのは、長い準備のあとで断らないため。
///
/// # Errors
///
/// [`AssetError::NotPurged`]。
pub fn may_purge(
    folder: &AssetFolder,
    held: &mut Held,
    references: &References,
) -> Result<(), FileError> {
    if folder.exists()? {
        drop(held.exclusively(folder)?);
    }
    needs(folder, &references.needed)
}

impl<F: Files> Survey<F> {
    /// `keep` に入っていないファイルの一覧。何も変えない。中身は読まない。
    ///
    /// # Errors
    ///
    /// 確かめたのが `folder` でないとき、フォルダを読めないとき。
    pub fn list(
        self,
        folder: &AssetFolder,
        keep: &BTreeSet<Identity>,
    ) -> Result<Unused, FileError> {
        let Some(found) = self.found else {
            return Ok(Unused::default());
        };
        belongs(folder, &found.dir)?;
        let unused = found.unused.iter().map(|found| &found.entry);
        let unused = unused.filter(|entry| !keep.contains(&entry.content));
        Ok(Unused {
            files: unused.map(UnusedFile::from).collect(),
            left: found.left,
            quarantine: quarantine::listed(&found.dir)
                .map_err(FileError::io_at_owned(folder.path()))?,
            ..Unused::default()
        })
    }

    /// 使われていないファイルを隔離し、隔離の期限が来たものを消す。中身は読まない: 準備で確かめたときのままだと、
    /// 見た目で確かめたものだけ。
    ///
    /// `held` は、いまの文書がフォルダを押さえているもの。`references` は、フォルダを独り占めしたあとに 1 度呼ばれ、
    /// いま使われているものを数える。
    ///
    /// # Errors
    ///
    /// 確かめたのが `folder` でないとき。何が使われているかを言い切れないとき ([`AssetError::NotPurged`]: ほかの aoto が
    /// 開いている、排他できない、プロジェクトの使うものがない) と、`references` が失敗したとき。書き付けを置けないとき。
    /// どの場合も、何も移していないし、消していない。
    pub fn purge<E: From<FileError>>(
        self,
        folder: &AssetFolder,
        held: &mut Held,
        references: impl FnOnce() -> Result<References, E>,
    ) -> Result<Unused, E> {
        let Some(found) = self.found else {
            // 片付けるものはなくても、断る理由があれば言う。
            needs(folder, &references()?.needed)?;
            return Ok(Unused::default());
        };
        belongs(folder, &found.dir)?;
        let _exclusive = held.exclusively(folder).map_err(FileError::from)?;
        let References { keep, needed } = references()?;
        needs(folder, &needed)?;
        let Some((writing, expired)) = found.purging else {
            return Err(FileError::from(AssetError::not_purged("it was only listed")).into());
        };
        let (files, dir, mut left) = (&writing.files, writing.dir(), found.left);
        let mut unused = Vec::new();
        for verified in found.unused {
            if keep.contains(&verified.entry.content) {
                continue;
            }
            let name = OsStr::new(&verified.entry.name);
            match dir.look(name) {
                Ok(Look::File(now)) if now == verified.stamp => unused.push(verified),
                _ => left.push(LeftFile::new(name, "it changed after it was checked")),
            }
        }
        let mut done = Unused::default();
        if !unused.is_empty() {
            let admitted = quarantine::admit(files, dir, &unused, "nothing used it")
                .map_err(FileError::io_at_owned(folder.path()))?;
            left.extend(admitted.left);
            done.moved_to = (!admitted.moved.is_empty()).then_some(admitted.folder);
            done.files = admitted.moved;
        }
        done.left = left;
        // 移したあとは、読めなくても失敗にしない (移したことを、答えから落とさない)。
        done.removed = quarantine::expire(files, dir, &keep, &expired).unwrap_or_default();
        done.quarantine = quarantine::listed(dir).unwrap_or_default();
        Ok(done)
    }
}

/// プロジェクトの使うものが、すべてあるか。
fn needs(folder: &AssetFolder, needed: &BTreeSet<Identity>) -> Result<(), FileError> {
    // 開けない (開けるファイルの数が尽きたときも) のを、「ない」と言わない。
    folder.exists()?;
    let states = folder.check(needed, Depth::Quick);
    let missing = states
        .iter()
        .filter(|state| **state != AssetCheck::Ok)
        .count();
    if missing == 0 {
        return Ok(());
    }
    Err(AssetError::not_purged(format!(
        "{missing} of the audio files that the project uses are missing or changed in {}, \
         so it may be the folder of another project. Bring them back first (`aoto --live show` says how)",
        folder.path().display()
    ))
    .into())
}

/// 隔離から戻すばかりになったアセット。確定せずに手放せば、何も動かない。
#[must_use]
pub struct Restorable<F: Files> {
    writing: Option<(Writing<F>, Vec<quarantine::Returning>)>,
    _held: Held,
}

/// 隔離にあるアセットを、もとの場所に戻す準備をする。`only` があれば、その名前の隔離のフォルダだけ。
/// `held` は、`folder` を押さえておくもの。
///
/// # Errors
///
/// フォルダを読めないとき、排他を取れないとき、`only` の名前のフォルダがないとき ([`AssetError::NoQuarantine`])、
/// やめると言われたとき。
pub fn prepare_restore<F: Files>(
    task: Task<'_, F>,
    folder: &AssetFolder,
    mut held: Held,
    only: Option<&str>,
) -> Result<Restorable<F>, FileError> {
    let missing = || AssetError::NoQuarantine {
        folder: only.unwrap_or_default().to_owned(),
    };
    if !folder.exists()? {
        return match only {
            None => Ok(Restorable {
                writing: None,
                _held: held,
            }),
            Some(_) => Err(missing().into()),
        };
    }
    let progress = task.progress;
    let writing = Writing::begin(task, folder, &mut held)?;
    let found = quarantine::to_return(&writing.files, writing.dir(), only, progress)
        .map_err(FileError::io_at_owned(folder.path()))?
        .ok_or_else(missing)?;
    Ok(Restorable {
        writing: Some((writing, found)),
        _held: held,
    })
}

impl<F: Files> Restorable<F> {
    /// もとの場所に戻す。返すのは、戻したものと、戻せなかったもの。中身は読まない。
    ///
    /// # Errors
    ///
    /// 確かめたのが `folder` でないとき、フォルダを書き出せないとき。
    pub fn commit(
        self,
        folder: &AssetFolder,
    ) -> Result<(Vec<UnusedFile>, Vec<LeftFile>), FileError> {
        let Some((writing, found)) = self.writing else {
            return Ok(Default::default());
        };
        belongs(folder, writing.dir())?;
        quarantine::put_back(&writing.files, writing.dir(), found)
            .map_err(FileError::io_at_owned(folder.path()))
    }
}

/// [`KEPT`] の中身。
#[derive(serde::Serialize, serde::Deserialize)]
struct Kept {
    why: String,
    files: BTreeSet<String>,
}

/// まだ保存していなかった文書のフォルダ `folder` に、行き先に写せなかったもの `left` を残すと書き付ける。
/// 書き付けのあるものは、[`retire`] も隔離しない。
///
/// # Errors
///
/// 書けないとき。
pub fn keep_behind(
    files: &(impl Files + ?Sized),
    folder: &AssetFolder,
    left: &[LeftFile],
) -> Result<(), FileError> {
    let Some(dir) = folder.open()? else {
        return Ok(());
    };
    let io = || FileError::io_at_owned(folder.path());
    let kept = Kept {
        why: "these files could not be copied to where the project was saved".to_owned(),
        files: left.iter().map(|left| left.name.clone()).collect(),
    };
    let text = serde_json::to_vec_pretty(&kept).map_err(FileError::Encode)?;
    let mut file = match files.create(&dir, OsStr::new(KEPT), 0o600) {
        // 前に書き付けたものが残っている。片付けないことに変わりはない。
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => return Ok(()),
        file => file.map_err(io())?,
    };
    files.write(&mut file, &text).map_err(io())?;
    files.sync(&file).map_err(io())?;
    files.sync_dir(&dir).map_err(io())
}

/// もう誰の作業でもない (記録のない) 文書のフォルダを片付ける: 残っているアセットを隔離し、期限の来たものを消し、
/// 何もなくなったフォルダを外す。中身を読むのは、合わせて `limit` バイトを超えるまで (残りは、次の起動で)。
/// `keep` は、期限が来ても消さないもの。`None` なら、何も消さない (何が使われているか分からない)。
///
/// # Errors
///
/// フォルダを読めないとき、書き付けを置けないとき。
pub fn retire(
    files: &(impl Files + ?Sized),
    folder: &AssetFolder,
    keep: Option<&BTreeSet<Identity>>,
    limit: u64,
) -> Result<(), FileError> {
    let io = || FileError::io_at_owned(folder.path());
    let Some(dir) = folder.open()? else {
        return Ok(());
    };
    let kept = match dir.find(OsStr::new(KEPT), None).map_err(io())? {
        Found::Missing => BTreeSet::new(),
        Found::File(file, _) => {
            let kept = serde_json::from_reader::<_, Kept>(BufReader::new(file));
            // 読めない書き付けは、何を残すのかが分からない。何もしない。
            let Ok(kept) = kept else { return Ok(()) };
            kept.files
        }
        Found::Other(_) => return Ok(()),
    };
    let progress = Progress::default();
    let (unused, _) = survey(files, &dir, &kept, limit, &progress).map_err(io())?;
    if !unused.is_empty() {
        let why = "the unsaved project it was imported into was saved elsewhere or thrown away";
        quarantine::admit(files, &dir, &unused, why).map_err(io())?;
    }
    if let Some(keep) = keep {
        let expired = quarantine::check_overdue(files, &dir, keep, &progress).map_err(io())?;
        quarantine::expire(files, &dir, keep, &expired).map_err(io())?;
    }
    removal::emptied_folder(&folder.parent, &folder.name, &dir).map_err(io())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::identity::Identify as _;

    #[test]
    fn the_same_content_is_read_once_however_many_references_it_has() {
        let (a, b) = (Identity::of(b"a"), Identity::of(b"b"));
        let mut read = Vec::new();
        let states = once_each([&a, &b, &a, &a, &b], |content| {
            read.push(*content);
            if *content == a {
                AssetCheck::Ok
            } else {
                AssetCheck::Changed
            }
        });
        let (ok, changed) = (AssetCheck::Ok, AssetCheck::Changed);
        assert_eq!(states, [ok, changed, ok, ok, changed]);
        assert_eq!(read, [a, b]);
    }

    /// 排他できないファイルシステムでは、ほかの誰かが使っていても分からない。独り占めできたことにしない。
    #[test]
    fn a_folder_that_cannot_be_locked_is_never_taken_for_free() {
        assert_eq!(why_not_alone(Ok(Taken::Yes)), None);
        let busy = why_not_alone(Ok(Taken::Busy)).expect("a reason");
        assert!(busy.contains("another aoto"), "{busy}");
        let unsupported = why_not_alone(Err(std::io::ErrorKind::Unsupported.into()));
        let unsupported = unsupported.expect("a reason");
        assert!(unsupported.contains("cannot lock"), "{unsupported}");
    }

    /// 取り込みが最後に見比べるのは、しるしと比べたときの見た目。比べたすぐあとに書き換えられても、気づく。
    #[test]
    fn what_was_compared_is_what_the_copy_is_checked_against() {
        let dir = std::env::temp_dir().join(format!("aoto-seen-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("dir");
        let path = dir.join("a.wav");
        let wav = |frames: u8| {
            let mut wav = b"RIFF\x24\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x80\xbb\0\0\0\x77\x01\0\x02\0\x10\0data\0\0\0\0".to_vec();
            wav[4] += frames * 2;
            wav[40] = frames * 2;
            wav.resize(wav.len() + usize::from(frames) * 2, 7);
            wav
        };
        std::fs::write(&path, wav(48)).expect("write");
        let file = File::open(&path).expect("open");
        let compared = file.metadata().expect("look");
        std::fs::write(&path, wav(96)).expect("rewrite");
        let untouched = Original::of_file(&Progress::default(), file, compared, &path)
            .is_ok_and(|it| it.is_untouched().expect("look"));
        std::fs::remove_dir_all(&dir).expect("remove");
        assert!(!untouched, "書き換えられたあとの見た目を、もとにした");
    }
}
