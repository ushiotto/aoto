//! 索引のファイル: 版の行、音 1 つに 1 行 (並べる順)、フォルダの行、最後に、そこまでの SHA-256 の行。どれも JSON。
//!
//! 索引は、いつでも作り直せる写し。だから、版は上げるだけで、読み替えない。読めないもの・途中で切れたもの・知らない版は、
//! どれも「調べ直しが要る」になる ([`IndexState`])。

use std::fs::File;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};

use super::search::{folded, Last};
use super::{is_inside, Tally, MAX_FOLDERS, MAX_INDEX_BYTES, MAX_SOUNDS};
use crate::assets::Facts;
use crate::identity::Stamp;
use crate::{FileError, Files};

/// 版の行。
const HEAD: &str = "{\"format\":\"aoto-sound-index\",\"version\":1}\n";
/// 版の違う索引にも共通の、頭の部分。
const KIND: &str = "{\"format\":\"aoto-sound-index\",\"version\":";

/// 索引が使えるか。使えない理由がどれでも、調べ直せばよい。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IndexState {
    /// 使える。中身は、音の数。
    Ready(usize),
    /// まだない。
    Missing,
    /// 読めない・壊れている (理由つき)。
    Damaged(String),
    /// 別の版の aoto が書いた。
    OtherVersion,
}

/// 音として使えない理由。取り込みが断る理由と同じ。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Problem {
    /// WAV ではない・途中で切れている・ヘッダーが中身と合わない。
    Broken,
    /// aoto が読めない符号化。
    Unsupported,
    /// 大きさ・チャンネル数・レート・長さが、aoto の範囲の外。
    OutOfRange,
    /// 開けない・読めない。
    Unreadable,
    /// 音より前に、小さいチャンクが多すぎて、調べるのをあきらめた。取り込めるかもしれない。
    GaveUp,
}

/// ファイルの見た目。ボリュームの番号は、つなぎ直すと変わるので入れない。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Mark {
    inode: u64,
    pub(super) bytes: u64,
    modified: (i64, i64),
    changed: (i64, i64),
}

impl Mark {
    pub(super) fn of(stamp: &Stamp) -> Self {
        let [modified, changed] = stamp.times();
        Self {
            inode: stamp.file().1,
            bytes: stamp.bytes(),
            modified,
            changed,
        }
    }

    /// しるしにするための、決まった並びのバイト。
    pub(super) fn bytes_of(&self) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(48);
        for number in [self.inode, self.bytes] {
            bytes.extend(number.to_le_bytes());
        }
        for (seconds, nanos) in [self.modified, self.changed] {
            bytes.extend(seconds.to_le_bytes());
            bytes.extend(nanos.to_le_bytes());
        }
        bytes
    }
}

/// 音 1 つ。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Entry {
    /// 根のフォルダの番号 ([`Tail::folders`] の、0 からの位置)。
    #[serde(rename = "f")]
    pub(super) folder: usize,
    /// 根のフォルダからの場所。
    #[serde(rename = "p")]
    pub(super) path: Box<str>,
    #[serde(rename = "m")]
    pub(super) mark: Mark,
    #[serde(rename = "s")]
    pub(super) sound: Result<Shape, Problem>,
}

/// 音の形。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Shape {
    #[serde(rename = "c")]
    pub(super) channels: u16,
    #[serde(rename = "r")]
    pub(super) rate: u32,
    #[serde(rename = "n")]
    pub(super) frames: u64,
}

impl From<Facts> for Shape {
    fn from(facts: Facts) -> Self {
        Self {
            channels: facts.channels,
            rate: facts.sample_rate,
            frames: facts.frames,
        }
    }
}

impl Entry {
    /// ファイルの名前。
    pub(super) fn name(&self) -> &str {
        self.path.rsplit('/').next().unwrap_or(&self.path)
    }
}

