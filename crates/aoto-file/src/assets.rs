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
//!    (`.import.aoto-note` に書き留めてあって、i ノードも合うものだけ。[`crate::save()`] と同じ決まり)。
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

mod bringing;
mod copying;
mod going;
mod held;
mod importing;
mod kept;
mod leaving;
mod looking;
mod making;
mod original;
mod ready;
mod unused;
mod writing;

pub use bringing::{prepare_bring, prepare_locate, Located};
pub(crate) use copying::{copy_all_and_judge, Judged};
pub use copying::{prepare_copy, Verdict};
pub use going::{Away, Going};
pub use held::Held;
pub use importing::{
    prepare_import, prepare_import_several, prepare_import_with_hits, prepare_take,
};
pub use kept::{Kept, Seen};
pub use leaving::{forget_behind, keep_behind, retire};
pub use looking::Looking;
pub use making::{prepare_made, Making};
pub(crate) use original::{examine, still_listed, Facts, Original};
pub use ready::{Placed, Ready};
pub use unused::{may_purge, prepare_restore, prepare_survey, Restorable, Survey};

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::{OsStr, OsString};
use std::fs::{File, Metadata};
use std::path::{Path, PathBuf};
use std::time::Duration;

use aoto_core::{asset_file_name, Identity, MAX_ASSET_BYTES};

use crate::dir::{is_exhausted, ours_alone, Dir, Found};
use crate::identity::{exactly, Stamp};
use crate::progress::{Metered, Part, Progress};
use crate::quarantine::{Entry, Quarantined, Verified};
use crate::{FileError, Files, Which};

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
    #[error("{}: the file changed while it was being read. Nothing was imported. Try again", path.display())]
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
pub(crate) const KEPT: &str = "kept.json";

/// 中身の名前 `name` にあった、中身の違うファイルをよける名前。
fn aside(name: &OsStr, attempt: u32) -> OsString {
    let mut aside = name.to_owned();
    aside.push(format!(".aside-{attempt}"));
    aside
}

/// `<name>.assets`: `name` (プロジェクトファイルか、まだ保存していない文書の名前。パスでもよい) の、アセットのフォルダの名前。
/// ディスクは見ない: シンボリックリンクもたどらない。
#[must_use]
pub fn folder_name(name: &OsStr) -> OsString {
    let mut folder = name.to_owned();
    folder.push(".assets");
    folder
}

impl AssetFolder {
    /// プロジェクトファイル `project` のアセットのフォルダ: `<ファイル名>.assets`。
    /// `project` がシンボリックリンクなら、リンクの先の隣 (保存が置き換える場所と同じ)。
    ///
    /// # Errors
    ///
    /// プロジェクトファイルのフォルダを開けないとき。
    pub fn of_project(files: &(impl Files + ?Sized), project: &Path) -> Result<Self, FileError> {
        crate::save::resolve(files, project)?.assets(files)
    }

    /// まだ保存していない文書 `document` のアセットのフォルダ: `parent` (復旧用のフォルダ) の `<document>.assets`。
    ///
    /// # Errors
    ///
    /// `parent` を開けないとき。
    pub fn staging(
        files: &(impl Files + ?Sized),
        parent: &Path,
        document: &str,
    ) -> Result<Self, FileError> {
        let dir = files.open_folder(Which::Exactly(parent));
        let dir = dir.map_err(FileError::io(parent))?;
        Ok(Self::beside(dir, OsStr::new(document)))
    }

    /// `parent` の中の `<name>.assets`。
    pub(crate) fn beside(parent: Dir, name: &OsStr) -> Self {
        let folder = folder_name(name);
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
    pub fn at(files: &(impl Files + ?Sized), path: &Path) -> Result<Self, FileError> {
        let not_a_name = || FileError::NotAFileName {
            path: path.to_owned(),
        };
        let name = path.file_name().ok_or_else(not_a_name)?.to_owned();
        let parent = files.open_folder(Which::At(crate::save::folder(path)));
        let parent = parent.map_err(FileError::io(path))?;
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
    pub fn exists(&self, files: &(impl Files + ?Sized)) -> Result<bool, FileError> {
        self.open(files).map(|dir| dir.is_some())
    }

    /// フォルダを開く。なければ `None`。シンボリックリンクはたどらない (アセットを、プロジェクトの外に置かせない)。
    pub(crate) fn open(&self, files: &(impl Files + ?Sized)) -> Result<Option<Dir>, FileError> {
        match files.open_folder(Which::Inside(&self.parent, &self.name)) {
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
        if let Some(dir) = self.open(files)? {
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
        self.open(files)?.ok_or_else(|| self.not_a_folder())
    }

    /// `contents` の状態を、同じ順で返す。フォルダは 1 度だけ開き、同じ中身は 1 度だけ読む。
    #[must_use]
    pub fn check<'a>(
        &self,
        files: &(impl Files + ?Sized),
        contents: impl IntoIterator<Item = &'a Identity>,
        depth: Depth,
    ) -> Vec<AssetCheck> {
        let dir = self.open(files);
        let progress = Progress::default();
        once_each(contents, |content| {
            let part = progress.part(content.bytes());
            match &dir {
                Ok(Some(dir)) => {
                    check_one(files, dir, content, depth, &part).unwrap_or(AssetCheck::Unreadable)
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
        let dir = self.open(files);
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
    fn is_at(&self, files: &(impl Files + ?Sized), dir: &Dir) -> bool {
        matches!(self.open(files), Ok(Some(now)) if now.is_same(dir))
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
    let same = match files.length_of(dir, &name)? {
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

/// 断ったわけを、1 行に並べたもの。
fn reasons(refused: &[FileError]) -> String {
    let each: Vec<_> = refused.iter().map(ToString::to_string).collect();
    each.join("; ")
}

/// 名前が、中身から決まる形 (`<小文字の 16 進 64 桁>.wav`) か。
fn is_asset_name(name: &OsStr) -> bool {
    let hex = name.to_str().and_then(|name| name.strip_suffix(".wav"));
    hex.is_some_and(|hex| Identity::from_parts(0, hex).is_ok())
}

/// 進み具合の合計に数える、`name` の長さ。アセットの名前でないものは、読まない。
pub(crate) fn length_of(dir: &Dir, name: &OsStr) -> u64 {
    match dir.length_of(name) {
        Ok(Some((true, bytes))) if is_asset_name(name) && bytes <= MAX_ASSET_BYTES => bytes,
        _ => 0,
    }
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
}
