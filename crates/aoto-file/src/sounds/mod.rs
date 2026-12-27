//! 利用者の音のフォルダ: どこを見るか ([`SoundHome::folders`])、何があったか (索引)、名前で探す ([`SoundHome::search`])。
//!
//! ```text
//! ~/Library/Application Support/dev.aoto.app/sounds.json   見るフォルダ (設定)
//! ~/Library/Caches/dev.aoto.app/sounds.index               最後に調べ終えたときの索引 (消えてもよい)
//! ```
//!
//! # 決まり
//!
//! - **利用者のフォルダは、読むだけ。** 触るのは `source` の `Source` だけで、書く・名前を変える・消す口を持たない。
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

mod index;
mod search;
mod source;
mod walk;

use std::ffi::OsString;
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest as _, Sha256};

use crate::assets::Task;
use crate::identity::Stamp;
use crate::{FileError, Files, Progress};

pub use index::{IndexState, Problem};
pub use search::{Page, Query, Sound, DEFAULT_PAGE, MAX_PAGE};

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
    #[error("{}: the setting for the sound folders cannot be used ({problem}). Nothing was changed. Repair or remove that file", path.display())]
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
    /// 続きを頼まれたが、索引・フォルダ・探し方のどれかが、前のページのときと違う。
    #[error("the sounds were scanned again, or the folders or the search changed, since the page before this one, so the next page would skip or repeat sounds. Start the search again without --after")]
    Moved,
    #[error("the scan was cancelled. The index before it is still in use")]
    Cancelled,
    #[error(transparent)]
    File(#[from] FileError),
}

/// 並べた音のしるし: どの場所の、どのファイルの、いつの中身か。比べるだけのもの。
///
/// ボリュームの番号は入れない (つなぎ直すと変わる)。長さと時刻まで元どおりに書き換えられたことは、分からない。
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
        hasher.update(path.as_os_str().as_encoded_bytes());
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

/// 見るフォルダの、いまの索引での状態。いまのディスクは見ていない。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FolderState {
    /// まだ調べていない。
    Unscanned,
    /// 調べてある。
    Scanned(Tally),
    /// 最後に調べたとき、読めなかった (理由つき)。音は、その前に調べたときのもの。
    Missing(String, Tally),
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
    setting: PathBuf,
    index: PathBuf,
    opened: Arc<Mutex<Option<Kept>>>,
}

/// 同じ場所なら、同じもの (開いた索引は、写しにすぎない)。
impl PartialEq for SoundHome {
    fn eq(&self, other: &Self) -> bool {
        (&self.setting, &self.index) == (&other.setting, &other.index)
    }
}

impl Eq for SoundHome {}

impl SoundHome {
    /// 設定も索引も、フォルダ `folder` に置く (環境変数で選んだとき、テスト)。
    #[must_use]
    pub fn at(folder: &Path) -> Self {
        Self::of(folder.join("sounds.json"), folder.join("sounds.index"))
    }

