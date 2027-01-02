//! 利用者の音のフォルダ: どこを見るか ([`SoundHome::folders`])、何があったか (索引)、名前で探す ([`SoundHome::search`])。
//!
//! ```text
//! ~/Library/Application Support/dev.aoto.app/sounds.json   見るフォルダ (設定)
//! ~/Library/Caches/dev.aoto.app/sounds.index               最後に調べ終えたときの索引 (消えてもよい)
//! ~/Library/Caches/dev.aoto.app/outlines-<0〜f>.index      作った波形の絵の控え (消えてもよい)
//! ~/Library/Caches/dev.aoto.app/tempos-<0〜f>.index        推定したテンポの控え (消えてもよい)
//! ```
//!
//! # 決まり
//!
//! - **利用者のフォルダは、読むだけ。** 調べるときに触るのは `source` の `Source` だけで、書く・名前を変える・消す口を持たない。
//!   見つけた音 1 つを開く (取り込む・波形の絵を作る・試しに聞く) のは [`crate::assets`] の、しるしを比べてから読むだけの口。
//! - **勝手に調べない。** 調べるのは、頼まれたときだけ ([`SoundHome::scan`])。探すとき・並べるときは、索引と設定しか読まないので、
//!   答えないボリュームで止まらない。
//! - **索引は、いつも 1 回の調べ終えた結果。** 途中でやめた・壊れたときは、前のものが残る。読めない索引は、ないのと同じ
//!   ([`IndexState`]): 調べ直せばよく、ほかの何も止めない。
//! - **索引を信じて使わない。** 音を取り込むときは、しるし ([`Token`]) を、開いたファイルと比べる ([`crate::assets::prepare_import`])。
//! - **続きのページは、同じ索引の、同じ探し方のときだけ。** 違えば断る ([`SoundError::Moved`])。飛ばしも、くり返しもしない。
//!
//! # 調べないもの
//!
//! どれも数えて、答えで言う ([`Tally`])。リンク (輪になりうる、フォルダの外に出る)、隠しファイル、パッケージ (ほかのアプリの中身)、
//! iCloud にあって手元にないもの (開くと、取り寄せが始まって待つ)、中にある別のボリューム、aoto が中身から名前を付けた音
//! (`<SHA-256>.wav`)、読めないもの。読めなくなった根のフォルダ (外したディスクなど) の音は、前の索引のものを残して、そう言う。

mod hear;
mod index;
mod kept;
mod outlines;
mod search;
mod source;
mod tempos;
#[cfg(test)]
mod versions;
mod walk;

use std::ffi::OsString;
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest as _, Sha256};

use crate::assets::{still_listed, Original, Task};
use crate::identity::Stamp;
use crate::own::{id_of, ids_of, Check, Own, OwnError};
use crate::{Disk, FileError, Files, Progress};

use index::Root;
use source::Source;

pub use hear::{hear, Listener};
pub use index::{IndexState, Problem};
pub use outlines::Outline;
pub(crate) use search::folded;
pub use search::{Page, Query, Sound, DEFAULT_PAGE, MAX_PAGE};
pub use tempos::Tempo;

/// 見るフォルダの数の上限。
pub const MAX_FOLDERS: usize = 64;
/// 索引に入れる音の数の上限。超えたぶんは、数だけを言う ([`Tally::omitted`])。
pub const MAX_SOUNDS: usize = 200_000;
/// 索引のファイルの長さの上限 (バイト)。
pub const MAX_INDEX_BYTES: u64 = 64 * 1024 * 1024;
/// 1 つのファイルのヘッダーを調べるために読むバイト数の上限。飛ばしたチャンクの中身は、読まない。
pub const MAX_HEADER_BYTES: u64 = 64 * 1024;
/// 1 度に調べる名前の数の上限 (音でないものも数える)。
pub const MAX_NAMES: u64 = 2_000_000;
/// 根のフォルダから数えた、入れ子の深さの上限。
pub const MAX_DEPTH: usize = 64;

/// 設定ファイルの `format` に書く印。
const SETTING_FORMAT: &str = "aoto-sounds";