/// 調べたフォルダ。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Root {
    pub(super) path: PathBuf,
    /// 読めなかったなら、その理由。音は、その前に調べたときのもの。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) missing: Option<String>,
    /// 読めなかったのが、OS に断られたからなら、その番号。前の aoto が書いた索引にはない。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) code: Option<i32>,
    pub(super) tally: Tally,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Tail {
    folders: Vec<Root>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Seal {
    sha256: String,
}

/// 開いた索引。
#[derive(Debug)]
pub(super) struct Opened {
    roots: Vec<Root>,
    entries: Vec<Entry>,
    /// 探す相手 (根のフォルダの中の場所) を、比べる形にしたもの。`entries` と同じ並び。
    hay: Vec<Box<str>>,
    /// 根のフォルダの名前を、比べる形にしたもの。`roots` と同じ並び: 音ごとには持たない。
    labels: Vec<String>,
    digest: String,
    /// 索引を手放せば、一緒になくなる。
    last: Last,
}

impl Opened {
    /// 中身の指紋。同じなら、同じ索引。
    pub(super) fn digest(&self) -> &String {
        &self.digest
    }

    pub(super) fn sounds(&self) -> &[Entry] {
        &self.entries
    }

    /// 位置 `row` の音。
    pub(super) fn entry(&self, row: u32) -> Option<&Entry> {
        self.entries.get(usize::try_from(row).ok()?)
    }

    /// この索引を、最後に探したときのもの。
    pub(super) fn last(&self) -> &Last {
        &self.last
    }

    /// 音と、その探す相手。並べる順。
    pub(super) fn rows(&self) -> impl Iterator<Item = (&Entry, Hay<'_>)> {
        self.entries.iter().zip(&self.hay).map(|(entry, path)| {
            let label = self.labels.get(entry.folder);
            let label = label.map_or("", String::as_str);
            (entry, Hay { label, path })
        })
    }

    pub(super) fn root(&self, entry: &Entry) -> Option<&Root> {
        self.roots.get(entry.folder)
    }

    pub(super) fn folder(&self, path: &Path) -> Option<&Root> {
        self.roots.iter().find(|root| root.path == path)
    }

    pub(super) fn roots(&self) -> &[Root] {
        &self.roots
    }
}

/// 音 1 つの、探す相手: `<根のフォルダの名前>/<その中の場所>`。つなげずに持つ。
#[derive(Debug, Clone, Copy)]
pub(super) struct Hay<'a> {
    label: &'a str,
    path: &'a str,
}

impl Hay<'_> {
    /// つなげたものに、`word` が含まれるか。
    pub(super) fn contains(&self, word: &str) -> bool {
        let across = || {
            let mut slashes = word.match_indices('/');
            slashes.any(|(at, _)| {
                let (before, after) = word.split_at(at);
                let after = after.strip_prefix('/').unwrap_or_default();
                self.label.ends_with(before) && self.path.starts_with(after)
            })
        };
        self.path.contains(word) || self.label.contains(word) || across()
    }
}

/// 書く形にした索引。
#[derive(Debug)]
pub(super) struct Encoded {
    pub(super) bytes: Vec<u8>,
    pub(super) digest: String,
    pub(super) roots: Vec<Root>,
    /// 入れた音の数。
    pub(super) sounds: usize,
}

/// 並べる順にして、書く形にする。上限を超えたぶんは入れず、そのフォルダの数 ([`Tally::omitted`]) に足す。
pub(super) fn encode(roots: Vec<Root>, entries: Vec<Entry>) -> Result<Encoded, FileError> {
    let room = Room {
        sounds: MAX_SOUNDS,
        bytes: MAX_INDEX_BYTES - TAIL_ROOM,
        hay: MAX_HAY_BYTES,
    };
    encode_within(roots, entries, room)
}

/// フォルダの行と指紋の行のために空けておくバイト数。フォルダは [`MAX_FOLDERS`] まで、場所と理由の長さには OS の上限がある。
const TAIL_ROOM: u64 = 4 * 1024 * 1024;

/// 読めなかった場所を、いくつまで名前で言うか。
pub(super) const SHOWN_UNREADABLE: usize = 5;

/// 索引に書いてある 1 つの場所・理由の長さの上限 (バイト)。名前は 765 バイトまでで、入れ子は [`super::MAX_DEPTH`] までなので、
/// 調べて見つかるものは、どれも入る。
const MAX_TEXT_BYTES: usize = 64 * 1024;

/// 開いた索引が持つ、探す相手の長さの合計の上限 (バイト)。
const MAX_HAY_BYTES: u64 = 64 * 1024 * 1024;