    fn of(setting: PathBuf, index: PathBuf) -> Self {
        Self {
            setting,
            index,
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
        let library = absolute("HOME", home)?.join("Library");
        Ok(Self::of(
            library.join("Application Support/dev.aoto.app/sounds.json"),
            library.join("Caches/dev.aoto.app/sounds.index"),
        ))
    }

    /// 見るフォルダ。足した順。
    ///
    /// # Errors
    ///
    /// 設定が読めないとき: ないことにすると、次に足したときに、書いてあったものを消してしまう。
    pub fn folders(&self) -> Result<Vec<PathBuf>, SoundError> {
        let wrong = |problem: &str| SoundError::Setting {
            path: self.setting.clone(),
            problem: problem.to_owned(),
        };
        let value = crate::setting::read(&self.setting, SETTING_FORMAT);
        let Some(value) = value.map_err(|problem| wrong(&problem))? else {
            return Ok(Vec::new());
        };
        let listed = value.get("folders").and_then(Value::as_array);
        let listed = listed.ok_or_else(|| wrong("it has no list of folders"))?;
        let folders = listed.iter().map(|folder| {
            let folder = folder.as_str().map(PathBuf::from);
            folder.filter(|folder| folder.is_absolute())
        });
        let folders: Option<Vec<PathBuf>> = folders.collect();
        folders
            .filter(|folders| folders.len() <= MAX_FOLDERS)
            .ok_or_else(|| wrong("its list of folders is not one that aoto writes"))
    }

    /// `path` のフォルダを、見るフォルダに足す。リンクは、ここで 1 度だけたどり、行き着いた場所を書く。調べはしない。
    ///
    /// # Errors
    ///
    /// フォルダではないとき、もうあるとき、ほかの見るフォルダと入れ子になるとき、多すぎるとき、設定を読めない・書けないとき。
    pub fn add<F: Files>(&self, task: &Task<'_, F>, path: &Path) -> Result<PathBuf, SoundError> {
        let refused = |problem: &str| SoundError::NotAFolder {
            path: path.to_owned(),
            problem: problem.to_owned(),
        };
        if !path.is_absolute() {
            return Err(refused("the path is not absolute"));
        }
        let found = std::fs::canonicalize(path).map_err(|error| refused(&error.to_string()))?;
        if !found.is_dir() {
            return Err(refused("it is not a folder"));
        }
        if found.to_str().is_none() {
            return Err(refused("its name is not text"));
        }
        self.change(task, |folders| {
            for other in folders.iter() {
                if *other == found {
                    return Err(SoundError::Listed {
                        path: found.clone(),
                    });
                }
                if other.starts_with(&found) || found.starts_with(other) {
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
            Ok(())
        })?;
        Ok(found)
    }

    /// `path` を、見るフォルダから外す。フォルダにも、その中のものにも触らない (もうなくてもよい)。
    ///
    /// # Errors
    ///
    /// 見るフォルダにないとき、設定を読めない・書けないとき。
    pub fn remove<F: Files>(&self, task: &Task<'_, F>, path: &Path) -> Result<(), SoundError> {
        // うしろの `/` や `.` の違いは、同じ場所。
        let wanted: PathBuf = path.components().collect();
        self.change(task, |folders| {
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
        edit: impl Fn(&mut Vec<PathBuf>) -> Result<(), SoundError>,
    ) -> Result<(), SoundError> {
        edit(&mut self.folders()?)?;
        crate::setting::change(task, &self.setting, SETTING_FORMAT, || {
            let mut folders = self.folders()?;
            edit(&mut folders)?;
            let folders = folders.iter().map(|folder| folder.to_string_lossy());
            let folders = folders.map(|folder| Value::from(folder.into_owned()));
            let mut value = serde_json::Map::new();
            value.insert("folders".to_owned(), folders.collect());
            Ok(value)
        })
    }

    /// 見るフォルダをすべて調べて、索引を置き換える。長くかかりうる。返すのは、ヘッダーを読んだファイルの数。
    ///
    /// 前の索引と見た目 ([`Stamp`]) の同じファイルは、開かない。
    ///
    /// # Errors
    ///
    /// やめると言われたとき、設定を読めないとき、索引を書けないとき。前の索引は、そのまま。
    pub fn scan<F: Files>(&self, task: &Task<'_, F>) -> Result<u64, SoundError> {
        let folders = self.folders()?;
        let before = self.open_index().ok();
        let scanned = walk::scan(task, &folders, before.as_deref())?;
        let same = |before: &Arc<index::Opened>| *before.digest() == scanned.digest;
        if !before.as_ref().is_some_and(same) {
            index::write(task, &self.index, &scanned.bytes)?;
        }
        Ok(scanned.read)
    }

    /// 見るフォルダと、索引の状態。
    ///
    /// # Errors
    ///
    /// 設定が読めないとき。
    pub fn overview(&self) -> Result<Overview, SoundError> {
        let folders = self.folders()?;
        let opened = self.open_index();
        let state = |path: &PathBuf| {
            let found = opened.as_ref().ok().and_then(|index| index.folder(path));
            found.map_or(FolderState::Unscanned, |found| match &found.missing {
                Some(why) => FolderState::Missing(why.clone(), found.tally.clone()),
                None => FolderState::Scanned(found.tally.clone()),
            })
        };
        let listed = folders.iter().map(|path| Folder {
            path: path.clone(),
            state: state(path),
        });
        Ok(Overview {
            folders: listed.collect(),
            index: opened.as_ref().map_or_else(Clone::clone, |index| {
                IndexState::Ready(index.sounds().len())
            }),
        })
    }

    /// 索引から探す。利用者のフォルダには触らない。索引がなければ、何も見つからない ([`Overview::index`] が言う)。
    ///
    /// # Errors
    ///
    /// 探し方がおかしいとき、続きを頼まれて、前のページのときと違うとき ([`SoundError::Moved`])、設定が読めないとき、
    /// やめると言われたとき。
    pub fn search(&self, query: &Query, progress: &Progress) -> Result<Page, SoundError> {
        let folders = self.folders()?;
        let ready = search::Ready::check(query)?;
        ready.page(self.open_index().ok().as_deref(), &folders, progress)
    }

    /// 索引を開く。使えなければ、その状態。
    fn open_index(&self) -> Result<Arc<index::Opened>, IndexState> {
        let mut opened = self.opened.lock().unwrap_or_else(PoisonError::into_inner);
        let (file, stamp) = index::find(&self.index)?;
        if let Some((_, index)) = opened.as_ref().filter(|(seen, _)| *seen == stamp) {
            return Ok(Arc::clone(index));
        }
        // 新しいものを読む前に、前のものを手放す。
        *opened = None;
        let index = Arc::new(index::read(file)?);
        *opened = Some((stamp, Arc::clone(&index)));
        Ok(index)
    }
}

/// 索引に書いてある場所が、根のフォルダの中のものか。
fn is_inside(path: &str) -> bool {
    let mut parts = Path::new(path).components().peekable();
    parts.peek().is_some() && parts.all(|part| matches!(part, Component::Normal(_)))
}