/// 音のフォルダへの頼みが通らなかった理由。どれも、何も変えていない。
#[derive(Debug, thiserror::Error)]
pub enum SoundError {
    #[error("{}: the setting for the sound folders cannot be used: {problem}. Nothing was changed", path.display())]
    Setting { path: PathBuf, problem: String },
    #[error("{}: not a folder that can be listed ({problem}). Nothing was changed", path.display())]
    NotAFolder { path: PathBuf, problem: String },
    #[error("{} is already one of the sound folders", path.display())]
    Listed { path: PathBuf },
    #[error("{} and {} lie inside one another, so every sound would be listed twice. Nothing was changed", path.display(), other.display())]
    Nested { path: PathBuf, other: PathBuf },
    #[error("{} is not one of the sound folders (`aoto sound-folders` lists them). Nothing was changed", path.display())]
    NotListed { path: PathBuf },
    #[error(
        "there are already {MAX_FOLDERS} sound folders, which is the limit. Nothing was changed"
    )]
    TooMany,
    #[error("this search cannot be run: {0}")]
    BadSearch(String),
    /// aoto の設定か索引の置き場所に、aoto のものでないものがある。
    #[error("{}: aoto keeps a file of its own here, but there is {problem}. It was left alone, and nothing was changed. Move it away, then try again", path.display())]
    NotOurs { path: PathBuf, problem: String },
    /// aoto の設定か索引の置き場所が、見るフォルダの中にある。
    #[error("aoto keeps {} for itself, and that place is inside the sound folder {}. aoto never writes in a sound folder, so nothing was changed. Use a folder that does not hold it, or set AOTO_SOUNDS to a place outside", path.display(), folder.display())]
    OwnPlace { path: PathBuf, folder: PathBuf },
    /// 調べているあいだに、見るフォルダか索引を、ほかの誰かが変えた。
    #[error("the sound folders or their index were changed by something else while this scan was going on, so its result was not kept, and what is there now stays. Scan again")]
    Overtaken,
    /// 続きを頼まれたが、索引・フォルダ・探し方のどれかが、前のページのときと違う。
    #[error("the sounds were scanned again, or the folders or the search changed, since the page before this one, so the next page would skip or repeat sounds. Start the search again without --after")]
    Moved,
    #[error("the scan was cancelled. The index before it is still in use")]
    Cancelled,
    #[error(transparent)]
    File(#[from] FileError),
}

impl From<OwnError> for SoundError {
    fn from(error: OwnError) -> Self {
        match error {
            OwnError::NotOurs { path, problem } => Self::NotOurs { path, problem },
            OwnError::OwnPlace { path, folder } => Self::OwnPlace { path, folder },
            OwnError::Cancelled => Self::Cancelled,
            OwnError::File(error) => Self::File(error),
        }
    }
}

/// 並べた音のしるし: どの場所の、どのファイルの、いつの中身か。比べるだけのもの。
///
/// 場所は、書き方によらない形 ([`place`]) で入れる: フォルダの名前の大文字と小文字だけを替えても、同じ場所。分けるボリュームで
/// 隣り合う別のファイルは、i ノードが違う。ボリュームの番号は入れない (つなぎ直すと変わる)。長さと時刻まで元どおりに書き換えられたことは、分からない。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Token(String);

impl Token {
    /// `path` にある、見た目が `stamp` のファイルのしるし。
    pub(crate) fn of(path: &Path, stamp: &Stamp) -> Self {
        Self::from_mark(path, &index::Mark::of(stamp))
    }

