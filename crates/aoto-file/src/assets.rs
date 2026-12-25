//! プロジェクトが使う音声ファイル (アセット) を置くフォルダ。取り込む・持っていく・確かめる・片付ける。
//!
//! # 置く場所と名前
//!
//! `song.aoto` のアセットは、隣の `song.aoto.assets/` に置く ([`AssetFolder::of_project`])。フォルダごと動かせば、一緒に動く。
//! まだ保存していないプロジェクトのものは、復旧用の記録の隣 ([`AssetFolder::staging`]) に置き、最初の保存が持っていく ([`bring`])。
//!
//! 名前は `<SHA-256>.wav`: **中身から決まる**。同じ中身は 1 つのファイルで済み、違う中身が同じ名前になることはない。
//! 名前と中身が合わないファイルがあったら (書き換えられた、別のものが置かれた)、それは上書きも削除もしない。
//!
//! # 取り込みの手順 ([`import`])
//!
//! 1. もとのファイルを開き、ヘッダーと大きさを確かめる。通らなければ、ここで断る (フォルダも作らない)。
//! 2. フォルダを作り (なければ)、その中の `.import.lock` を排他する。止まった書き手の書きかけを片付ける
//!    (`.import.aoto-note` に書き留めてあって、i ノードも合うものだけ。[`crate::save`] と同じ決まり)。
//! 3. 書きかけ (`.import.aoto-tmp-<pid>-<番号>`) に、指紋を計算しながら写し、装置に届くまで書き出す。
//! 4. **写したもの**のヘッダーを、もう 1 度読む。もとのファイルの大きさ・時刻と、ヘッダーが、写す前と同じでなければ断る。
//!    だから、指紋と形式は、フォルダに置いた中身そのもののもので、写しているあいだに変わったファイルの混ぜものにはならない。
//! 5. 中身の名前に rename し (「なければ」)、フォルダを書き出す。同じ中身がもうあれば、書きかけを捨てて、それを使う。
//!
//! 参照をプロジェクトに足すのは、このあと。どこで止まっても、中身の名前にあるのは書き終えたファイルだけで、
//! 残りうるのは、書きかけか、どこからも使われていない完全なファイル ([`unused`] に出る)。
//!
//! # 消さない
//!
//! 要らないと確かめられない音声は、消さない。間違えても、戻せる。
//!
//! - 使われていないファイルは、消さずに隔離する ([`purge`]、[`crate::quarantine`])。消すのは [`crate::removal`] だけ。
//! - 候補は、名前と中身が合うふつうのファイルだけ。ほかのものは残して、理由を言う ([`LeftFile`])。
//! - 何が使われているかは、排他を取ってから、移す直前に数え直す。分からないことが 1 つでもあれば、何も変えずに断る
//!   ([`AssetError::NotPurged`])。
//! - 文書を開いているあいだ、フォルダを共有で押さえる ([`Held`])。片付けは、ほかの誰も押さえていないときだけ進む。

use std::collections::BTreeSet;
use std::ffi::{OsStr, OsString};
use std::fs::{File, Metadata};
use std::io::BufReader;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use aoto_audiofile::{Encoding, WavReader};
use aoto_core::{asset_file_name, AssetSource, Identity, MAX_ASSET_BYTES, MAX_ASSET_NAME_BYTES};

use crate::dir::{ours_alone, Dir, Found, Taken};
use crate::identity::{exactly, read_some, Hashing};
use crate::quarantine::{self, Entry, Quarantined};
use crate::removal;
use crate::save::{create_temporary, is_temporary_of, lock, Files, Place, Replace, WriteLock};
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

/// [`unused`] が並べたもの、または [`purge`] がしたこと。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Unused {
    /// どこからも使われていないファイル。[`purge`] なら、隔離に移したもの。
    pub files: Vec<UnusedFile>,
    /// [`purge`] が移した先の、隔離のフォルダの名前。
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
        let dir = self.open();
        let one = |content: &Identity| match &dir {
            Ok(Some(dir)) => check_one(dir, content, depth).unwrap_or(AssetCheck::Unreadable),
            Ok(None) => AssetCheck::Missing,
            Err(_) => AssetCheck::Unreadable,
        };
        once_each(contents, one)
    }
}