/// 索引に、あとどれだけ入るか。
#[derive(Debug, Clone, Copy)]
struct Room {
    sounds: usize,
    bytes: u64,
    hay: u64,
}

impl Room {
    /// 長さ `line` の行と、長さ `hay` の探す相手を 1 つ入れた残り。入らなければ `None`。
    fn without(self, line: usize, hay: usize) -> Option<Self> {
        Some(Self {
            sounds: self.sounds.checked_sub(1)?,
            bytes: self.bytes.checked_sub(line as u64)?,
            hay: self.hay.checked_sub(hay as u64)?,
        })
    }
}

/// `entry` の行。
fn row(entry: &Entry) -> Result<Vec<u8>, FileError> {
    let mut line = serde_json::to_vec(entry).map_err(FileError::Encode)?;
    line.push(b'\n');
    Ok(line)
}

fn encode_within(
    mut roots: Vec<Root>,
    mut entries: Vec<Entry>,
    mut room: Room,
) -> Result<Encoded, FileError> {
    // 名前の順。同じ名前なら、フォルダの順 (足した順)、場所の順。どの 2 つも、同じにはならない。
    entries.sort_by_cached_key(|entry| (folded(entry.name()), entry.folder, entry.path.clone()));
    let mut fits = |entry: &Entry, line: &[u8]| {
        let left = room.without(line.len(), folded(&entry.path).len());
        room = left.unwrap_or(room);
        left.is_some()
    };
    let is_missing = |roots: &[Root], entry: &Entry| {
        let within = roots.get(entry.folder);
        within.is_some_and(|root| root.missing.is_some())
    };
    // 読めなかったフォルダの、前の索引にあった音が先。新しく見つけた音の数で、消えることはない。
    let mut kept = Vec::with_capacity(entries.len());
    for entry in &entries {
        kept.push(is_missing(&roots, entry) && fits(entry, &row(entry)?));
    }
    let mut bytes = HEAD.as_bytes().to_vec();
    let mut sounds = 0;
    for (entry, kept) in entries.iter().zip(kept) {
        let mut line = row(entry)?;
        if kept || (!is_missing(&roots, entry) && fits(entry, &line)) {
            bytes.append(&mut line);
            sounds += 1;
        } else if let Some(root) = roots.get_mut(entry.folder) {
            let tally = &mut root.tally;
            tally.omitted += 1;
            tally.files = tally.files.saturating_sub(1);
            if let Err(problem) = entry.sound {
                tally.unusable = tally.unusable.saturating_sub(1);
                if problem == Problem::GaveUp {
                    tally.gave_up = tally.gave_up.saturating_sub(1);
                }
            }
        }
    }
    let tail = Tail { folders: roots };
    serde_json::to_writer(&mut bytes, &tail).map_err(FileError::Encode)?;
    bytes.push(b'\n');
    let digest = digest(&bytes);
    let seal = Seal {
        sha256: digest.clone(),
    };
    serde_json::to_writer(&mut bytes, &seal).map_err(FileError::Encode)?;
    bytes.push(b'\n');
    Ok(Encoded {
        bytes,
        digest,
        roots: tail.folders,
        sounds,
    })
}

fn digest(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    let mut text = String::with_capacity(64);
    for byte in Sha256::digest(bytes) {
        let _ = write!(text, "{byte:02x}");
    }
    text
}

/// `head` で始まるファイルが、aoto の索引か (版が違っても、壊れていても)。空のものは、なくなるものがないので、置き換えてよい。
pub(super) fn is_ours(head: &[u8]) -> bool {
    head.is_empty() || head.starts_with(KIND.as_bytes())
}

/// 索引を読む。
pub(super) fn read<F: Files>(files: &F, mut file: File) -> Result<Opened, IndexState> {
    let mut bytes = Vec::new();
    let mut buffer = vec![0; 256 * 1024];
    while bytes.len() as u64 <= MAX_INDEX_BYTES {
        let read = files.read(&mut file, &mut buffer);
        let read = read.map_err(|error| IndexState::Damaged(error.to_string()))?;
        match buffer.get(..read) {
            Some(read) if !read.is_empty() => bytes.extend_from_slice(read),
            _ => break,
        }
    }
    decode(&bytes)
}

