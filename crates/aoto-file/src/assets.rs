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

use std::collections::BTreeSet;
use std::ffi::{OsStr, OsString};
use std::fs::{File, Metadata};
use std::io::BufReader;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use aoto_audiofile::{Encoding, WavReader};
use aoto_core::{asset_file_name, AssetSource, Identity, MAX_ASSET_BYTES, MAX_ASSET_NAME_BYTES};

use crate::dir::{ours_alone, Dir, Found};
use crate::identity::{read_some, Hashing, Identify};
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

/// アセットのフォルダ。まだないこともある。
#[derive(Debug)]
pub struct AssetFolder {
    parent: Dir,
    name: OsString,
}

/// 取り込みの排他・書きかけ・書き留めの名前のもと (`.import.lock` など)。
const IMPORT: &str = "import";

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

    /// エラーの文に出すパス。
    #[must_use]
    pub fn path(&self) -> PathBuf {
        self.parent.shown(&self.name)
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

    /// `contents` の状態を、同じ順で返す。フォルダは 1 度だけ開く。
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
        contents.into_iter().map(one).collect()
    }
}

fn check_one(dir: &Dir, content: &Identity, depth: Depth) -> std::io::Result<AssetCheck> {
    let name = OsString::from(asset_file_name(content));
    let same = match dir.length_of(&name)? {
        None => return Ok(AssetCheck::Missing),
        Some(found) if found != (true, content.bytes()) => false,
        Some(_) if depth == Depth::Quick => true,
        Some(_) => match dir.find(&name, None)? {
            Found::File(file, _) => Identity::of_reader(file)? == *content,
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
    fn begin(files: &'a F, wait: Duration, folder: &AssetFolder) -> Result<Self, FileError> {
        let place = Place::inside(folder.open_or_make(files)?, OsStr::new(IMPORT));
        let lock = lock(&place, wait)?;
        WriteLock::sweep(&lock, files, &place)?;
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
        if self.files.remove(self.place.dir(), temporary).is_ok() {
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
                self.files.remove(dir, &copied.temporary).map_err(io())?;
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
                if Identity::of_reader(file).map_err(FileError::io(&shown))? == *content {
                    return Ok(true);
                }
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
///
/// # Errors
///
/// 取り込めないファイルのとき ([`AssetError`])、読めない・書けないとき、排他を取れないとき。
/// どの場合も、中身の名前のファイルが書きかけになることはない。
pub fn import(
    files: &(impl Files + ?Sized),
    wait: Duration,
    folder: &AssetFolder,
    path: &Path,
) -> Result<AssetSource, FileError> {
    let mut original = Original::open(path)?;
    let writing = Writing::begin(files, wait, folder)?;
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
/// 中身の名前に違うものがあれば、消さずによける。
///
/// # Errors
///
/// [`import`] と同じ。中身が違うのに `replace` でないとき ([`AssetError::Different`])。
pub fn locate(
    files: &(impl Files + ?Sized),
    wait: Duration,
    folder: &AssetFolder,
    path: &Path,
    wanted: &Identity,
    replace: bool,
) -> Result<Located, FileError> {
    let mut original = Original::open(path)?;
    let writing = Writing::begin(files, wait, folder)?;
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

/// `contents` のうち `from` にあるものを、`to` に写す。保存先が変わるとき、プロジェクトファイルを書く前に呼ぶ。
///
/// 写す前に中身を確かめる: ない・書き換えられているものは、写さない (保存は止めない。保存先でも「ない」と出る)。
/// 保存先にもうある同じ中身は、そのまま使う。中身の名前に**違う中身**があれば、置き換えずに断る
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
    contents: &BTreeSet<Identity>,
) -> Result<(), FileError> {
    let Some(source) = from.open()?.filter(|_| !contents.is_empty()) else {
        return Ok(());
    };
    let same = |dir: &Dir| -> std::io::Result<bool> {
        let (a, b) = (source.metadata()?, dir.metadata()?);
        Ok((a.dev(), a.ino()) == (b.dev(), b.ino()))
    };
    if let Some(there) = to.open()? {
        if same(&there).map_err(FileError::io(&to.path()))? {
            return Ok(());
        }
    }
    let mut writing = None;
    for content in contents {
        let name = OsString::from(asset_file_name(content));
        let shown = source.shown(&name);
        let found = source.find(&name, None).map_err(FileError::io(&shown))?;
        let Found::File(mut file, metadata) = found else {
            continue;
        };
        if metadata.len() != content.bytes() {
            continue;
        }
        let writing = match &writing {
            Some(writing) => writing,
            None => writing.insert(Writing::begin(files, wait, to)?),
        };
        if writing.holds(&name, content, Wrong::Refuse)? {
            continue;
        }
        if let Some(copied) = writing.copy(&mut file, content.bytes())? {
            if copied.content == *content {
                writing.settle(&copied, Wrong::Refuse)?;
            } else {
                writing.discard(&copied.temporary);
            }
        }
    }
    Ok(())
}

/// 名前が、中身から決まる形 (`<小文字の 16 進 64 桁>.wav`) か。
fn is_asset_name(name: &OsStr) -> bool {
    let hex = name.to_str().and_then(|name| name.strip_suffix(".wav"));
    hex.is_some_and(|hex| Identity::from_parts(0, hex).is_ok())
}

/// `dir` にある、`keep` のどれでもないアセットのファイル。中身の名前の形で、この利用者の、ほかに名前のないファイルだけ。
fn unused_in(dir: &Dir, keep: &BTreeSet<Identity>) -> std::io::Result<Vec<UnusedFile>> {
    let kept: BTreeSet<String> = keep.iter().map(asset_file_name).collect();
    let mut unused = Vec::new();
    for name in dir.names()? {
        if !is_asset_name(&name) || name.to_str().is_some_and(|name| kept.contains(name)) {
            continue;
        }
        if let Found::File(_, found) = dir.find(&name, None)? {
            if ours_alone(&found).is_ok() {
                unused.push(UnusedFile {
                    name: name.to_string_lossy().into_owned(),
                    bytes: found.len(),
                });
            }
        }
    }
    unused.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(unused)
}

/// `folder` にあって、`keep` のどれでもないファイルの一覧。何も変えない。
///
/// # Errors
///
/// フォルダを読めないとき。
pub fn unused(
    folder: &AssetFolder,
    keep: &BTreeSet<Identity>,
) -> Result<Vec<UnusedFile>, FileError> {
    match folder.open()? {
        Some(dir) => unused_in(&dir, keep).map_err(FileError::io(&folder.path())),
        None => Ok(Vec::new()),
    }
}

/// `folder` の、`keep` のどれでもないファイル ([`unused`]) を消す。返すのは、消したもの。
/// 消せなかったものは残り、次の [`unused`] に出る。中身の名前の形でないもの (よけたもの、誰かが置いたもの) には触らない。
///
/// # Errors
///
/// フォルダを読めないとき、排他を取れないとき。その場合、何も消していない。
pub fn purge(
    files: &(impl Files + ?Sized),
    wait: Duration,
    folder: &AssetFolder,
    keep: &BTreeSet<Identity>,
) -> Result<Vec<UnusedFile>, FileError> {
    if folder.open()?.is_none() {
        return Ok(Vec::new());
    }
    let writing = Writing::begin(files, wait, folder)?;
    let dir = writing.place.dir();
    let mut unused = unused_in(dir, keep).map_err(FileError::io(&folder.path()))?;
    unused.retain(|file| files.remove(dir, OsStr::new(&file.name)).is_ok());
    // 書き出せなくても、消したファイルが電源断のあとに戻るだけ (また、使われていないものとして出る)。
    let _ = files.sync_dir(dir);
    Ok(unused)
}

/// まだ保存していなかった文書のフォルダを、中身ごと消す。文書を保存した・捨てたあとに呼ぶ。
/// 消すのは aoto が付けた名前のものだけ。ほかに何かあれば、それとフォルダは残る。
///
/// # Errors
///
/// 読めない・消せないとき。
pub fn clear(folder: &AssetFolder) -> Result<(), FileError> {
    let Some(dir) = folder.open()? else {
        return Ok(());
    };
    let io = || FileError::io_at_owned(folder.path());
    let own = [".import.lock", ".import.aoto-note"];
    for name in dir.names().map_err(io())? {
        let ours = is_asset_name(&name)
            || is_temporary_of(&name, OsStr::new(IMPORT))
            || own.iter().any(|own| name == *own);
        if ours {
            dir.remove(&name).map_err(io())?;
        }
    }
    if dir.names().map_err(io())?.is_empty() {
        folder.parent.remove_folder(&folder.name).map_err(io())?;
    }
    Ok(())
}