    fn from_mark(path: &Path, mark: &index::Mark) -> Self {
        let mut hasher = Sha256::new();
        hasher.update(mark.bytes_of());
        hasher.update(place(path).as_encoded_bytes());
        Self(short(hasher))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl From<&str> for Token {
    fn from(text: &str) -> Self {
        Self(text.to_owned())
    }
}

/// 場所 `path` を、書き方によらない形にする: 大文字と小文字、合成と分解、firmlink (`/Users` と `/System/Volumes/Data/Users`) の
/// 違いを消す。文字だけを見るので、同じ形でも、別のものかもしれない: 何があるか (i ノード) と合わせて比べる。
fn place(path: &Path) -> OsString {
    let path = match path.strip_prefix("/System/Volumes/Data") {
        Ok(below) => Path::new("/").join(below),
        Err(_) => path.to_owned(),
    };
    match path.to_str() {
        Some(text) => folded(text).into(),
        None => path.into_os_string(),
    }
}

/// `path` に着くフォルダが `folders` に並んでいれば、並んだ書き方。
///
/// 開いて比べるのは、`path` と、書き方だけが違うもの。ほかのフォルダは、答えないかもしれないので、触らない。
fn listed_as(folders: &[PathBuf], path: &Path) -> Option<PathBuf> {
    let real = std::fs::canonicalize(path).ok()?;
    let (near, mine) = (place(&real), id_of(&real)?);
    let mut alike = folders.iter().filter(|folder| place(folder) == near);
    alike.find(|folder| id_of(folder) == Some(mine)).cloned()
}

/// 指紋の、頭の 32 桁。
fn short(hasher: Sha256) -> String {
    use std::fmt::Write as _;
    let mut text = String::new();
    for byte in hasher.finalize().iter().take(16) {
        let _ = write!(text, "{byte:02x}");
    }
    text
}

/// 1 つのフォルダを調べたときの数。どれも、索引に入れなかったもの (`files` のほかは)。
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Tally {
    /// 索引に入れた音 (使えないものも)。
    pub files: u64,
    /// そのうち、使えないもの ([`Problem`])。
    pub unusable: u64,
    /// そのうち、ヘッダーを上限 ([`MAX_HEADER_BYTES`]) まで読んでも、音まで届かなかったもの。
    pub gave_up: u64,
    /// aoto が読めない形式の音 (AIFF・MP3 など)。
    pub other_audio: u64,
    pub links: u64,
    pub hidden: u64,
    pub packages: u64,
    /// iCloud などにあって、手元にないもの。
    pub not_downloaded: u64,
    /// 中にある、別のボリューム。
    pub volumes: u64,
    /// aoto が中身から名前を付けた音。
    pub own: u64,
    /// 文字として読めない名前。
    pub unnamed: u64,
    /// 深すぎるので、入らなかったフォルダ。
    pub too_deep: u64,
    /// 読めなかったフォルダ・見られなかったもの。
    pub unreadable: u64,
    /// そのうちの、はじめのいくつか (根のフォルダからの場所)。
    pub unreadable_first: Vec<String>,
    /// 上限 ([`MAX_SOUNDS`]・[`MAX_INDEX_BYTES`]) を超えたので、入れなかった音。
    pub omitted: u64,
    /// 名前の数の上限 ([`MAX_NAMES`]) に達して、残りを見ていない。
    pub cut_short: bool,
}

/// 見るフォルダ 1 つ。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Folder {
    pub path: PathBuf,
    pub state: FolderState,
}

/// フォルダを読めなかった理由。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unread {
    pub text: String,
    /// OS が断ったなら、その番号。
    pub code: Option<i32>,
}

impl Unread {
    fn of(error: &std::io::Error) -> Self {
        Self {
            text: error.to_string(),
            code: error.raw_os_error(),
        }
    }
}

/// 見るフォルダの、いまの索引での状態。いまのディスクは見ていない。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FolderState {
    /// まだ調べていない。
    Unscanned,
    /// 調べてある。
    Scanned(Tally),
    /// 最後に調べたとき、読めなかった (理由つき)。音は、その前に調べたときのもの。
    Missing(Unread, Tally),
}

/// 見るフォルダと、索引の状態。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Overview {
    pub folders: Vec<Folder>,
    pub index: IndexState,
}

/// 開いた索引と、そのときのファイル。
type Kept = (Stamp, Arc<index::Opened>);

/// 音のフォルダの設定と索引が、どこにあるか。写しても、開いた索引を分け合う。
///
/// 開いた索引は 1 つだけ持つ (音 [`MAX_SOUNDS`] 個まで)。ファイルが替わっていれば、読み直す。
#[derive(Debug, Clone)]
pub struct SoundHome {
    setting: Own,
    index: Own,
    opened: Arc<Mutex<Option<Kept>>>,
}

/// 同じ場所なら、同じもの (開いた索引は、写しにすぎない)。
impl PartialEq for SoundHome {
    fn eq(&self, other: &Self) -> bool {
        let places = |home: &Self| (home.setting.path(), home.index.path());
        places(self) == places(other)
    }
}

impl Eq for SoundHome {}

impl SoundHome {
    /// 設定も索引も、フォルダ `folder` に置く (環境変数で選んだとき、テスト)。
    #[must_use]
    pub fn at(folder: &Path) -> Self {
        let (base, name) = match (folder.parent(), folder.file_name()) {
            (Some(base), Some(name)) => (base, Path::new(name)),
            _ => (folder, Path::new("")),
        };
        Self::of(base, name, name)
    }