fn check_one(dir: &Dir, content: &Identity, depth: Depth) -> std::io::Result<AssetCheck> {
    let name = OsString::from(asset_file_name(content));
    let same = match dir.length_of(&name)? {
        None => return Ok(AssetCheck::Missing),
        Some(found) if found != (true, content.bytes()) => false,
        Some(_) if depth == Depth::Quick => true,
        Some(_) => match dir.find(&name, None)? {
            Found::File(file, _) => holds_exactly(file, content)?,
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
fn holds_exactly(file: File, content: &Identity) -> std::io::Result<bool> {
    Ok(file.metadata()?.len() == content.bytes()
        && exactly(file, content.bytes())? == Some(*content))
}

/// `dir` の `name` が、名前どおりの中身のアセットなら、その中身。違えば、その理由。
pub(crate) fn identify_by_name(dir: &Dir, name: &OsStr) -> Result<Identity, String> {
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
    let content = exactly(file, found.len()).map_err(|error| error.to_string())?;
    let content = content.ok_or("it changed while it was being read")?;
    if name == OsStr::new(&asset_file_name(&content)) {
        Ok(content)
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
struct Original<'a> {
    file: File,
    path: &'a Path,
    found: Metadata,
    facts: Facts,
}

impl<'a> Original<'a> {
    fn open(path: &'a Path) -> Result<Self, FileError> {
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
            path,
            found,
            facts,
        };
        // 指紋はまだないので、長さだけを入れて、範囲を確かめる。
        original.source(Identity::from_digest(original.found.len(), [0; 32]))?;
        Ok(original)
    }

    fn source(&self, content: Identity) -> Result<AssetSource, FileError> {
        let source = AssetSource {
            name: display_name(self.path),
            content,
            channels: self.facts.channels,
            sample_rate: self.facts.sample_rate,
            frames: self.facts.frames,
        };
        let out_of_range = |error: aoto_core::CommandError| AssetError::OutOfRange {
            path: self.path.to_owned(),
            problem: error.to_string(),
        };
        source.check().map_err(out_of_range)?;
        Ok(source)
    }

    fn changed(&self) -> FileError {
        AssetError::SourceChanged {
            path: self.path.to_owned(),
        }
        .into()
    }

    /// 開いてから、書き換えられていないか (大きさ・更新時刻・状態の変更時刻)。
    fn is_untouched(&self) -> std::io::Result<bool> {
        let stamp = |m: &Metadata| {
            (
                m.len(),
                m.mtime(),
                m.mtime_nsec(),
                m.ctime(),
                m.ctime_nsec(),
            )
        };
        Ok(stamp(&self.file.metadata()?) == stamp(&self.found))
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

/// 開いて排他した、アセットのフォルダ。書くのは、これを持っているあいだだけ。
struct Writing<'a, F: Files + ?Sized> {
    files: &'a F,
    place: Place,
    lock: WriteLock,
}

/// フォルダに写し終えたが、まだ中身の名前を付けていないファイル。
struct Copied {
    temporary: OsString,
    content: Identity,
}

/// 中身の名前に、違う中身のファイルがあったとき。
#[derive(Clone, Copy, PartialEq, Eq)]
enum Wrong {
    /// 触らずに断る。
    Refuse,
    /// 別の名前によける (消さない)。
    SetAside,
}

impl<'a, F: Files + ?Sized> Writing<'a, F> {
    /// フォルダを押さえて (`held`)、書く権利を取る。止まった書き手の書きかけは、消さずに隔離する
    /// (音声の続きかもしれない)。
    fn begin(
        files: &'a F,
        wait: Duration,
        folder: &AssetFolder,
        held: &mut Held,
    ) -> Result<Self, FileError> {
        let dir = folder.open_or_make(files)?;
        held.before_writing(folder, wait)?;
        Self::on(files, wait, dir)
    }

    /// フォルダ `dir` に書く権利を取る。
    fn on(files: &'a F, wait: Duration, dir: Dir) -> Result<Self, FileError> {
        let place = Place::inside(dir, OsStr::new(IMPORT));
        let lock = lock(&place, wait)?;
        WriteLock::sweep_with(&lock, &place, |name, file| {
            let content = crate::identity::of_open(file)?;
            let name = name.to_string_lossy().into_owned();
            let entry = Entry { name, content };
            quarantine::admit(files, place.dir(), &[entry], INTERRUPTED).map(drop)
        })?;
        Ok(Self { files, place, lock })
    }

    /// `input` を、書きかけに写す。確かめておいた長さ `length` を超えたら、終わりまで読まずにやめる (`Ok(None)`):
    /// 書き足され続けているファイル (録音中のものなど) を、追いかけない。
    fn copy(&self, input: &mut File, length: u64) -> Result<Option<Copied>, FileError> {
        let (temporary, mut output) = create_temporary(self.files, &self.place, 0o666)?;
        let copied = (|| {
            WriteLock::note(&self.lock, &self.place, &temporary, &output)?;
            let mut hashing = Hashing::default();
            let mut buffer = vec![0_u8; 256 * 1024];
            while let Some(read) = read_some(input, &mut buffer)? {
                hashing.update(read);
                if hashing.bytes() > length {
                    return Ok(None);
                }
                self.files.write(&mut output, read)?;
            }
            self.files.sync(&output)?;
            Ok(Some(hashing.finish()))
        })();
        match copied {
            Ok(Some(content)) => Ok(Some(Copied { temporary, content })),
            Ok(None) => {
                self.discard(&temporary);
                Ok(None)
            }
            Err(error) => {
                self.discard(&temporary);
                Err(FileError::io(self.place.dir().path())(error))
            }
        }
    }

    /// もとのファイルを写し、写したものが、確かめたとおりのものかを見る。
    fn copy_original(&self, original: &mut Original<'_>) -> Result<Copied, FileError> {
        use std::io::Seek as _;
        let io = || FileError::io(original.path);
        original.file.rewind().map_err(io())?;
        let copied = self.copy(&mut original.file, original.found.len())?;
        let Some(copied) = copied else {
            return Err(original.changed());
        };
        let verified = (|| {
            let shown = self.place.dir().shown(&copied.temporary);
            let found = self.place.dir().find(&copied.temporary, None);
            let Found::File(file, _) = found.map_err(FileError::io(&shown))? else {
                return Err(original.changed());
            };
            let same = copied.content.bytes() == original.found.len()
                && original
                    .is_untouched()
                    .map_err(FileError::io(original.path))?
                && inspect(&file, &shown).is_ok_and(|facts| facts == original.facts);
            if same {
                Ok(())
            } else {
                Err(original.changed())
            }
        })();
        if let Err(error) = verified {
            self.discard(&copied.temporary);
            return Err(error);
        }
        Ok(copied)
    }

    /// 書きかけを捨てる。確かに消えたときだけ、書き留めも消す (消せなければ、次の書き手が片付ける)。
    fn discard(&self, temporary: &OsStr) {
        if removal::own_temporary(self.files, self.place.dir(), temporary).is_ok() {
            WriteLock::forget(&self.lock, &self.place);
        }
    }

    /// 書きかけに、中身の名前を付ける。同じ中身がもうあれば、それを使う。
    fn settle(&self, copied: &Copied, wrong: Wrong) -> Result<(), FileError> {
        let dir = self.place.dir();
        let name = OsString::from(asset_file_name(&copied.content));
        let settled = (|| {
            let io = || FileError::io(dir.path());
            if self.holds(&name, &copied.content, wrong)? {
                removal::own_temporary(self.files, dir, &copied.temporary).map_err(io())?;
            } else {
                let renamed = self
                    .files
                    .rename(dir, &copied.temporary, &name, Replace::Never);
                renamed.map_err(io())?;
            }
            WriteLock::forget(&self.lock, &self.place);
            self.files.sync_dir(dir).map_err(io())
        })();
        if settled.is_err() {
            self.discard(&copied.temporary);
        }
        settled
    }

    /// 中身の名前 `name` に、もう `content` があるか。違うものがあれば、`wrong` のとおりにする。
    fn holds(&self, name: &OsStr, content: &Identity, wrong: Wrong) -> Result<bool, FileError> {
        let dir = self.place.dir();
        let shown = dir.shown(name);
        match dir.find(name, None).map_err(FileError::io(&shown))? {
            Found::Missing => return Ok(false),
            Found::File(file, _) => {
                if holds_exactly(file, content).map_err(FileError::io(&shown))? {
                    return Ok(true);
                }
            }
            // フォルダは、よけない: 中に何があるか分からない。
            Found::Other(what @ "a folder") => {
                return Err(FileError::Foreign {
                    path: shown,
                    problem: what.to_owned(),
                });
            }
            Found::Other(_) => {}
        }
        match wrong {
            Wrong::Refuse => Err(FileError::Foreign {
                path: shown,
                problem: "a file whose content does not match its name".to_owned(),
            }),
            Wrong::SetAside => {
                self.set_aside(name).map_err(FileError::io(&shown))?;
                Ok(false)
            }
        }
    }

    /// 名前と中身の合わないファイルを、`<名前>.aside-<番号>` によける。誰かのものかもしれないので、消さない。
    fn set_aside(&self, name: &OsStr) -> std::io::Result<()> {
        let dir = self.place.dir();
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

/// `path` の WAV を、`folder` に取り込む (モジュールの先頭の手順)。返すのは、参照に書く中身。
/// `held` は、`folder` を押さえておくもの (写し始める前から、呼び手が手放すまで)。
///
/// # Errors
///
/// 取り込めないファイルのとき ([`AssetError`])、読めない・書けないとき、排他を取れないとき。
/// どの場合も、中身の名前のファイルが書きかけになることはない。
pub fn import(
    files: &(impl Files + ?Sized),
    wait: Duration,
    folder: &AssetFolder,
    held: &mut Held,
    path: &Path,
) -> Result<AssetSource, FileError> {
    let mut original = Original::open(path)?;
    let writing = Writing::begin(files, wait, folder, held)?;
    let copied = writing.copy_original(&mut original)?;
    writing.settle(&copied, Wrong::Refuse)?;
    original.source(copied.content)
}

/// [`locate`] の結果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Located {
    /// 探していた中身だった。フォルダに戻した。参照は変わらない。
    Found,
    /// 違う中身だったが、それに替えると言われていた。フォルダに取り込んだ。参照を、これに替える。
    Replacement(AssetSource),
}

/// なくなった (書き換えられた) アセット `wanted` を、`path` のファイルから戻す。
///
/// 中身が同じファイルだけを受け付ける。違う中身は、`replace` のときだけ、新しいアセットとして取り込む。
/// 中身の名前に違うファイルがあれば、消さずによける。フォルダがあれば、触らずに断る。
///
/// # Errors
///
/// [`import`] と同じ。中身が違うのに `replace` でないとき ([`AssetError::Different`])。
pub fn locate(
    files: &(impl Files + ?Sized),
    wait: Duration,
    folder: &AssetFolder,
    held: &mut Held,
    path: &Path,
    wanted: &Identity,
    replace: bool,
) -> Result<Located, FileError> {
    let mut original = Original::open(path)?;
    let writing = Writing::begin(files, wait, folder, held)?;
    let copied = writing.copy_original(&mut original)?;
    let found = copied.content == *wanted;
    if !found && !replace {
        writing.discard(&copied.temporary);
        return Err(AssetError::Different {
            path: path.to_owned(),
            expected: *wanted,
            found: copied.content,
        }
        .into());
    }
    writing.settle(&copied, Wrong::SetAside)?;
    Ok(if found {
        Located::Found
    } else {
        Located::Replacement(original.source(copied.content)?)
    })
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

/// `contents` を `from` (か、その隔離) から `to` に写す。保存先が変わるとき、プロジェクトファイルを書く前に呼ぶ。
///
/// 返すのは、**写せなかったもの**。返さなかったものは、どれも、名前どおりの中身で `to` にある
/// (写しながら指紋を取ったか、もとからあったものを読んで確かめた)。ない・書き換えられているものは写さないが、保存は止めない。
/// 中身の名前に**違う中身**があれば、置き換えずに断る
/// (プロジェクトファイルを置き換えてよいと言われていても、それはアセットへの同意ではない)。
///
/// # Errors
///
/// 書けないとき、保存先の名前に違う中身があるとき ([`FileError::Foreign`])。写し終えたものは、保存先に残る
/// (完全なファイルで、どこからも使われていない)。
pub fn bring(
    files: &(impl Files + ?Sized),
    wait: Duration,
    from: &AssetFolder,
    to: &AssetFolder,
    held: &mut Held,
    contents: &BTreeSet<Identity>,
) -> Result<Vec<LeftFile>, FileError> {
    let mut left = Vec::new();
    let behind = |content: &Identity, reason: String| {
        LeftFile::new(OsStr::new(&asset_file_name(content)), reason)
    };
    let Some(source) = from.open()?.filter(|_| !contents.is_empty()) else {
        let missing = |content| behind(content, format!("{} is not there", from.path().display()));
        return Ok(contents.iter().map(missing).collect());
    };
    if to.open()?.is_some_and(|there| there.is_same(&source)) {
        let states = to.check(contents, Depth::Quick);
        let missing = contents.iter().zip(states);
        let missing = missing.filter(|(_, state)| *state != AssetCheck::Ok);
        return Ok(missing
            .map(|(content, _)| behind(content, "it is not there".to_owned()))
            .collect());
    }
    let mut writing = None;
    for content in contents {
        let found = match candidates(&source, content) {
            Ok(found) => found,
            Err(reason) => {
                // もとになくても、行き先にあれば足りている。
                if to.check([content], Depth::Full) != [AssetCheck::Ok] {
                    left.push(behind(content, reason));
                }
                continue;
            }
        };
        let writing = match &writing {
            Some(writing) => writing,
            None => writing.insert(Writing::begin(files, wait, to, held)?),
        };
        let name = OsString::from(asset_file_name(content));
        let mut there = writing.holds(&name, content, Wrong::Refuse)?;
        for mut file in found {
            if there {
                break;
            }
            match writing.copy(&mut file, content.bytes())? {
                Some(copied) if copied.content == *content => {
                    writing.settle(&copied, Wrong::Refuse)?;
                    there = true;
                }
                Some(copied) => writing.discard(&copied.temporary),
                None => {}
            }
        }
        if !there {
            left.push(behind(content, "its content was changed".to_owned()));
        }
    }
    Ok(left)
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
    dir: &Dir,
    keep: &BTreeSet<String>,
    limit: u64,
) -> std::io::Result<(Vec<Entry>, Vec<LeftFile>)> {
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
        match identify_by_name(dir, &name) {
            Ok(content) => {
                read = read.saturating_add(content.bytes());
                let name = asset_file_name(&content);
                unused.push(Entry { name, content });
            }
            Err(reason) => left.push(LeftFile::new(&name, reason)),
        }
    }
    Ok((unused, left))
}

fn names_of(contents: &BTreeSet<Identity>) -> BTreeSet<String> {
    contents.iter().map(asset_file_name).collect()
}

/// `folder` にあって、どこからも使われていないファイルの一覧。何も変えない。候補は、中身まで読んで確かめる。
///
/// # Errors
///
/// フォルダを読めないとき。
pub fn unused(folder: &AssetFolder, keep: &BTreeSet<Identity>) -> Result<Unused, FileError> {
    let Some(dir) = folder.open()? else {
        return Ok(Unused::default());
    };
    let io = || FileError::io_at_owned(folder.path());
    let (files, left) = survey(&dir, &names_of(keep), u64::MAX).map_err(io())?;
    Ok(Unused {
        files: files.iter().map(UnusedFile::from).collect(),
        left,
        quarantine: quarantine::listed(&dir).map_err(io())?,
        ..Unused::default()
    })
}

/// `folder` の、どこからも使われていないファイル ([`unused`]) を隔離し、隔離の期限が来たものを消す。
///
/// `references` は、フォルダを独り占めしたあとに 1 度呼ばれ、いま使われているものを数える。
///
/// # Errors
///
/// 何が使われているかを言い切れないとき ([`AssetError::NotPurged`]: ほかの aoto が開いている、排他できない、
/// プロジェクトの使うものがない) と、`references` が失敗したとき。フォルダを読めないとき、排他を取れないとき、
/// 書き付けを置けないとき。どの場合も、何も移していないし、消していない。
pub fn purge<E: From<FileError>>(
    files: &(impl Files + ?Sized),
    wait: Duration,
    folder: &AssetFolder,
    held: &mut Held,
    references: impl FnOnce() -> Result<References, E>,
) -> Result<Unused, E> {
    if folder.open()?.is_none() {
        // 片付けるものはなくても、断る理由があれば言う。
        needs(folder, &references()?.needed)?;
        return Ok(Unused::default());
    }
    let _exclusive = held.exclusively(folder).map_err(FileError::from)?;
    let References { keep, needed } = references()?;
    needs(folder, &needed)?;
    let writing = Writing::on(files, wait, folder.open_or_make(files)?)?;
    let dir = writing.place.dir();
    let io = || FileError::io_at_owned(folder.path());
    let (unused, mut left) = survey(dir, &names_of(&keep), u64::MAX).map_err(io())?;
    let mut done = Unused::default();
    if !unused.is_empty() {
        let admitted = quarantine::admit(files, dir, &unused, "nothing used it").map_err(io())?;
        left.extend(admitted.left);
        done.moved_to = (!admitted.moved.is_empty()).then_some(admitted.folder);
        done.files = admitted.moved;
    }
    done.left = left;
    // 移したあとは、読めなくても失敗にしない (移したことを、答えから落とさない)。
    done.removed = quarantine::expire(files, dir, &keep).unwrap_or_default();
    done.quarantine = quarantine::listed(dir).unwrap_or_default();
    Ok(done)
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

/// 隔離にあるアセットを、もとの場所に戻す。`only` があれば、その名前の隔離のフォルダだけ。
/// 返すのは、戻したものと、戻せなかったもの。
///
/// # Errors
///
/// フォルダを読めないとき、排他を取れないとき、`only` の名前のフォルダがないとき ([`AssetError::NoQuarantine`])。
pub fn restore(
    files: &(impl Files + ?Sized),
    wait: Duration,
    folder: &AssetFolder,
    held: &mut Held,
    only: Option<&str>,
) -> Result<(Vec<UnusedFile>, Vec<LeftFile>), FileError> {
    let restored = if folder.open()?.is_some() {
        let writing = Writing::begin(files, wait, folder, held)?;
        quarantine::restore(files, writing.place.dir(), only)
            .map_err(FileError::io_at_owned(folder.path()))?
    } else {
        only.is_none().then(Default::default)
    };
    let missing = || AssetError::NoQuarantine {
        folder: only.unwrap_or_default().to_owned(),
    };
    Ok(restored.ok_or_else(missing)?)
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
    let (unused, _) = survey(&dir, &kept, limit).map_err(io())?;
    if !unused.is_empty() {
        let why = "the unsaved project it was imported into was saved elsewhere or thrown away";
        quarantine::admit(files, &dir, &unused, why).map_err(io())?;
    }
    if let Some(keep) = keep {
        quarantine::expire(files, &dir, keep).map_err(io())?;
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
