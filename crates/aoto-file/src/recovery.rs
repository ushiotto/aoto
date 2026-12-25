//! 復旧用の記録 (ジャーナル): 起動中のアプリの、まだ保存していない変更を、プロジェクトファイルの外に書き留める。
//! アプリが落ちても、次の起動で「前の起動の、保存していない作業がある」と分かり、取り戻せる。
//!
//! 書くのはアプリの層 (`aoto-app`)。ここは、1 つの記録の形と、その読み書きだけを持つ。
//!
//! # 形
//!
//! 1 行 1 つの、行の並び。
//!
//! ```text
//! {"format":"aoto-journal","version":1,"origin":{"path":…,"base":…,"saved":…},"snapshot":{"bytes":…,"sha256":"…"}}
//! {"format":"aoto-project","version":5,"payload":{…}}        記録を始めたときのセッション (プロジェクトファイルと同じ形)
//! <SHA-256> {"dispatch":{"command":{…}}}                       そのあとに通った編集。1 つにつき 1 行
//! <SHA-256> {"batch":{"commands":[…]}}
//! ```
//!
//! - 先頭の 2 行は、壊れない手順 ([`crate::save`] と同じ: 新しいファイルに書く → fsync → 置き換え → フォルダの fsync) で
//!   まとめて置く。だから、記録があれば、先頭の 2 行はそろっている。
//! - 編集の行は、うしろに足していく ([`Journal::append`])。行の先頭は、その行の番号と中身の SHA-256。
//!   書いている途中で止まると最後の行が欠けるが、欠けた行は SHA-256 が合わないので読まない。
//!   読めるのは、いつも「記録を始めたときの状態に、先頭から何行かを順に当てた状態」([`read`])。
//! - 足した行を fsync するのは、呼び手が決めたとき ([`Journal::sync`])。fsync の前でも、行は OS に渡っているので、
//!   アプリのプロセスが落ちただけなら失われない。電源が切れると、最後の fsync よりあとの行は失われうる。
//!
//! # 履歴
//!
//! セッションには Undo / Redo の履歴が入っていて、編集の行は Undo / Redo も含めて同じ入口
//! ([`aoto_core::Session`] の `dispatch_with` / `transact`) で当て直す。だから、取り戻した文書は、履歴も、
//! 続いているジェスチャーも、次に配る ID も、落ちる前と同じになる。再生の状態 (何が鳴っていたか) は記録しない。

use std::fs::File;
use std::path::{Path, PathBuf};

use aoto_core::{Command, Position, Session};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::save::{temporary_sibling, Files};
use crate::{format, validation, Identity};

/// 記録の形の名前。
const FORMAT: &str = "aoto-journal";

/// 記録の形の版。プロジェクトファイルの版 ([`crate::CURRENT_VERSION`]) とは別に数える。
pub const JOURNAL_VERSION: u32 = 1;

/// 編集の行が、合わせてこれより大きくなったら、記録を作り直す (いまの状態から始め直す) 目安。
/// 記録 1 つの大きさは、セッション 1 つぶん ([`crate::MAX_FILE_BYTES`] まで) + これ + 最後の 1 行。
pub const LOG_LIMIT_BYTES: u64 = 4 * 1024 * 1024;

/// 先頭の 1 行を読むときの、長さの上限。
const HEADER_BYTES: u64 = 64 * 1024;

/// 記録の読み書きの失敗。
#[derive(Debug, thiserror::Error)]
pub enum JournalError {
    #[error("{}: {source}", path.display())]
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    /// 記録として読めない (aoto の記録ではない、新しい版、壊れている)。
    #[error("{}: not a readable recovery journal: {problem}", path.display())]
    Damaged { path: PathBuf, problem: String },
    /// 編集の行を当て直せなかった。記録を始めたときの状態と、行が合っていない。
    #[error("{}: entry {entry} of the recovery journal cannot be applied again: {problem}", path.display())]
    Replay {
        path: PathBuf,
        entry: u64,
        problem: String,
    },
    #[error(transparent)]
    Encode(#[from] serde_json::Error),
}

impl JournalError {
    fn io(path: &Path) -> impl FnOnce(std::io::Error) -> Self + '_ {
        |source| Self::Io {
            path: path.to_owned(),
            source,
        }
    }