    /// `base` までは、利用者が選んだ場所。設定は `setting`、索引は `index` のフォルダに置く。
    fn of(base: &Path, setting: &Path, index: &Path) -> Self {
        let is_setting = |head: &[u8]| {
            let text = std::str::from_utf8(head);
            text.is_ok_and(|text| crate::setting::parse(text, SETTING_FORMAT).is_ok())
        };
        let longest = crate::setting::MAX_SETTING_BYTES;
        Self {
            setting: Own::new(base, setting, "sounds.json", is_setting, longest),
            index: Own::new(base, index, "sounds.index", index::is_ours, MAX_INDEX_BYTES),
            opened: Arc::default(),
        }
    }

    /// 環境変数 `AOTO_SOUNDS` (`forced`) と `HOME` (`home`) の値から決める。
    ///
    /// # Errors
    ///
    /// 決められないとき、その理由。
    pub fn from_env(forced: Option<OsString>, home: Option<OsString>) -> Result<Self, String> {
        let absolute = |name: &str, value: OsString| {
            let path = PathBuf::from(value);
            let shown = format!(
                "{name} is {}, which is not an absolute path",
                path.display()
            );
            path.is_absolute().then_some(path).ok_or(shown)
        };
        if let Some(forced) = forced {
            return Ok(Self::at(&absolute("AOTO_SOUNDS", forced)?));
        }
        let home = home.ok_or(
            "HOME is not set, so there is no place for the sound folders (set AOTO_SOUNDS to choose one)",
        )?;
        Ok(Self::of(
            &absolute("HOME", home)?,
            Path::new("Library/Application Support/dev.aoto.app"),
            Path::new("Library/Caches/dev.aoto.app"),
        ))
    }

    /// 見るフォルダ。足した順。
    ///
    /// # Errors
    ///
    /// 設定が読めないとき: ないことにすると、次に足したときに、書いてあったものを消してしまう。
    pub fn folders(&self) -> Result<Vec<PathBuf>, SoundError> {
        self.listed(&Disk)
    }

    fn listed<F: Files>(&self, files: &F) -> Result<Vec<PathBuf>, SoundError> {
        let unusable = |problem: String| SoundError::Setting {
            path: self.setting.path(),
            problem,
        };
        let wrong = |problem: String| unusable(crate::setting::to_mend(&problem));
        let Some((file, _)) = self.setting.find().map_err(unusable)? else {
            return Ok(Vec::new());
        };
        let text = crate::setting::read_short(files, file, crate::setting::MAX_SETTING_BYTES);
        let text = text.map_err(|error| wrong(error.to_string()))?;
        let value = crate::setting::parse(&text, SETTING_FORMAT).map_err(wrong)?;
        let listed = value.get("folders").and_then(Value::as_array);
        let listed = listed.ok_or_else(|| wrong("it has no list of folders".to_owned()))?;
        let folders = listed.iter().map(|folder| {
            let folder = folder.as_str().map(PathBuf::from);
            folder.filter(|folder| is_plain(folder))
        });
        let folders: Option<Vec<PathBuf>> = folders.collect();
        folders
            .filter(|folders| folders.len() <= MAX_FOLDERS)
            .ok_or_else(|| wrong("its list of folders is not one that aoto writes".to_owned()))
    }

