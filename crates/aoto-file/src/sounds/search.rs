//! 索引から探す。言葉はどれも、フォルダと名前のどこかに含まれること。並びはいつも、名前の順。
//!
//! 合ったものの位置は、開いた索引が、最後の探し方のぶんだけ覚える ([`Matches`])。続きのページは、索引を見直さない。
//!
//! 比べる形は、合成した文字の、大文字と小文字を区別しないもの ([`folded`]): macOS のふつうのボリュームが、同じ名前とみなすもの。

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use icu_normalizer::{ComposingNormalizerBorrowed, DecomposingNormalizerBorrowed};
use sha2::{Digest as _, Sha256};

use super::index::{Entry, Hay, Opened, Problem};
use super::{short, SoundError, Token, MAX_SOUNDS};
use crate::Progress;

/// 1 ページの音の数の上限と、言わなかったときの数。
pub const MAX_PAGE: usize = 500;
pub const DEFAULT_PAGE: usize = 100;
/// 探す言葉の長さ (バイト) と、数の上限。
const MAX_WORDS_BYTES: usize = 1024;
const MAX_WORDS: usize = 32;
/// いくつ見るごとに、やめるかを確かめるか。
const CHECK_EVERY: u32 = 4096;

/// 探し方。
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Query {
    /// 空白で分けた言葉。どれも含むものだけ。空なら、すべて。
    pub words: String,
    /// 長さ (秒)。端を含む。
    pub min_seconds: Option<f64>,
    pub max_seconds: Option<f64>,
    /// サンプリングレート (Hz)。
    pub rate: Option<u32>,
    pub channels: Option<u16>,
    /// 1 ページの数。言わなければ [`DEFAULT_PAGE`]。
    pub limit: Option<usize>,
    /// 前のページの [`Page::next`]。
    pub after: Option<String>,
}

/// 見つけた音 1 つ。索引を作ったときのもの。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sound {
    pub path: PathBuf,
    /// 見るフォルダのうち、どれの中か。
    pub folder: PathBuf,
    pub bytes: u64,
    /// チャンネル数・レート・長さ (フレーム)。使えないなら、その理由。
    pub shape: Result<(u16, u32, u64), Problem>,
    pub seen: Token,
    /// フォルダが、最後に調べたとき読めなかった。
    pub missing: bool,
}

/// 見つけたもの 1 ページ。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Page {
    pub sounds: Vec<Sound>,
    /// 全部のページを合わせた数。
    pub matched: usize,
    /// 続きがあれば、その印 ([`Query::after`])。
    pub next: Option<String>,
}

/// 名前を比べる形にする。
pub(crate) fn folded(text: &str) -> String {
    if text.is_ascii() {
        return text.to_ascii_lowercase();
    }
    let apart = DecomposingNormalizerBorrowed::new_nfd().normalize(text);
    let folded: String = apart.chars().flat_map(fold).collect();
    let nfc = ComposingNormalizerBorrowed::new_nfc();
    nfc.normalize(&folded).into_owned()
}

/// Unicode の case folding (full)。どの 2 文字を同じとみなすかが、`CaseFolding.txt` の C と F と同じになる。
///
/// 大文字にしてから小文字にすると、小文字が 2 つある文字 (`ς` と `σ`) や `ß` と `SS` が、同じになる。もう 1 度くり返すと、
/// 大文字の `ẞ` (小文字は `ß`) も同じになる。`ı` は、大文字が `I` でも、`i` とは別の文字。
fn fold(letter: char) -> impl Iterator<Item = char> {
    let dotless = letter == '\u{131}';
    let folds = (!dotless).then(|| {
        let once = letter.to_uppercase().flat_map(char::to_lowercase);
        let twice = once.flat_map(char::to_uppercase);
        twice.flat_map(char::to_lowercase)
    });
    folds.into_iter().flatten().chain(dotless.then_some(letter))
}

/// ある探し方に合ったもの。
#[derive(Debug)]
struct Matches {
    /// どの索引・フォルダ・探し方のものか ([`Ready::same`])。
    same: String,
    /// 索引の中の位置。並ぶ順。
    rows: Box<[u32]>,
}

/// 最後の探し方に合ったもの。覚えるのは 1 つだけ。
#[derive(Debug, Default)]
pub(super) struct Last(Mutex<Option<Arc<Matches>>>);

impl Last {
    /// 覚えているのが `same` に合ったものなら、それ。
    fn matches(&self, same: &str) -> Option<Arc<Matches>> {
        let last = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        last.as_ref().filter(|last| last.same == same).cloned()
    }

    /// 前の探し方のものに代えて覚える。
    fn keep(&self, matches: Matches) -> Arc<Matches> {
        let matches = Arc::new(matches);
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = Some(Arc::clone(&matches));
        matches
    }
}

/// 確かめた探し方。
pub(super) struct Ready<'a> {
    query: &'a Query,
    words: Vec<String>,
    limit: usize,
}

