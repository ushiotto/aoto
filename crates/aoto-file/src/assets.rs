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

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::{OsStr, OsString};
use std::fs::{File, Metadata};
use std::io::BufReader;
use std::path::{Path, PathBuf};
use std::time::Duration;

use aoto_audiofile::{Encoding, WavReader};
use aoto_core::{asset_file_name, AssetSource, Identity, MAX_ASSET_BYTES, MAX_ASSET_NAME_BYTES};

use crate::dir::{ours_alone, Dir, Found, Taken};
use crate::identity::{exactly, read_some, Hashing, Stamp};
use crate::progress::{Metered, Part, Progress};
use crate::quarantine::{self, Entry, Quarantined};
use crate::removal::{self, Expired};
use crate::save::{
    create_temporary, is_temporary_of, lock, Disk, Files, Notes, Place, Replace, WriteLock,
};
use crate::FileError;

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
    /// チャンネル数・レート・長さが範囲の外。
    #[error("{}: {problem}", path.display())]
    OutOfRange { path: PathBuf, problem: String },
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

/// 名前と中身の合わないファイルをよけるとき、いくつまで名前を試すか。
const ASIDE_ATTEMPTS: u32 = 1024;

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
    fn open(&self) -> Result<Option<Dir>, FileError> {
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
    fn open_or_make(&self, files: &(impl Files + ?Sized)) -> Result<Dir, FileError> {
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
        let batches = self.open().ok().flatten();
        let batches = batches.and_then(|dir| quarantine::batches(&dir).ok());
        let whole = Some((true, content.bytes()));
        let mut batches = batches.iter().flatten();
        batches.any(|batch| matches!(batch.dir.length_of(&name), Ok(found) if found == whole))
    }

    /// `contents` の状態を、同じ順で返す。フォルダは 1 度だけ開き、同じ中身は 1 度だけ読む。
    #[must_use]
    pub fn check<'a>(
        &self,
        contents: impl IntoIterator<Item = &'a Identity>,
        depth: Depth,
    ) -> Vec<AssetCheck> {
        self.checked(&Disk, contents, depth, &Progress::default())
    }

    /// `contents` の中身を、すべて読んで確かめる ([`Depth::Full`])。長くかかるので、`progress` を進めながら。
    #[must_use]
    pub fn verify(
        &self,
        files: &(impl Files + ?Sized),
        contents: &BTreeSet<Identity>,
        progress: &Progress,
    ) -> BTreeMap<Identity, AssetCheck> {
        progress.expect(total_bytes(contents));
        let checks = self.checked(files, contents, Depth::Full, progress);
        contents.iter().copied().zip(checks).collect()
    }

    fn checked<'a>(
        &self,
        files: &(impl Files + ?Sized),
        contents: impl IntoIterator<Item = &'a Identity>,
        depth: Depth,
        progress: &Progress,
    ) -> Vec<AssetCheck> {
        let dir = self.open();
        let one = |content: &Identity| {
            let part = progress.part(content.bytes());
            match &dir {
                Ok(Some(dir)) => {
                    check_one(files, dir, content, depth, &part).unwrap_or(AssetCheck::Unreadable)
                }
                Ok(None) => AssetCheck::Missing,
                Err(_) => AssetCheck::Unreadable,
            }
        };
        once_each(contents, one)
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
pub(crate) fn identify_by_name(
    files: &(impl Files + ?Sized),
    dir: &Dir,
    name: &OsStr,
    part: &Part<'_>,
) -> Result<(Identity, Stamp), String> {
    let (file, found) = match dir.find(name, None).map_err(|error| error.to_string())? {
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
    if name == OsStr::new(&asset_file_name(&content)) {
        Ok((content, Stamp::of(&found)))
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
#[derive(PartialEq, Eq)]
struct Facts {
    channels: u16,
    sample_rate: u32,
    frames: u64,
}

/// ヘッダーを読む。読む量は、ファイルの大きさによらず上限つき ([`WavReader::new`])。
fn inspect(file: &File, path: &Path) -> Result<Facts, FileError> {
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

/// 取り込むファイル。開いて、ヘッダーと大きさを確かめてある。
struct Original {
    file: File,
    path: PathBuf,
    found: Metadata,
    facts: Facts,
}

impl Original {
    fn open(path: &Path) -> Result<Self, FileError> {
        let io = || FileError::io(path);
        let file = crate::dir::open_to_read(path).map_err(io())?;
        let found = file.metadata().map_err(io())?;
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
        let facts = inspect(&file, path)?;
        let original = Self {
            file,
            path: path.to_owned(),
            found,
            facts,
        };
        // 指紋はまだないので、長さだけを入れて、範囲を確かめる。
        original.source(Identity::from_digest(original.found.len(), [0; 32]))?;
        Ok(original)
    }

    fn source(&self, content: Identity) -> Result<AssetSource, FileError> {
        let source = AssetSource {
            name: display_name(&self.path),
            content,
            channels: self.facts.channels,
            sample_rate: self.facts.sample_rate,
            frames: self.facts.frames,
        };
        let out_of_range = |error: aoto_core::CommandError| AssetError::OutOfRange {
            path: self.path.clone(),
            problem: error.to_string(),
        };
        source.check().map_err(out_of_range)?;
        Ok(source)
    }

    fn changed(&self) -> FileError {
        AssetError::SourceChanged {
            path: self.path.clone(),
        }
        .into()
    }

    /// 開いてから、書き換えられていないか (大きさ・更新時刻・状態の変更時刻)。
    fn is_untouched(&self) -> std::io::Result<bool> {
        Ok(Stamp::of(&self.file.metadata()?) == Stamp::of(&self.found))
    }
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
    fn patiently<T>(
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
    /// 作って、まだ名前を付けていない書きかけ。
    temporaries: BTreeSet<OsString>,
    /// 作った書きかけの数。
    made: u32,
    lock: WriteLock,
}

/// 写すもとと、その長さ。`shown` は、読めなかったときに言う場所。
struct Input<'a> {
    file: File,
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
        WriteLock::sweep_with(&lock, &place, |found| {
            // 大きさは前もって分からないので、進み具合には数えない。やめると言われたら、書き留めを残して止まる。
            let part = progress.part(0);
            let mut entries = Vec::new();
            for (name, file) in found {
                let length = file.metadata()?.len();
                let content = exactly(Metered::new(&files, file, &part), length)?;
                let changed = || std::io::Error::other("it changed while it was being read");
                entries.push(Entry {
                    name: name.to_string_lossy().into_owned(),
                    content: content.ok_or_else(changed)?,
                });
            }
            quarantine::admit(&files, place.dir(), &entries, INTERRUPTED).map(drop)
        })?;
        Ok(Self {
            files,
            place,
            notes: Notes::default(),
            temporaries: BTreeSet::new(),
            made: 0,
            lock,
        })
    }

    fn dir(&self) -> &Dir {
        self.place.dir()
    }

    /// `input` を、書きかけに写す。確かめておいた長さを超えたら、終わりまで読まずにやめる (`Ok(None)`):
    /// 書き足され続けているファイル (録音中のものなど) を、追いかけない。
    fn copy(&mut self, input: Input<'_>) -> Result<Option<(OsString, Identity)>, FileError> {
        let (temporary, mut output) = create_temporary(&self.files, &self.place, 0o666, self.made)?;
        self.made = self.made.saturating_add(1);
        self.temporaries.insert(temporary.clone());
        let copied = (|| {
            WriteLock::note(
                &self.lock,
                &self.place,
                &mut self.notes,
                &temporary,
                &output,
            )?;
            let mut hashing = Hashing::default();
            let mut buffer = vec![0_u8; 256 * 1024];
            let mut reader = Metered::new(&self.files, input.file, input.part);
            while let Some(read) = read_some(&mut reader, &mut buffer)? {
                hashing.update(read);
                if hashing.bytes() > input.length {
                    return Ok(None);
                }
                self.files.write(&mut output, read)?;
            }
            input.part.check()?;
            self.files.sync(&output)?;
            Ok(Some(hashing.finish()))
        })();
        match copied {
            Ok(Some(content)) => Ok(Some((temporary, content))),
            Ok(None) => {
                self.discard(&temporary);
                Ok(None)
            }
            Err(error) => {
                self.discard(&temporary);
                Err(FileError::io(self.dir().path())(error))
            }
        }
    }

    /// もとのファイルを写し、写したものが、確かめたとおりのものかを見る。
    fn copy_original(
        &mut self,
        original: &Original,
        part: &Part<'_>,
    ) -> Result<(OsString, Identity), FileError> {
        use std::io::Seek as _;
        let io = || FileError::io(&original.path);
        let mut file = original.file.try_clone().map_err(io())?;
        file.rewind().map_err(io())?;
        let length = original.found.len();
        let copied = self.copy(Input { file, length, part })?;
        let (temporary, content) = copied.ok_or_else(|| original.changed())?;
        let shown = self.dir().shown(&temporary);
        let found = self.dir().find(&temporary, None);
        let Found::File(file, _) = found.map_err(FileError::io(&shown))? else {
            return Err(original.changed());
        };
        let same = content.bytes() == length
            && original.is_untouched().map_err(io())?
            && inspect(&file, &shown).is_ok_and(|facts| facts == original.facts);
        if same {
            Ok((temporary, content))
        } else {
            Err(original.changed())
        }
    }

    /// 書きかけを捨てる。消せなければ、書き留めを残す (次の書き手が片付ける)。
    fn discard(&mut self, temporary: &OsStr) {
        if removal::own_temporary(&self.files, self.place.dir(), temporary).is_ok() {
            self.temporaries.remove(temporary);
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

    /// `content` の書きかけ `temporary` を、名前を付けるばかりにする。
    fn piece(
        &self,
        content: Identity,
        temporary: Option<OsString>,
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
                temporary,
                there,
            }),
        }
    }

    /// 中身の名前にあるものが、準備で確かめたときのままか。中身は読まない (名前と見た目だけ)。
    fn recheck(&self, piece: &Piece) -> Result<Act, FileError> {
        let name = OsString::from(asset_file_name(&piece.content));
        let shown = self.dir().shown(&name);
        let now = self.dir().find(&name, None);
        let now = match now.map_err(FileError::io(&shown))? {
            Found::Missing => None,
            Found::File(_, found) => Some(Some(Stamp::of(&found))),
            Found::Other("a folder") => return Err(changed(shown)),
            Found::Other(_) => Some(None),
        };
        match (now, piece.there, &piece.temporary) {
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
        let Some(temporary) = &piece.temporary else {
            return Ok(());
        };
        if act == Act::Use {
            self.discard(temporary);
            return Ok(());
        }
        if act == Act::SetAsideAndPlace {
            self.set_aside(&name).map_err(io())?;
        }
        let dir = self.place.dir();
        let renamed = self.files.rename(dir, temporary, &name, Replace::Never);
        renamed.map_err(io())?;
        self.temporaries.remove(temporary);
        Ok(())
    }

    /// 名前と中身の合わないファイルを、`<名前>.aside-<番号>` によける。誰かのものかもしれないので、消さない。
    fn set_aside(&self, name: &OsStr) -> std::io::Result<()> {
        let dir = self.dir();
        for attempt in 0..ASIDE_ATTEMPTS {
            let mut aside = name.to_owned();
            aside.push(format!(".aside-{attempt}"));
            match self.files.rename(dir, name, &aside, Replace::Never) {
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
                done => return done,
            }
        }
        Err(std::io::ErrorKind::AlreadyExists.into())
    }
}

impl<F: Files> Drop for Writing<F> {
    fn drop(&mut self) {
        for temporary in std::mem::take(&mut self.temporaries) {
            if removal::own_temporary(&self.files, self.place.dir(), &temporary).is_err() {
                self.temporaries.insert(temporary);
            }
        }
        if self.temporaries.is_empty() {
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
    /// 書きかけの名前。もうあるものを使うなら `None`。
    temporary: Option<OsString>,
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
    _held: Held,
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
    /// (付けたものは、どこからも使われていない完全なファイルとして残りうる)。
    pub fn commit(mut self, folder: &AssetFolder) -> Result<Vec<LeftFile>, FileError> {
        let Some(writing) = &mut self.writing else {
            return Ok(self.left);
        };
        belongs(folder, writing.dir())?;
        let acts = self.pieces.iter().map(|piece| writing.recheck(piece));
        let acts = acts.collect::<Result<Vec<Act>, FileError>>()?;
        for (piece, act) in self.pieces.iter().zip(acts) {
            writing.place(piece, act)?;
        }
        if self.pieces.iter().any(|piece| piece.temporary.is_some()) {
            let synced = writing.files.sync_dir(writing.place.dir());
            synced.map_err(FileError::io(writing.place.dir().path()))?;
        }
        Ok(self.left)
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
/// `held` は、`folder` を押さえておくもの (写し始める前から、確定するか手放すまで)。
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
) -> Result<(AssetSource, Ready<F>), FileError> {
    let original = Original::open(path)?;
    let (content, ready) = copied(task, folder, held, &original, |_| Ok(Wrong::Refuse))?;
    Ok((original.source(content)?, ready))
}

/// `original` を `folder` に写し、名前を付けるばかりにする。`accept` は、写した中身を受け付けるかを決める。
fn copied<F: Files>(
    task: Task<'_, F>,
    folder: &AssetFolder,
    mut held: Held,
    original: &Original,
    accept: impl FnOnce(&Identity) -> Result<Wrong, FileError>,
) -> Result<(Identity, Ready<F>), FileError> {
    let progress = task.progress;
    progress.expect(original.found.len());
    let mut writing = Writing::begin(task, folder, &mut held)?;
    let part = progress.part(original.found.len());
    let (temporary, content) = writing.copy_original(original, &part)?;
    let wrong = accept(&content)?;
    let there = writing.examine(&content, &part)?;
    let piece = writing.piece(content, Some(temporary), there, wrong)?;
    let ready = Ready {
        writing: Some(writing),
        pieces: vec![piece],
        left: Vec::new(),
        asked: BTreeSet::from([content]),
        _held: held,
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
    let original = Original::open(path)?;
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

/// `dir` と、その隔離の中にある、`content` の名前と長さのファイル。1 つもなければ、`Err` に理由。
/// 中身が合っているかは、写しながら確かめる。
fn candidates(dir: &Dir, content: &Identity) -> Result<Vec<File>, String> {
    let name = OsString::from(asset_file_name(content));
    let batches = quarantine::batches(dir).unwrap_or_default();
    let mut reason = "it is not there".to_owned();
    let mut found = Vec::new();
    for dir in std::iter::once(dir).chain(batches.iter().map(|batch| &batch.dir)) {
        match dir.find(&name, None) {
            Ok(Found::File(file, it)) if it.len() == content.bytes() => found.push(file),
            Ok(Found::File(..)) => "its content was changed".clone_into(&mut reason),
            Ok(Found::Missing) => {}
            Ok(Found::Other(what)) => reason = format!("there is {what} in its place"),
            Err(error) => reason = format!("it cannot be read: {error}"),
        }
    }
    if found.is_empty() {
        Err(reason)
    } else {
        Ok(found)
    }
}

/// `contents` を `from` (か、その隔離) から `to` に写す準備をする。保存先が変わるとき、プロジェクトファイルを書く前に呼ぶ。
/// `held` は、`to` を押さえておくもの。
///
/// 確定が返すのは、**写せなかったもの**。返さなかったものは、どれも、名前どおりの中身で `to` にある
/// (写しながら指紋を取ったか、もとからあったものを読んで確かめた)。ない・書き換えられているものは写さないが、保存は止めない。
/// 中身の名前に**違う中身**があれば、置き換えずに断る
/// (プロジェクトファイルを置き換えてよいと言われていても、それはアセットへの同意ではない)。
///
/// # Errors
///
/// 書けないとき、行き先の名前に違う中身があるとき ([`FileError::Foreign`])、やめると言われたとき。
/// 写し終えていたものも、行き先に残らない。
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
        _held: held,
    };
    let Some(source) = from.open()?.filter(|_| !contents.is_empty()) else {
        let missing = |content| behind(content, format!("{} is not there", from.path().display()));
        return Ok(nothing(contents.iter().map(missing).collect(), held));
    };
    if to.is_at(&source) {
        let states = to.check(contents, Depth::Quick);
        let missing = contents.iter().zip(states);
        let missing = missing.filter(|(_, state)| *state != AssetCheck::Ok);
        let left = missing.map(|(content, _)| behind(content, "it is not there".to_owned()));
        return Ok(nothing(left.collect(), held));
    }
    let progress = task.progress;
    progress.expect(total_bytes(contents));
    let (mut left, mut pieces) = (Vec::new(), Vec::new());
    let mut found = Vec::new();
    for content in contents {
        match candidates(&source, content) {
            Ok(files) => found.push((content, files)),
            Err(reason) => {
                // もとになくても、行き先にあれば足りている。
                let part = progress.part(content.bytes());
                let there = to.open()?.map(|dir| {
                    check_one(&task.files, &dir, content, Depth::Full, &part)
                        .unwrap_or(AssetCheck::Unreadable)
                });
                part.check().map_err(FileError::io_at_owned(to.path()))?;
                if there != Some(AssetCheck::Ok) {
                    left.push(behind(content, reason));
                }
            }
        }
    }
    if found.is_empty() {
        return Ok(nothing(left, held));
    }
    let mut writing = Writing::begin(task, to, &mut held)?;
    for (content, files) in found {
        let part = progress.part(content.bytes());
        let there = writing.examine(content, &part)?;
        let mut temporary = None;
        if !matches!(there, There::Same(_)) {
            for file in files {
                let input = Input {
                    file,
                    length: content.bytes(),
                    part: &part,
                };
                match writing.copy(input)? {
                    Some((copied, it)) if it == *content => {
                        temporary = Some(copied);
                        break;
                    }
                    Some((copied, _)) => writing.discard(&copied),
                    None => {}
                }
            }
        }
        // 違う中身があるなら、写せたかどうかによらず断る。
        let piece = writing.piece(*content, temporary, there, Wrong::Refuse)?;
        if piece.temporary.is_none() && piece.there == There::Nothing {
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
        _held: held,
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

/// 中身まで読んで確かめた、使われていないファイル。`stamp` は、そのときの見た目。
struct Verified {
    entry: Entry,
    stamp: Stamp,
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
        let found = identify_by_name(files, dir, &name, &part);
        part.check()?;
        match found {
            Ok((content, stamp)) => {
                read = read.saturating_add(content.bytes());
                let name = asset_file_name(&content);
                let entry = Entry { name, content };
                unused.push(Verified { entry, stamp });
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
    purging: Option<(Writing<F>, Vec<Expired>)>,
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
    let overdue = if purging {
        quarantine::past_their_term(&files, &dir, keep).map_err(io())?
    } else {
        Vec::new()
    };
    let expiring = overdue.iter().map(|(_, entry)| &entry.content);
    let total = to_survey(&dir, &names).map_err(io())?;
    progress.expect(total.saturating_add(total_bytes(expiring)));
    let (unused, left) = survey(&files, &dir, &names, u64::MAX, progress).map_err(io())?;
    let mut expired = Vec::new();
    for (batch, entry) in overdue {
        let part = progress.part(entry.content.bytes());
        let found = Expired::check(&files, &batch, &entry, &part);
        part.check().map_err(io())?;
        // 確かめられないものは、残る (次の片付けが、また見る)。
        expired.extend(found.ok().flatten());
    }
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
        for Verified { entry, stamp } in found.unused {
            if keep.contains(&entry.content) {
                continue;
            }
            let name = OsStr::new(&entry.name);
            match dir.find(name, None) {
                Ok(Found::File(_, now)) if Stamp::of(&now) == stamp => unused.push(entry),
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
        let unused: Vec<Entry> = unused.into_iter().map(|found| found.entry).collect();
        let why = "the unsaved project it was imported into was saved elsewhere or thrown away";
        quarantine::admit(files, &dir, &unused, why).map_err(io())?;
    }
    if let Some(keep) = keep {
        let mut expired = Vec::new();
        for (batch, entry) in quarantine::past_their_term(files, &dir, keep).map_err(io())? {
            let share = progress.part(entry.content.bytes());
            expired.extend(Expired::check(files, &batch, &entry, &share).ok().flatten());
        }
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
}