    /// `path` のフォルダを、見るフォルダに足す。リンクは、ここで 1 度だけたどり、行き着いた場所を書く。調べはしない。
    /// 返すのは、足した場所と、足した瞬間の設定と索引。
    ///
    /// # Errors
    ///
    /// フォルダではないとき、もうあるとき、ほかの見るフォルダと入れ子になるとき、aoto の設定か索引がその中にあるとき、
    /// 多すぎるとき、設定を読めない・書けないとき、足す前にやめると言われたとき。
    pub fn add<F: Files>(
        &self,
        task: &Task<'_, F>,
        path: &Path,
    ) -> Result<(PathBuf, Overview), SoundError> {
        let refused = |problem: &str| SoundError::NotAFolder {
            path: path.to_owned(),
            problem: problem.to_owned(),
        };
        let failed = |error: std::io::Error| refused(&error.to_string());
        if !path.is_absolute() {
            return Err(refused("the path is not absolute"));
        }
        let found = std::fs::canonicalize(path).map_err(failed)?;
        if found.to_str().is_none() {
            return Err(refused("its name is not text"));
        }
        let lineage = |path: &Path| Source::open(path).and_then(|folder| folder.lineage());
        let mine = lineage(&found).map_err(failed)?;
        let overview = self.change(task, Check::Every, |folders| {
            // 確かめたフォルダが、いまもそこにある。
            if lineage(&found).map_err(failed)? != mine {
                return Err(refused("it was moved while it was being added"));
            }
            for other in folders.iter() {
                // 同じフォルダに、別の書き方のパスで着くこともある。開けないものは、文字で比べるだけ。
                let theirs = lineage(other).unwrap_or_default();
                let same = mine.first().is_some_and(|own| theirs.first() == Some(own));
                if *other == found || same {
                    return Err(SoundError::Listed {
                        path: other.clone(),
                    });
                }
                let holds = |outer: &[(u64, u64)], inner: &[(u64, u64)]| {
                    outer.first().is_some_and(|outer| inner.contains(outer))
                };
                let nested = other.starts_with(&found) || found.starts_with(other);
                if nested || holds(&mine, &theirs) || holds(&theirs, &mine) {
                    return Err(SoundError::Nested {
                        path: found.clone(),
                        other: other.clone(),
                    });
                }
            }
            if folders.len() >= MAX_FOLDERS {
                return Err(SoundError::TooMany);
            }
            folders.push(found.clone());
            Ok(self.index.keep_out(folders, Check::Every)?)
        })?;
        Ok((found, overview))
    }

    /// `path` を、見るフォルダから外す。フォルダの中のものには触らない。並んだとおりの書き方なら、フォルダにも触らない
    /// (もうなくても、答えなくても外せる)。違う書き方なら、着いた先が、並んだフォルダと同じものかを見る。
    /// 返すのは、外した瞬間の設定と索引。
    ///
    /// # Errors
    ///
    /// 見るフォルダにないとき、設定を読めない・書けないとき、外す前にやめると言われたとき。
    pub fn remove<F: Files>(
        &self,
        task: &Task<'_, F>,
        path: &Path,
    ) -> Result<Overview, SoundError> {
        // うしろの `/` や `.` の違いは、同じ場所。
        let wanted: PathBuf = path.components().collect();
        let folders = self.listed(&task.files)?;
        // フォルダを見るのは、排他の前に 1 度だけ。排他したあとは、文字を比べるだけ。
        let wanted = if folders.contains(&wanted) {
            wanted
        } else {
            listed_as(&folders, &wanted).unwrap_or(wanted)
        };
        self.change(task, Check::Likely, |folders| {
            let at = folders.iter().position(|folder| *folder == wanted);
            let at = at.ok_or_else(|| SoundError::NotListed {
                path: path.to_owned(),
            })?;
            folders.remove(at);
            Ok(())
        })
    }

    /// 断るなら、何も (排他のファイルも) 作らないうちに断る。決めるのは、排他してから読み直したもの。
    fn change<F: Files>(
        &self,
        task: &Task<'_, F>,
        check: Check<'_>,
        edit: impl Fn(&mut Vec<PathBuf>) -> Result<(), SoundError>,
    ) -> Result<Overview, SoundError> {
        let read = self.listed(&task.files)?;
        let mut folders = read.clone();
        edit(&mut folders)?;
        if task.progress.is_cancelled() {
            return Err(SoundError::Cancelled);
        }
        let claim = self.setting.claim(task, &folders, check)?;
        // 排他を待つあいだに変わっていなければ、もう決まっている。フォルダは答えないかもしれないので、排他したまま見直さない。
        let now = self.listed(&task.files)?;
        if now != read {
            folders = now;
            edit(&mut folders)?;
            claim.keep_out(&folders, check)?;
        }
        let (_, opened) = self.open_index(&task.files);
        let shown = folders.iter().map(|folder| folder.to_string_lossy());
        let shown = shown.map(|folder| Value::from(folder.into_owned()));
        let mut value = serde_json::Map::new();
        value.insert("folders".to_owned(), shown.collect());
        let text = crate::setting::text(value, SETTING_FORMAT);
        claim.replace(task, text.as_bytes())?;
        Ok(overview(&folders, &opened))
    }