    fn damaged(path: &Path, problem: impl ToString) -> Self {
        Self::Damaged {
            path: path.to_owned(),
            problem: problem.to_string(),
        }
    }
}

/// 記録が、どの文書の、どの時点から始まったものか。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Origin {
    /// 文書のファイル。まだどこにも保存していない文書なら `None`。
    pub path: Option<PathBuf>,
    /// そのファイルを読んだとき・最後に保存したときの、中身の指紋。記録を当ててよいのは、ファイルがいまもこの中身のとき。
    pub base: Option<Identity>,
    /// ファイルの中身と同じ状態の、履歴の中での位置 (未保存の印が比べる相手)。
    pub saved: Option<Position>,
}

/// 通った編集 1 つ。記録の 1 行になる。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Entry {
    /// コマンド 1 つ (編集、Undo、Redo)。
    Dispatch {
        command: Command,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        gesture: Option<String>,
    },
    /// まとめて実行した編集。
    Batch {
        commands: Vec<Command>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        gesture: Option<String>,
    },
}

impl Entry {
    fn apply(&self, session: &mut Session) -> Result<(), aoto_core::CommandError> {
        match self {
            Self::Dispatch { command, gesture } => {
                session.dispatch_with(command, None, gesture.as_deref())
            }
            Self::Batch { commands, gesture } => {
                session.transact(commands, None, gesture.as_deref())
            }
        }
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Header {
    format: String,
    version: u32,
    origin: Origin,
    /// 2 行めのセッションの指紋。
    snapshot: Identity,
}

/// `index` 番め (0 始まり) の編集の行。番号も SHA-256 に入れるので、行が入れ替わったり、2 度現れたりした記録は読まれない。
fn line(index: u64, json: &str) -> String {
    use std::fmt::Write as _;
    let mut hasher = Sha256::new();
    hasher.update(index.to_string());
    hasher.update(b":");
    hasher.update(json);
    let mut line = String::with_capacity(json.len() + 66);
    for byte in hasher.finalize() {
        // `String` への書き込みは失敗しない。
        let _ = write!(line, "{byte:02x}");
    }
    line.push(' ');
    line.push_str(json);
    line.push('\n');
    line
}

/// 書いている最中の記録。
#[derive(Debug)]
pub struct Journal {
    path: PathBuf,
    file: File,
    /// 書いた編集の行の数。
    entries: u64,
    /// 書いた編集の行の、合わせた長さ。
    log_bytes: u64,
    /// fsync していない行があるか。
    unsynced: bool,
}

impl Journal {
    /// `path` に、`session` から始まる記録を置く (その名前に前の記録があれば、置き換える)。
    /// 戻ったときには、先頭の 2 行がディスクに届いている。
    ///
    /// # Errors
    ///
    /// 書けないとき、セッションがプロジェクトファイルの大きさの上限を超えるとき。前の記録があれば、そのまま残る。
    pub fn create(
        files: &(impl Files + ?Sized),
        path: &Path,
        origin: &Origin,
        session: &Session,
    ) -> Result<Self, JournalError> {
        let snapshot = format::encode(session)?;
        validation::check_size(snapshot.len() as u64)
            .map_err(|error| JournalError::damaged(path, error))?;
        let header = serde_json::to_string(&Header {
            format: FORMAT.to_owned(),
            version: JOURNAL_VERSION,
            origin: origin.clone(),
            snapshot: Identity::of(snapshot.as_bytes()),
        })?;
        let content = format!("{header}\n{snapshot}\n");
        let io = JournalError::io(path);
        let file = install(files, path, content.as_bytes()).map_err(io)?;
        Ok(Self {
            path: path.to_owned(),
            file,
            entries: 0,
            log_bytes: 0,
            unsynced: false,
        })
    }

    /// 通った編集を 1 行足す。戻ったときには、行は OS に渡っている (プロセスが落ちても残る)。
    /// ディスクに届かせるのは [`Journal::sync`]。
    ///
    /// # Errors
    ///
    /// 書けないとき。その場合、この記録にはもう足せない (最後の行が欠けているかもしれない)。
    /// 読めるのは欠ける前の行まで。呼び手は、[`Journal::create`] で作り直す。
    pub fn append(
        &mut self,
        files: &(impl Files + ?Sized),
        entry: &Entry,
    ) -> Result<(), JournalError> {
        let line = line(self.entries, &serde_json::to_string(entry)?);
        files
            .write(&mut self.file, line.as_bytes())
            .map_err(JournalError::io(&self.path))?;
        self.entries = self.entries.saturating_add(1);
        self.log_bytes = self.log_bytes.saturating_add(line.len() as u64);
        self.unsynced = true;
        Ok(())
    }

    /// 足した行を、ディスクに届くまで書き出す (fsync)。足した行がなければ何もしない。
    ///
    /// # Errors
    ///
    /// 書き出せないとき。
    pub fn sync(&mut self, files: &(impl Files + ?Sized)) -> Result<(), JournalError> {
        if self.unsynced {
            files
                .sync(&self.file)
                .map_err(JournalError::io(&self.path))?;
            self.unsynced = false;
        }
        Ok(())
    }

    /// 記録のファイル。
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// 書いた編集の行の数。
    #[must_use]
    pub fn entries(&self) -> u64 {
        self.entries
    }

    /// 書いた編集の行の、合わせた長さ ([`LOG_LIMIT_BYTES`] と比べる)。
    #[must_use]
    pub fn log_bytes(&self) -> u64 {
        self.log_bytes
    }

    /// fsync していない行があるか。
    #[must_use]
    pub fn unsynced(&self) -> bool {
        self.unsynced
    }
}

/// `content` を、壊れない手順で `path` に置く。返すのは、置いたファイルを、うしろに足せるように開いたもの。
fn install(files: &(impl Files + ?Sized), path: &Path, content: &[u8]) -> std::io::Result<File> {
    let temporary = temporary_sibling(path, 0).map_err(std::io::Error::other)?;
    // 記録のフォルダはアプリ 1 つのもので、前の書きかけが残っていても、それは止まった自分のもの。
    match files.remove(&temporary) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => return Err(error),
        _ => {}
    }
    let mut file = files.create(&temporary)?;
    let written = files
        .write(&mut file, content)
        .and_then(|()| files.sync(&file))
        .and_then(|()| files.rename(&temporary, path));
    if let Err(error) = written {
        let _ = files.remove(&temporary);
        return Err(error);
    }
    files.sync_dir(path.parent().unwrap_or(Path::new(".")))?;
    // 置き換えたあとも、開いたままのファイルは同じもの。書く位置は、いま書いた中身の終わり。
    Ok(file)
}

/// 記録を消す (取り戻した・捨てた・保存した)。消したことも、ディスクに届かせる。なければ何もしない。
///
/// # Errors
///
/// 消せないとき。
pub fn remove(files: &(impl Files + ?Sized), path: &Path) -> Result<(), JournalError> {
    match files.remove(path) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(JournalError::io(path)(error)),
    }
    files
        .sync_dir(path.parent().unwrap_or(Path::new(".")))
        .map_err(JournalError::io(path))
}