fn decode(bytes: &[u8]) -> Result<Opened, IndexState> {
    let damaged = |problem: &str| IndexState::Damaged(problem.to_owned());
    if bytes.len() as u64 > MAX_INDEX_BYTES {
        return Err(damaged("it is longer than aoto writes"));
    }
    let text = std::str::from_utf8(bytes).map_err(|_| damaged("it is not text"))?;
    let Some(body) = text.strip_prefix(HEAD) else {
        return Err(if text.starts_with(KIND) {
            IndexState::OtherVersion
        } else {
            damaged("it is not an index of sounds")
        });
    };
    let cut = || damaged("it is cut short or was changed");
    let sealed = text.strip_suffix('\n').ok_or_else(cut)?;
    let at = sealed.rfind('\n').ok_or_else(cut)? + 1;
    let (content, seal) = text.split_at_checked(at).ok_or_else(cut)?;
    let seal: Seal = serde_json::from_str(seal).map_err(|_| cut())?;
    if digest(content.as_bytes()) != seal.sha256 {
        return Err(cut());
    }
    // ここから先が合わないのは、aoto の誤りか、わざと作られたもの。
    let wrong = || damaged("its content is not what aoto writes");
    let body = body
        .get(..content.len() - HEAD.len())
        .and_then(|body| body.strip_suffix('\n'))
        .ok_or_else(wrong)?;
    let (rows, tail) = body.rsplit_once('\n').unwrap_or(("", body));
    let Tail { folders: roots } = serde_json::from_str(tail).map_err(|_| wrong())?;
    if roots.len() > MAX_FOLDERS || !roots.iter().all(is_written_root) {
        return Err(wrong());
    }
    let labels = roots.iter().map(|root| folded(&label(&root.path)));
    let labels: Vec<String> = labels.collect();
    let mut entries = Vec::new();
    let mut room = MAX_HAY_BYTES;
    let mut hay = Vec::new();
    for row in rows.lines() {
        let entry: Entry = serde_json::from_str(row).map_err(|_| wrong())?;
        let fits = entry.path.len() <= MAX_TEXT_BYTES && entries.len() < MAX_SOUNDS;
        if !fits || entry.folder >= labels.len() || !is_inside(&entry.path) {
            return Err(wrong());
        }
        let path = folded(&entry.path).into_boxed_str();
        room = room.checked_sub(path.len() as u64).ok_or_else(wrong)?;
        hay.push(path);
        entries.push(entry);
    }
    Ok(Opened {
        roots,
        entries,
        hay,
        labels,
        digest: seal.sha256,
        last: Last::default(),
    })
}

/// 根のフォルダの、探す相手にする名前。
fn label(root: &Path) -> String {
    let name = root.file_name().map(std::ffi::OsStr::to_string_lossy);
    name.map_or_else(String::new, std::borrow::Cow::into_owned)
}