    /// 見るフォルダをすべて調べて、索引を置き換える。長くかかりうる。返すのは、ヘッダーを読んだファイルの数と、
    /// 置き換えた瞬間の設定と索引。
    ///
    /// 前の索引と見た目 ([`Stamp`]) の同じファイルは、開かない。
    ///
    /// 結果が本当になる瞬間は 1 つ: 設定と索引の両方を排他して、調べ始めたときのままだと確かめ、置き換える直前。
    /// それまでにやめると言われるか、ほかの誰か (別のプロセスも) が先に変えていれば、何も変えない。
    ///
    /// # Errors
    ///
    /// やめると言われたとき、調べているあいだに見るフォルダか索引が変わったとき ([`SoundError::Overtaken`])、
    /// 設定を読めないとき、索引を書けないとき。前の索引は、そのまま。
    pub fn scan<F: Files>(&self, task: &Task<'_, F>) -> Result<(u64, Overview), SoundError> {
        let folders = self.listed(&task.files)?;
        let (stamp, before) = self.open_index(&task.files);
        let before = before.ok();
        let walk::Scanned { encoded, read } = walk::scan(task, &folders, before.as_deref())?;
        // フォルダを見るのは、排他の前に 1 度だけ。答えないフォルダを、排他したまま待つと、外すこともできなくなる。
        let ids = ids_of(&folders);
        let outside = Check::Known(&ids);
        // 排他は、いつもこの順。設定も押さえるのは、比べてから置き換えるまでに、フォルダが変わらないように。
        let _setting = self.setting.claim(task, &folders, outside)?;
        let index = self.index.claim(task, &folders, outside)?;
        let digest = |index: &Arc<index::Opened>| index.digest().clone();
        let started_from = before.as_ref().map(digest);
        let unmoved = index.stamp() == stamp || {
            // 同じ中身を書き直しただけなら、同じ索引。
            let now = self.open_index(&task.files).1.ok();
            started_from.is_some() && now.as_ref().map(digest) == started_from
        };
        if self.listed(&task.files)? != folders || !unmoved {
            return Err(SoundError::Overtaken);
        }
        if started_from.as_ref() == Some(&encoded.digest) {
            if !task.progress.commit() {
                return Err(SoundError::Cancelled);
            }
        } else {
            match index.replace(task, &encoded.bytes) {
                // 電源が切れて前の索引に戻っても、困らない。
                Ok(()) | Err(OwnError::File(FileError::NotDurable { .. })) => {}
                Err(error) => return Err(error.into()),
            }
        }
        let state = IndexState::Ready(encoded.sounds);
        Ok((read, overview_of(&folders, &encoded.roots, state)))
    }

    /// 見るフォルダと、索引の状態。
    ///
    /// # Errors
    ///
    /// 設定が読めないとき。
    pub fn overview(&self) -> Result<Overview, SoundError> {
        let folders = self.folders()?;
        Ok(overview(&folders, &self.open_index(&Disk).1))
    }

    /// 索引から探す。利用者のフォルダには触らない。索引がなければ、何も見つからない ([`Overview::index`] が言う)。
    /// 返すのは、1 ページと、それを探した設定と索引。
    ///
    /// # Errors
    ///
    /// 探し方がおかしいとき、続きを頼まれて、前のページのときと違うとき ([`SoundError::Moved`])、設定が読めないとき、
    /// やめると言われたとき。
    pub fn search(
        &self,
        query: &Query,
        progress: &Progress,
    ) -> Result<(Page, Overview), SoundError> {
        let folders = self.folders()?;
        let ready = search::Ready::check(query)?;
        let (_, opened) = self.open_index(&Disk);
        let page = ready.page(opened.as_deref().ok(), &folders, progress)?;
        Ok((page, overview(&folders, &opened)))
    }

    /// 見つけた音 `path` の、波形の絵。`seen` は、並べたときのしるし: いまもそのファイルのときだけ、見せる。
    /// 初めてなら、音を終わりまで読むので、長くかかりうる。作ったものは控える ([`kept`])。
    ///
    /// # Errors
    ///
    /// 音がない・変わった・手元にない・読めないとき、設定が読めないとき、やめると言われたとき。
    pub fn outline<F: Files>(
        &self,
        task: &Task<'_, F>,
        path: &Path,
        seen: &Token,
    ) -> Result<(Outline, Overview), SoundError> {
        self.listed_sound(task, path, seen, outlines::outline)
    }

    /// 見つけた音 `path` の、推定したテンポ。ほかは [`Self::outline`] と同じ。
    ///
    /// # Errors
    ///
    /// [`Self::outline`] と同じ。テンポが分からないことは、誤りではない ([`Tempo::beat`])。
    pub fn tempo<F: Files>(
        &self,
        task: &Task<'_, F>,
        path: &Path,
        seen: &Token,
    ) -> Result<(Tempo, Overview), SoundError> {
        self.listed_sound(task, path, seen, tempos::tempo)
    }

