//! 索引のファイル: 版の行、音 1 つに 1 行 (並べる順)、フォルダの行、最後に、そこまでの SHA-256 の行。どれも JSON。
//!
//! 索引は、いつでも作り直せる写し。だから、版は上げるだけで、読み替えない。読めないもの・途中で切れたもの・知らない版は、
//! どれも「調べ直しが要る」になる ([`IndexState`])。

use std::fs::File;
use std::io::{ErrorKind, Read as _};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};

use super::search::folded;
use super::{is_inside, SoundError, Tally, MAX_FOLDERS, MAX_INDEX_BYTES, MAX_SOUNDS};
use crate::assets::{Facts, Task};
use crate::identity::Stamp;
use crate::save::{folder, lock, replace, resolve, Belief, Target};
use crate::{AssetFolder, FileError, Files};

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
    /// 探す相手 (フォルダの名前と、その中の場所) を、比べる形にしたもの。`entries` と同じ並び。
    hay: Vec<Box<str>>,
    digest: String,
}

impl Opened {
    /// 中身の指紋。同じなら、同じ索引。
    pub(super) fn digest(&self) -> &String {
        &self.digest
    }

    pub(super) fn sounds(&self) -> &[Entry] {
        &self.entries
    }

    /// 音と、その探す相手。並べる順。
    pub(super) fn rows(&self) -> impl Iterator<Item = (&Entry, &str)> {
        self.entries.iter().zip(self.hay.iter().map(AsRef::as_ref))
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

/// 書く形にした索引。
pub(super) struct Encoded {
    pub(super) bytes: Vec<u8>,
    pub(super) digest: String,
}

/// 並べる順にして、書く形にする。上限を超えたぶんは入れず、そのフォルダの数 ([`Tally::omitted`]) に足す。
pub(super) fn encode(mut roots: Vec<Root>, mut entries: Vec<Entry>) -> Result<Encoded, FileError> {
    encode_within(&mut roots, &mut entries, MAX_SOUNDS, MAX_INDEX_BYTES)
}

/// フォルダの行と指紋の行のために空けておくバイト数。フォルダは [`MAX_FOLDERS`] まで、場所と理由の長さには OS の上限がある。
const TAIL_ROOM: u64 = 4 * 1024 * 1024;

fn encode_within(
    roots: &mut [Root],
    entries: &mut [Entry],
    most: usize,
    limit: u64,
) -> Result<Encoded, FileError> {
    // 名前の順。同じ名前なら、フォルダの順 (足した順)、場所の順。どの 2 つも、同じにはならない。
    entries.sort_by_cached_key(|entry| (folded(entry.name()), entry.folder, entry.path.clone()));
    let mut bytes = HEAD.as_bytes().to_vec();
    let room = limit.saturating_sub(TAIL_ROOM.min(limit / 4));
    let mut kept = 0;
    let mut line = Vec::new();
    for entry in entries.iter() {
        line.clear();
        serde_json::to_writer(&mut line, entry).map_err(FileError::Encode)?;
        line.push(b'\n');
        if kept < most && (bytes.len() + line.len()) as u64 <= room {
            bytes.append(&mut line);
            kept += 1;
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
    let tail = Tail {
        folders: roots.to_vec(),
    };
    serde_json::to_writer(&mut bytes, &tail).map_err(FileError::Encode)?;
    bytes.push(b'\n');
    let digest = digest(&bytes);
    let seal = Seal {
        sha256: digest.clone(),
    };
    serde_json::to_writer(&mut bytes, &seal).map_err(FileError::Encode)?;
    bytes.push(b'\n');
    Ok(Encoded { bytes, digest })
}

fn digest(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    let mut text = String::with_capacity(64);
    for byte in Sha256::digest(bytes) {
        let _ = write!(text, "{byte:02x}");
    }
    text
}

/// 索引のファイルを開く。
pub(super) fn find(path: &Path) -> Result<(File, Stamp), IndexState> {
    let damaged = |error: std::io::Error| match error.kind() {
        ErrorKind::NotFound => IndexState::Missing,
        _ => IndexState::Damaged(error.to_string()),
    };
    let file = crate::dir::open_to_read(path).map_err(damaged)?;
    let found = file.metadata().map_err(damaged)?;
    if !found.is_file() {
        return Err(IndexState::Damaged("it is not a file".to_owned()));
    }
    Ok((file, Stamp::of(&found)))
}

/// 索引を読む。
pub(super) fn read(file: File) -> Result<Opened, IndexState> {
    let mut bytes = Vec::new();
    file.take(MAX_INDEX_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| IndexState::Damaged(error.to_string()))?;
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
    if roots.len() > MAX_FOLDERS || roots.iter().any(|root| !root.path.is_absolute()) {
        return Err(wrong());
    }
    let labels: Vec<String> = roots.iter().map(|root| label(&root.path)).collect();
    let mut entries = Vec::new();
    let mut hay = Vec::new();
    for row in rows.lines() {
        let entry: Entry = serde_json::from_str(row).map_err(|_| wrong())?;
        let label = labels.get(entry.folder).ok_or_else(wrong)?;
        if !is_inside(&entry.path) || entries.len() >= MAX_SOUNDS {
            return Err(wrong());
        }
        hay.push(folded(&format!("{label}/{}", entry.path)).into_boxed_str());
        entries.push(entry);
    }
    Ok(Opened {
        roots,
        entries,
        hay,
        digest: seal.sha256,
    })
}

/// 根のフォルダの、探す相手にする名前。
fn label(root: &Path) -> String {
    let name = root.file_name().map(std::ffi::OsStr::to_string_lossy);
    name.map_or_else(String::new, std::borrow::Cow::into_owned)
}

/// 索引を置き換える。フォルダがなければ作る。
pub(super) fn write<F: Files>(
    task: &Task<'_, F>,
    path: &Path,
    bytes: &[u8],
) -> Result<(), SoundError> {
    AssetFolder::at(folder(path))?.open_or_make(&task.files)?;
    let place = resolve(path)?;
    let lock = task.patiently(|wait| lock(&place, wait))?;
    if task.progress.is_cancelled() {
        return Err(SoundError::Cancelled);
    }
    let target = Target {
        belief: Belief::Unchecked,
        seen: None,
    };
    match replace(&task.files, &lock, &place, bytes, target) {
        // 電源が切れて前の索引に戻っても、困らない。
        Ok(_) | Err(FileError::NotDurable { .. }) => Ok(()),
        Err(error) => Err(error.into()),
    }
}