impl<'a> Ready<'a> {
    pub(super) fn check(query: &'a Query) -> Result<Self, SoundError> {
        let bad = |problem: String| Err(SoundError::BadSearch(problem));
        if query.words.len() > MAX_WORDS_BYTES {
            return bad(format!("the words are longer than {MAX_WORDS_BYTES} bytes"));
        }
        let words: Vec<String> = query.words.split_whitespace().map(folded).collect();
        if words.len() > MAX_WORDS {
            return bad(format!("there are more than {MAX_WORDS} words"));
        }
        for seconds in [query.min_seconds, query.max_seconds].into_iter().flatten() {
            if !seconds.is_finite() || seconds < 0.0 {
                return bad("a length must be 0 seconds or more".to_owned());
            }
        }
        if let (Some(min), Some(max)) = (query.min_seconds, query.max_seconds) {
            if min > max {
                return bad("the shortest length is longer than the longest one".to_owned());
            }
        }
        let limit = query.limit.unwrap_or(DEFAULT_PAGE);
        if !(1..=MAX_PAGE).contains(&limit) {
            return bad(format!("a page holds 1 to {MAX_PAGE} sounds"));
        }
        Ok(Self {
            query,
            words,
            limit,
        })
    }

    /// 1 ページ。`folders` は、いま見るフォルダ: 外したフォルダの音は、索引に残っていても出さない。
    pub(super) fn page(
        &self,
        index: Option<&Opened>,
        folders: &[PathBuf],
        progress: &Progress,
    ) -> Result<Page, SoundError> {
        let after = self.query.after.as_deref();
        let Some(index) = index else {
            return match after {
                Some(_) => Err(SoundError::Moved),
                None => Ok(Page::default()),
            };
        };
        let same = self.same(index, folders);
        let start = match after {
            Some(after) => position(after, &same).ok_or(SoundError::Moved)?,
            None => 0,
        };
        let matches = if let Some(matches) = index.last().matches(&same) {
            matches
        } else {
            let matches = self.matches(index, folders, same.clone(), progress)?;
            index.last().keep(matches)
        };
        let rows = &matches.rows;
        let first = rows.partition_point(|row| *row < start);
        let mut rest = rows.iter().skip(first);
        let shown = rest.by_ref().take(self.limit);
        Ok(Page {
            sounds: shown
                .filter_map(|row| sound(index, index.entry(*row)?))
                .collect(),
            matched: rows.len(),
            next: rest.next().map(|row| format!("{row}-{same}")),
        })
    }

    /// 索引を終わりまで見て、合うものを並べる。
    fn matches(
        &self,
        index: &Opened,
        folders: &[PathBuf],
        same: String,
        progress: &Progress,
    ) -> Result<Matches, SoundError> {
        let listed: Vec<bool> = index
            .roots()
            .iter()
            .map(|root| folders.contains(&root.path))
            .collect();
        let mut rows = Vec::new();
        for (row, (entry, hay)) in (0_u32..).zip(index.rows()) {
            if row.is_multiple_of(CHECK_EVERY) && progress.is_cancelled() {
                return Err(SoundError::Cancelled);
            }
            let shown = listed.get(entry.folder).copied().unwrap_or(false);
            if shown && self.accepts(entry, hay) {
                rows.push(row);
            }
        }
        Ok(Matches {
            same,
            rows: rows.into(),
        })
    }

    fn accepts(&self, entry: &Entry, hay: Hay<'_>) -> bool {
        let Query {
            min_seconds,
            max_seconds,
            rate,
            channels,
            ..
        } = self.query;
        let shaped =
            min_seconds.is_some() || max_seconds.is_some() || rate.is_some() || channels.is_some();
        let fits = match entry.sound {
            Ok(shape) => {
                let seconds = shape.frames as f64 / f64::from(shape.rate.max(1));
                min_seconds.is_none_or(|min| seconds >= min)
                    && max_seconds.is_none_or(|max| seconds <= max)
                    && rate.is_none_or(|rate| shape.rate == rate)
                    && channels.is_none_or(|channels| shape.channels == channels)
            }
            // 形が分からないものは、形で絞ったときには出さない。
            Err(_) => !shaped,
        };
        fits && self.words.iter().all(|word| hay.contains(word))
    }

    /// 続きを頼めるのが、どの索引・フォルダ・探し方か。1 ページの数は、途中で変えてよい。
    fn same(&self, index: &Opened, folders: &[PathBuf]) -> String {
        let mut hasher = Sha256::new();
        let mut add = |part: &[u8]| {
            hasher.update((part.len() as u64).to_le_bytes());
            hasher.update(part);
        };
        add(index.digest().as_bytes());
        add(&(folders.len() as u64).to_le_bytes());
        for folder in folders {
            add(folder.as_os_str().as_encoded_bytes());
        }
        let Query {
            min_seconds,
            max_seconds,
            rate,
            channels,
            ..
        } = self.query;
        let seconds = |it: &Option<f64>| it.map(f64::to_bits);
        let shape = (seconds(min_seconds), seconds(max_seconds), rate, channels);
        add(format!("{shape:?}").as_bytes());
        for word in &self.words {
            add(word.as_bytes());
        }
        short(hasher)
    }
}

/// 続きの印 `after` の指す、索引の中の位置。`same` のものでなければ `None`。
fn position(after: &str, same: &str) -> Option<u32> {
    let (at, of) = after.split_once('-')?;
    let at = at.parse().ok()?;
    let is_inside = usize::try_from(at).is_ok_and(|at| at < MAX_SOUNDS);
    (of == same && is_inside).then_some(at)
}

fn sound(index: &Opened, entry: &Entry) -> Option<Sound> {
    let root = index.root(entry)?;
    let path = root.path.join(Path::new(entry.path.as_ref()));
    let shape = entry.sound;
    Some(Sound {
        seen: Token::from_mark(&path, &entry.mark),
        path,
        folder: root.path.clone(),
        bytes: entry.mark.bytes,
        shape: shape.map(|shape| (shape.channels, shape.rate, shape.frames)),
        missing: root.missing.is_some(),
    })
}