    /// 見つけた音 `path` を開き、`look` の答えを、いまもそのファイルのときだけ返す。
    fn listed_sound<F: Files, T>(
        &self,
        task: &Task<'_, F>,
        path: &Path,
        seen: &Token,
        look: impl FnOnce(&Task<'_, F>, &Original, &Token, &Own, &[PathBuf]) -> Result<T, OwnError>,
    ) -> Result<(T, Overview), SoundError> {
        let folders = self.listed(&task.files)?;
        let sound = Original::listed(task.progress, path, seen).map_err(|error| {
            if task.progress.is_cancelled() {
                return SoundError::Cancelled;
            }
            error.into()
        })?;
        let made = look(task, &sound, seen, &self.index, &folders)?;
        // 控えから出したときも、控えているあいだに変わったときも: 見せるのは、いまもそのファイルのときだけ。
        still_listed(path, seen)?;
        if !task.progress.commit() {
            return Err(SoundError::Cancelled);
        }
        let (_, opened) = self.open_index(&task.files);
        Ok((made, overview(&folders, &opened)))
    }

    /// 索引を開く。使えなければ、その状態。いまあるファイルの見た目も返す。
    ///
    /// 読むあいだは、錠を持たない: 答えない読み込みが 1 つあっても、ほかのスレッドは、自分で読んで先へ進む。
    fn open_index<F: Files>(&self, files: &F) -> (Option<Stamp>, Opening) {
        let (file, stamp) = match self.index.find() {
            Ok(Some(found)) => found,
            Ok(None) => return (None, Err(IndexState::Missing)),
            Err(problem) => return (None, Err(IndexState::Damaged(problem))),
        };
        let kept = || self.opened.lock().unwrap_or_else(PoisonError::into_inner);
        {
            let mut kept = kept();
            if let Some((_, index)) = kept.as_ref().filter(|(seen, _)| *seen == stamp) {
                return (Some(stamp), Ok(Arc::clone(index)));
            }
            // 新しいものを読む前に、前のものを手放す。
            *kept = None;
        }
        let index = index::read(files, file).map(Arc::new);
        // 読むあいだに替わっていたら、覚えない: 次に開くときに、いまのものを読む。
        let current = matches!(self.index.find(), Ok(Some((_, now))) if now == stamp);
        if let (Ok(index), true) = (&index, current) {
            *kept() = Some((stamp, Arc::clone(index)));
        }
        (Some(stamp), index)
    }
}

/// 索引を開いた結果。使えなければ、その状態。
type Opening = Result<Arc<index::Opened>, IndexState>;

fn overview(folders: &[PathBuf], opened: &Opening) -> Overview {
    match opened {
        Ok(index) => {
            let state = IndexState::Ready(index.sounds().len());
            overview_of(folders, index.roots(), state)
        }
        Err(state) => overview_of(folders, &[], state.clone()),
    }
}

/// `folders` を、索引にあるフォルダ `roots` と合わせて言う。
fn overview_of(folders: &[PathBuf], roots: &[Root], index: IndexState) -> Overview {
    let state = |path: &PathBuf| {
        let found = roots.iter().find(|root| root.path == *path);
        found.map_or(FolderState::Unscanned, |found| match &found.missing {
            Some(why) => {
                let why = Unread {
                    text: why.clone(),
                    code: found.code,
                };
                FolderState::Missing(why, found.tally.clone())
            }
            None => FolderState::Scanned(found.tally.clone()),
        })
    };
    let listed = folders.iter().map(|path| Folder {
        path: path.clone(),
        state: state(path),
    });
    Overview {
        folders: listed.collect(),
        index,
    }
}

/// aoto が書く形の絶対パスか: `..`・`.`・重なった `/`・うしろの `/` がない。
fn is_plain(path: &Path) -> bool {
    let plain = |part| matches!(part, Component::RootDir | Component::Normal(_));
    let same: PathBuf = path.components().collect();
    path.is_absolute() && path.components().all(plain) && same.as_os_str() == path.as_os_str()
}

/// 索引に書いてある場所が、根のフォルダの中のものか。
fn is_inside(path: &str) -> bool {
    let mut parts = Path::new(path).components().peekable();
    parts.peek().is_some() && parts.all(|part| matches!(part, Component::Normal(_)))
}