/// 記録から読めたもの。
#[derive(Debug, Clone, PartialEq)]
pub struct Recovered {
    pub origin: Origin,
    /// 記録を始めたときの状態に、読めた編集の行を順に当てたセッション。
    pub session: Session,
    /// 当てた編集の行の数。
    pub entries: u64,
    /// 最後に、読めない行 (書いている途中で止まった行) があったか。あっても、その前までは当ててある。
    pub torn: bool,
}

/// 記録の先頭の行だけを読む: どの文書の記録か。
///
/// # Errors
///
/// 読めないとき、aoto の記録でないとき、いまの aoto より新しい版のとき。
pub fn origin(path: &Path) -> Result<Origin, JournalError> {
    use std::io::{BufRead, Read};
    let file = File::open(path).map_err(JournalError::io(path))?;
    let mut first = Vec::new();
    std::io::BufReader::new(file.take(HEADER_BYTES))
        .read_until(b'\n', &mut first)
        .map_err(JournalError::io(path))?;
    if first.pop() != Some(b'\n') {
        return Err(JournalError::damaged(path, "the first line is cut short"));
    }
    Ok(header(path, &first)?.origin)
}

fn header(path: &Path, first: &[u8]) -> Result<Header, JournalError> {
    let header: Header =
        serde_json::from_slice(first).map_err(|error| JournalError::damaged(path, error))?;
    if header.format != FORMAT {
        return Err(JournalError::damaged(path, "it is not an aoto journal"));
    }
    if header.version != JOURNAL_VERSION {
        return Err(JournalError::damaged(
            path,
            format_args!(
                "it is journal version {}, and this aoto reads version {JOURNAL_VERSION}",
                header.version
            ),
        ));
    }
    Ok(header)
}