/// aoto が書く長さと形の、フォルダの行か。
fn is_written_root(root: &Root) -> bool {
    let short = |text: &str| text.len() <= MAX_TEXT_BYTES;
    let unreadable = &root.tally.unreadable_first;
    root.path.is_absolute()
        && root.path.to_str().is_some_and(short)
        && root.missing.as_deref().is_none_or(short)
        && unreadable.len() <= SHOWN_UNREADABLE
        && unreadable.iter().all(|at| short(at))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(folder: usize, path: &str) -> Entry {
        let stamp = Stamp::of(&std::fs::metadata(env!("CARGO_MANIFEST_DIR")).expect("a folder"));
        Entry {
            folder,
            path: path.into(),
            mark: Mark::of(&stamp),
            sound: Err(Problem::Broken),
        }
    }

    fn root(path: &str, missing: bool, files: u64) -> Root {
        Root {
            path: path.into(),
            missing: missing.then(|| "it is gone".to_owned()),
            code: None,
            tally: Tally {
                files,
                unusable: files,
                ..Tally::default()
            },
        }
    }

    const PLENTY: Room = Room {
        sounds: 100,
        bytes: 1 << 20,
        hay: 1 << 20,
    };

    fn paths(encoded: &Encoded) -> Vec<String> {
        let opened = decode(&encoded.bytes).expect("whole");
        let paths = opened.sounds().iter().map(|entry| entry.path.to_string());
        paths.collect()
    }

    /// 上限に達していても、いまは読めないフォルダの、前からあった音は残る。入らないのは、新しいほう。
    #[test]
    fn the_sounds_of_a_missing_folder_stay_whichever_limit_is_reached() {
        let roots = || vec![root("/A", false, 2), root("/B", true, 1)];
        let entries = || vec![entry(0, "a.wav"), entry(0, "err.wav"), entry(1, "z.wav")];
        let line = row(&entry(0, "err.wav")).expect("row").len() as u64;
        for room in [
            Room {
                sounds: 2,
                ..PLENTY
            },
            Room {
                bytes: 2 * line,
                ..PLENTY
            },
            Room { hay: 12, ..PLENTY },
        ] {
            let encoded = encode_within(roots(), entries(), room).expect("encode");
            assert_eq!(paths(&encoded), ["a.wav", "z.wav"], "{room:?}");
            assert_eq!(encoded.sounds, 2);
            let tallies = encoded.roots.iter().map(|root| &root.tally);
            let tallies: Vec<_> = tallies
                .map(|it| (it.files, it.unusable, it.omitted))
                .collect();
            assert_eq!(tallies, [(1, 1, 1), (1, 1, 0)]);
        }
        let encoded = encode_within(roots(), entries(), PLENTY).expect("encode");
        assert_eq!(paths(&encoded), ["a.wav", "err.wav", "z.wav"]);
    }

    /// 小さい索引が、開くと大きくなることはない: 長い場所は断り、根のフォルダの名前は 1 度だけ持つ。
    #[test]
    fn a_small_index_cannot_grow_when_it_is_opened() {
        let refused = |roots: Vec<Root>, entries: Vec<Entry>| {
            let encoded = encode_within(roots, entries, PLENTY).expect("encode");
            matches!(decode(&encoded.bytes), Err(IndexState::Damaged(_)))
        };
        let long = "x".repeat(MAX_TEXT_BYTES + 1);
        let one = || vec![entry(0, "a.wav")];
        assert!(!refused(vec![root("/A", false, 1)], one()));
        assert!(refused(vec![root(&format!("/{long}"), false, 1)], one()));
        assert!(refused(vec![root("/A", false, 1)], vec![entry(0, &long)]));
        let why = Root {
            missing: Some(long.clone()),
            ..root("/A", true, 1)
        };
        assert!(refused(vec![why], one()));
        for unreadable_first in [
            vec![long.clone()],
            vec!["a".to_owned(); SHOWN_UNREADABLE + 1],
        ] {
            let mut odd = root("/A", false, 1);
            odd.tally.unreadable_first = unreadable_first;
            assert!(refused(vec![odd], one()));
        }

        // 根の名前は、音の数だけ写さない。
        let label = "L".repeat(1000);
        let entries = (0..50).map(|at| entry(0, &format!("{at}.wav"))).collect();
        let roots = vec![root(&format!("/{label}"), false, 50)];
        let encoded = encode_within(roots, entries, PLENTY).expect("encode");
        let opened = decode(&encoded.bytes).expect("whole");
        let held: usize = opened.hay.iter().map(|hay| hay.len()).sum();
        assert!(held < 50 * 10, "{held}");
        assert!(opened
            .rows()
            .all(|(_, hay)| hay.contains(&label.to_lowercase())));
    }

    /// 根の名前とその中の場所を、つなげて探したのと同じ答え。
    #[test]
    fn a_word_is_found_across_the_folder_and_the_path_in_it() {
        let hay = Hay {
            label: "drum kit",
            path: "kicks/a/b.wav",
        };
        let whole = format!("{}/{}", hay.label, hay.path);
        for start in 0..whole.len() {
            for end in start + 1..=whole.len() {
                let word = whole.get(start..end).expect("ascii");
                assert!(hay.contains(word), "{word}");
            }
        }
        for word in ["kit/a", "drum/kicks", "kitkicks", "//", "t/k/", "/kicks/b"] {
            assert_eq!(hay.contains(word), whole.contains(word), "{word}");
        }
    }
}