/// 記録を読んで、最後に書き留めた状態を作り直す。記録そのものは変えない。
///
/// # Errors
///
/// 読めないとき、記録を始めたときのセッションが壊れているとき ([`JournalError::Damaged`])、
/// 編集の行を当て直せないとき ([`JournalError::Replay`])。最後の行が欠けているだけなら、失敗ではない ([`Recovered::torn`])。
pub fn read(path: &Path) -> Result<Recovered, JournalError> {
    use std::io::Read;
    let limit = validation::MAX_FILE_BYTES
        .saturating_mul(2)
        .saturating_add(LOG_LIMIT_BYTES);
    let mut content = Vec::new();
    File::open(path)
        .map_err(JournalError::io(path))?
        .take(limit)
        .read_to_end(&mut content)
        .map_err(JournalError::io(path))?;
    let mut lines = content.split(|byte| *byte == b'\n');
    let (Some(first), Some(snapshot)) = (lines.next(), lines.next()) else {
        return Err(JournalError::damaged(
            path,
            "the first two lines are cut short",
        ));
    };
    let header = header(path, first)?;
    if Identity::of(snapshot) != header.snapshot {
        return Err(JournalError::damaged(
            path,
            "the session it starts from does not match its checksum",
        ));
    }
    let text = std::str::from_utf8(snapshot).map_err(|error| JournalError::damaged(path, error))?;
    let mut session = format::decode(text).map_err(|error| JournalError::damaged(path, error))?;
    validation::validate(&session).map_err(|error| JournalError::damaged(path, error))?;

    // 最後の改行のあとは、空 (そろっている) か、書きかけの行。
    let mut rest: Vec<&[u8]> = lines.collect();
    let mut torn = rest.pop().is_some_and(|tail| !tail.is_empty());
    let mut entries = 0_u64;
    for written in rest {
        let Some(json) = std::str::from_utf8(written)
            .ok()
            .and_then(|written| written.split_once(' '))
            .map(|(_, json)| json)
            .filter(|json| line(entries, json).as_bytes().strip_suffix(b"\n") == Some(written))
        else {
            torn = true;
            break;
        };
        let entry: Entry = serde_json::from_str(json).map_err(|error| JournalError::Replay {
            path: path.to_owned(),
            entry: entries + 1,
            problem: error.to_string(),
        })?;
        entry
            .apply(&mut session)
            .map_err(|error| JournalError::Replay {
                path: path.to_owned(),
                entry: entries + 1,
                problem: error.to_string(),
            })?;
        entries += 1;
    }
    Ok(Recovered {
        origin: header.origin,
        session,
        entries,
        torn,
    })
}
