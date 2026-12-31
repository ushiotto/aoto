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
//! {"format":"aoto-journal","version":1,"origin":{"path":…,"base":…,"saved":…},"snapshot":{"bytes":…,"sha256":"…"},"seal":"<SHA-256>"}
//! {"format":"aoto-project","version":5,"payload":{…}}        記録を始めたときのセッション (プロジェクトファイルと同じ形)
//! <SHA-256> {"dispatch":{"command":{…}}}                       そのあとに通った編集。1 つにつき 1 行
//! <SHA-256> {"batch":{"commands":[…]}}
//! ```
//!
//! - 先頭の 2 行は、壊れない手順 ([`crate::save`] と同じ: 新しいファイルに書く → 書き出す → 置き換え → フォルダを書き出す) で
//!   まとめて置く。だから、記録があれば、先頭の 2 行はそろっている。先頭の行の `seal` は、その行のほかの項目
//!   (出どころと、2 行めの指紋) の SHA-256: 出どころが化けた記録は読まない。
//! - 編集の行は、うしろに足していく ([`Journal::append`])。行の先頭は、その行の番号と中身の SHA-256。
//!   書いている途中で止まると**最後の行**が欠ける。欠けた最後の行は読まず、落としたことを結果に出す ([`Recovered::torn`])。
//!   **うしろに行が続いている行**が壊れていたら、それは書きかけではない: 記録ごと断る ([`JournalError::Damaged`])。
//!   そこまでの状態を「取り戻せた」とは言わない (そのあとの編集を、黙って捨てることになる)。
//! - 記録のファイルは、作ったときから、この利用者だけが読める (0600)。フォルダ ([`Folder`]) も同じ (0700)。
//! - 足した行を fsync するのは、呼び手が決めたとき ([`Journal::sync`])。fsync の前でも、行は OS に渡っているので、
//!   アプリのプロセスが落ちただけなら失われない。電源が切れると、最後の fsync よりあとの行は失われうる。
//!
//! # 履歴
//!
//! セッションには Undo / Redo の履歴が入っていて、編集の行は Undo / Redo も含めて同じ入口
//! ([`aoto_core::Session`] の `dispatch_with` / `transact`) で当て直す。だから、取り戻した文書は、履歴も、
//! 続いているジェスチャーも、次に配る ID も、落ちる前と同じになる。再生の状態 (何が鳴っていたか) は記録しない。
//!
//! # 録っている演奏の下書き
//!
//! 演奏は、終えるまで編集にならない。だから、録っているあいだは、いま終えたら曲に並ぶもの ([`Entry::Draft`]) を、ときどき書く。
//! あとの下書きが前のものに替わり、並べた演奏 ([`Entry::Perform`]) か空の下書きが来たら、なくなる。下書きのまま記録が終わっていたら
//! (録っている途中で落ちた)、**すべての編集を当て直したあとの文書に**、最後の下書きを Undo の 1 段として並べる ([`Relaid`])。
//! 下書きのあとで消えたクリップは、下書きを書いたときの中身で並べる。先のなくなったつまみの線と、入らない線は、やめる。
//! 並べられなくても、編集は取り戻す。
//!
//! 弾いているノートも同じ: いま終えたらクリップになるもの ([`Entry::DraftNotes`]) を書き、置いたら [`Entry::Noted`]。どちらの下書きも、
//! 同時には 1 つしかない。置くところは、当て直したあとの文書で決まる ([`aoto_core::Noted`])。

use std::ffi::{OsStr, OsString};
use std::fs::File;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

use aoto_core::{Command, Drawn, Laying, Noted, NotedAt, Performed, Position, Session};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::dir::{ours_alone, user, Dir, Found, Locked};
use crate::identity::Stamp;
use crate::save::is_temporary_of;
use crate::{format, removal, validation, Files, Identify, Identity};

mod placing;

use placing::write_aside;
pub use placing::Unplaced;

/// 記録の形の名前。
const FORMAT: &str = "aoto-journal";

/// 記録の形の版。プロジェクトファイルの版 ([`crate::CURRENT_VERSION`]) とは別に数える。
pub const JOURNAL_VERSION: u32 = 1;

/// 編集の行が、合わせてこれより大きくなったら、記録を作り直す (いまの状態から始め直す) 目安。
/// 記録 1 つの大きさは、セッション 1 つぶん ([`crate::MAX_FILE_BYTES`] まで) + これ + 最後の 1 行。
pub const LOG_LIMIT_BYTES: u64 = 4 * 1024 * 1024;

/// 編集の行を数えるために読む、記録 1 つあたりの上限 ([`outline`])。aoto が書く記録では、編集の行は合わせて
/// [`LOG_LIMIT_BYTES`] と最後の 1 行までなので、その 2 倍を超えるのは、ごく大きな 1 行があるか、aoto が書いたままではない記録。
pub const COUNTED_BYTES_EACH: u64 = 2 * LOG_LIMIT_BYTES;

/// 編集の行を数えるために、1 度の起動で読む、合計の上限。記録がいくつ残っていても、起動が待つ時間はこれで決まる。
/// 行が上限まで伸びた記録 8 つぶん。
pub const COUNTED_BYTES_TOTAL: u64 = 8 * LOG_LIMIT_BYTES;

/// 取り戻すときに読む、記録 1 つの大きさの上限。aoto が書く記録は、これより小さい (セッション 1 つと、編集の行)。
const READ_LIMIT_BYTES: u64 = 2 * validation::MAX_FILE_BYTES + LOG_LIMIT_BYTES;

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
    /// 大きすぎて、終わりまで読めない。途中までを「取り戻せた」とは言わない。記録は、そのまま残っている。
    #[error(
        "{}: this recovery journal is too large to recover (more than {limit} bytes). Nothing was read from it and it was kept",
        path.display()
    )]
    TooLarge { path: PathBuf, limit: u64 },
    /// 消した (置き換えた) が、フォルダを書き出せなかった。**ディスクは、もう変わっている**。電源が切れると、元に戻るかもしれない。
    #[error(
        "{}: the recovery journal WAS removed, but the folder could not be flushed to disk ({source}): \
         it may come back after a power loss",
        path.display()
    )]
    NotDurable {
        path: PathBuf,
        source: std::io::Error,
    },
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
    /// つまみの動きを書いた線 ([`Session::draw`])。
    Draw { lines: Vec<Drawn> },
    /// 曲に並べた演奏 ([`Session::perform`])。
    Perform {
        performed: Vec<Performed>,
        /// そのあいだの、つまみの動きを書いた曲の線。なかったころの記録には、項目がない。
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        lines: Vec<Drawn>,
    },
    /// 録っている演奏の下書き: いま終えたら曲に並ぶもの。編集ではない。
    Draft {
        performed: Vec<Performed>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        lines: Vec<Drawn>,
    },
    /// クリップにした、手で弾いたノート ([`Session::note`])。
    Noted { noted: Noted },
    /// 弾いているノートの下書き: いま終えたらクリップになるもの。編集ではない。
    DraftNotes { noted: Noted },
}

/// 記録の行の中身にした [`Entry`]。錠なしで作っておける ([`Journal::append_ready`])。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ready(String);

impl Ready {
    /// 行の、およその長さ。
    #[must_use]
    pub fn bytes(&self) -> u64 {
        self.0.len() as u64
    }
}

impl Entry {
    /// # Errors
    ///
    /// JSON にできないとき。
    pub fn ready(&self) -> Result<Ready, JournalError> {
        Ok(Ready(serde_json::to_string(self)?))
    }

    /// 下書きか (編集ではない)。
    #[must_use]
    pub const fn is_draft(&self) -> bool {
        matches!(self, Self::Draft { .. } | Self::DraftNotes { .. })
    }

    fn apply(&self, session: &mut Session) -> Result<(), aoto_core::CommandError> {
        match self {
            Self::Dispatch { command, gesture } => session.replay(command, gesture.as_deref()),
            Self::Batch { commands, gesture } => session.replay_batch(commands, gesture.as_deref()),
            Self::Draw { lines } => session.draw(lines),
            Self::Perform { performed, lines } => session.perform(performed, lines).map(|_| ()),
            Self::Noted { noted } => session.note(noted).map(|_| ()),
            Self::Draft { .. } | Self::DraftNotes { .. } => Ok(()),
        }
    }
}

/// 下書きの行の、SHA-256 と空白のうしろの始まり。
const DRAFTS: [&[u8]; 2] = [br#"{"draft":"#, br#"{"draft_notes":"#];
/// 行の先頭の、SHA-256 (16 進) と空白。
const SEALED: usize = 65;

/// 記録に残っていた、録っている途中の演奏を、並べた結果。
#[derive(Debug, Clone, PartialEq)]
pub struct Relaid {
    pub laying: Laying,
    /// 書いたつまみの線の数。
    pub lines: usize,
    /// 先がもうないか、入らないので、やめた線の数。
    pub lines_left_out: usize,
    /// 並べられなかった理由。曲は、編集を当て直したところまで。
    pub problem: Option<String>,
}

/// 読んでいる途中の、最後の下書き。
#[derive(Default)]
struct Drafts {
    performed: Vec<Performed>,
    lines: Vec<Drawn>,
    noted: Option<Noted>,
}

/// 取り戻した、録っている途中のもの。
#[derive(Default)]
struct Laid {
    performance: Option<Relaid>,
    notes: Option<Result<NotedAt, String>>,
}

impl Drafts {
    /// `entry` を読んだ。`session` は、その行までを当てたもの。
    fn see(&mut self, entry: Entry, session: &Session) {
        match entry {
            Entry::Draft { performed, lines } => {
                *self = Self {
                    performed,
                    lines,
                    noted: None,
                };
                self.keep_copies(session);
            }
            Entry::DraftNotes { noted } => {
                *self = Self {
                    noted: Some(noted),
                    ..Self::default()
                };
            }
            Entry::Perform { .. } | Entry::Noted { .. } => *self = Self::default(),
            Entry::Dispatch { .. } | Entry::Batch { .. } | Entry::Draw { .. } => {}
        }
    }

    /// このあとの編集で消えるかもしれないクリップを、写しておく。
    fn keep_copies(&mut self, session: &Session) {
        let stretches = self.performed.iter_mut().flat_map(|own| &mut own.stretches);
        let clips = stretches.filter_map(|own| own.clip.as_mut());
        for clip in clips.filter(|own| own.kept.is_none()) {
            let own = session.project().clip_wherever(clip.id);
            clip.kept = own.cloned().map(Box::new);
        }
    }

    /// 最後の下書きを、`session` に入れる。
    fn settle(mut self, session: &mut Session) -> Laid {
        use aoto_core::CommandError::EmptyBatch;
        let noted = self.noted.take().map(|noted| session.note(&noted));
        Laid {
            notes: noted
                .filter(|own| !matches!(own, Err(EmptyBatch)))
                .map(|own| own.map_err(|error| error.to_string())),
            performance: self.lay(session),
        }
    }

    /// 最後の下書きの演奏を、`session` に並べる。なければ (並べても何も変わらなければ) `None`。
    fn lay(self, session: &mut Session) -> Option<Relaid> {
        use aoto_core::CommandError::{EmptyBatch, TooManyParts};
        let Self {
            performed,
            mut lines,
            ..
        } = self;
        if performed.is_empty() && lines.is_empty() {
            return None;
        }
        let all = lines.len();
        let mut done = session.perform(&performed, &lines);
        if !lines.is_empty() && !matches!(done, Ok(_) | Err(EmptyBatch)) {
            // あとの編集で、先がなくなった線がある。1 本ずつ確かめて、書けるものだけにする。
            let mut trial = session.without_history();
            lines.retain(|own| {
                let one = trial.perform(&[], std::slice::from_ref(own));
                matches!(one, Ok(_) | Err(EmptyBatch))
            });
            done = session.perform(&performed, &lines);
            while matches!(done, Err(TooManyParts { .. })) && lines.pop().is_some() {
                done = session.perform(&performed, &lines);
            }
        }
        let lines_left_out = all - lines.len();
        match done {
            Ok(laying) => Some(Relaid {
                laying,
                lines: lines.len(),
                lines_left_out,
                problem: None,
            }),
            Err(EmptyBatch) if lines_left_out == 0 => None,
            Err(error) => Some(Relaid {
                laying: Laying::default(),
                lines: 0,
                lines_left_out: all,
                problem: Some(error.to_string()),
            }),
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
    /// この行のほかの項目の SHA-256 ([`seal`])。
    seal: String,
}

/// 先頭の行の、`seal` のほかの項目の SHA-256 (16 進)。
fn seal(origin: &Origin, snapshot: &Identity) -> Result<String, serde_json::Error> {
    let sealed = serde_json::to_vec(&(FORMAT, JOURNAL_VERSION, origin, snapshot))?;
    Ok(Identity::of(&sealed).sha256())
}

/// 記録のファイルの、先頭のバイト列。書きかけが aoto の記録のものかを、これで確かめる ([`Folder::open`])。
const MAGIC: &[u8] = br#"{"format":"aoto-journal""#;

/// 記録のファイルと、その書きかけの権限: この利用者だけが読み書きできる。
const PRIVATE_FILE: u32 = 0o600;

/// `index` 番め (0 始まり) の編集の行。番号も SHA-256 に入れるので、行が入れ替わったり、2 度現れたりした記録は読まれない。
pub(crate) fn line(index: u64, json: &str) -> String {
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
    /// 書けないとき、セッションがプロジェクトファイルの大きさの上限を超えるとき。
    /// その名前に記録がなかったなら、失敗のあとも、ない (置いたあとでフォルダを書き出せなかったら、置いたものを消す)。
    /// 前の記録があったなら、前のもののままか、新しいものに置き換わっているかのどちらか。
    pub fn create(
        files: &(impl Files + ?Sized),
        path: &Path,
        origin: &Origin,
        session: &Session,
    ) -> Result<Self, JournalError> {
        Self::draft(files, path, origin, session)?.place(files, &[])
    }

    /// [`Journal::create`] の、長いほう: 文書のまるごとを書いて、装置に届かせる。まだ名前は付けない (`path` には触らない) ので、
    /// 前の記録に足し続けてよい。名前を付けるのは [`Unplaced::place`]。
    ///
    /// # Errors
    ///
    /// [`Journal::create`] と同じ。書きかけは残さない。
    pub fn draft(
        files: &(impl Files + ?Sized),
        path: &Path,
        origin: &Origin,
        session: &Session,
    ) -> Result<Unplaced, JournalError> {
        let snapshot = format::encode(session)?;
        validation::check_size(snapshot.len() as u64)
            .map_err(|error| JournalError::damaged(path, error))?;
        let identity = Identity::of(snapshot.as_bytes());
        let header = serde_json::to_string(&Header {
            format: FORMAT.to_owned(),
            version: JOURNAL_VERSION,
            origin: origin.clone(),
            snapshot: identity,
            seal: seal(origin, &identity)?,
        })?;
        let content = format!("{header}\n{snapshot}\n");
        let (dir, name) = place(path)?;
        let (draft, sealed) =
            write_aside(files, &dir, &name, content.as_bytes()).map_err(JournalError::io(path))?;
        Ok(Unplaced {
            path: path.to_owned(),
            dir,
            name,
            draft,
            sealed,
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
        self.append_ready(files, &entry.ready()?)
    }

    /// [`Journal::append`] を、先に作っておいた中身で。
    ///
    /// # Errors
    ///
    /// [`Journal::append`] と同じ。
    pub fn append_ready(
        &mut self,
        files: &(impl Files + ?Sized),
        Ready(json): &Ready,
    ) -> Result<(), JournalError> {
        let line = line(self.entries, json);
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

/// 記録 `path` が入っているフォルダ (開いたもの) と、その中の名前。
fn place(path: &Path) -> Result<(Dir, OsString), JournalError> {
    let name = path
        .file_name()
        .ok_or_else(|| JournalError::damaged(path, "it has no file name"))?;
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let dir = Dir::open(parent).map_err(JournalError::io(path))?;
    Ok((dir, name.to_owned()))
}

/// 記録を消す (取り戻した・捨てた・保存した)。消したことも、ディスクに届かせる。なければ何もしない。
///
/// # Errors
///
/// 消せないとき ([`JournalError::Io`]。記録は、そのまま残っている)。
/// 消したが、フォルダを書き出せなかったとき ([`JournalError::NotDurable`]。記録は、もうない)。
pub fn remove(files: &(impl Files + ?Sized), path: &Path) -> Result<(), JournalError> {
    let (dir, name) = place(path)?;
    match removal::journal(files, &dir, &name) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        // 「失敗した」と言われても、消えていることがある。残っているかを見て決める。
        Err(_) if matches!(dir.find(&name, None), Ok(Found::Missing)) => {}
        Err(error) => return Err(JournalError::io(path)(error)),
    }
    files
        .sync_dir(&dir)
        .map_err(|source| JournalError::NotDurable {
            path: path.to_owned(),
            source,
        })
}

/// 復旧用の記録を置くフォルダ。この利用者だけのもので (0700)、aoto が記録のために作ったもの。
///
/// 持っているあいだ、フォルダの `.lock` を排他している: 同じフォルダを使えるアプリは、1 度に 1 つ。
#[derive(Debug)]
pub struct Folder {
    dir: Dir,
    _lock: Locked,
}

/// 復旧用のフォルダを使えない理由。
#[derive(Debug, thiserror::Error)]
pub enum FolderError {
    #[error("{}: {source}", path.display())]
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    /// aoto が記録のために作った、この利用者だけのフォルダではない。使わないし、中のものにも触らない。
    #[error(
        "{}: is {problem}. aoto keeps unsaved work only in a private folder of its own (mode 700, made by aoto), \
         and removes nothing from a folder that is not: nothing in it was touched",
        path.display()
    )]
    NotDedicated { path: PathBuf, problem: String },
    #[error("{}: another aoto app is using this recovery folder", path.display())]
    InUse { path: PathBuf },
}

/// フォルダにある記録のファイル 1 つ。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Left {
    pub name: OsString,
    /// ファイルの長さ。
    pub bytes: u64,
    /// 最後に書かれた時刻。
    pub modified: Option<std::time::SystemTime>,
}

/// フォルダの排他のためのファイルの名前。これがあるフォルダは、aoto が記録のために使ってきたフォルダ。
const FOLDER_LOCK: &str = ".lock";

impl Folder {
    /// `path` を、このアプリの記録のフォルダとして開く。なければ、この利用者だけのフォルダとして作る
    /// (権限は作るときに決める。作ったことは、親のフォルダを書き出して残す)。
    ///
    /// 前からあるフォルダは、確かめてから使う: この利用者のもので、ほかの利用者が読めず、aoto が使ってきたもの
    /// (空か、`.lock` がある) であること。そうでなければ、使わない (中のものを片付けもしない)。
    ///
    /// 開けたら、止まった前の起動が残した書きかけを片付ける。消すのは、名前が記録の書きかけの形で、この利用者のもので、
    /// 中身が aoto の記録として始まっているファイルだけ。
    ///
    /// # Errors
    ///
    /// 作れない・開けないとき、aoto の記録のフォルダではないとき ([`FolderError::NotDedicated`])、
    /// ほかのアプリが使っているとき ([`FolderError::InUse`])。
    pub fn open(files: &(impl Files + ?Sized), path: &Path) -> Result<Self, FolderError> {
        let io = |source| FolderError::Io {
            path: path.to_owned(),
            source,
        };
        let not_dedicated = |problem: &str| FolderError::NotDedicated {
            path: path.to_owned(),
            problem: problem.to_owned(),
        };
        if matches!(std::fs::symlink_metadata(path), Err(error) if error.kind() == std::io::ErrorKind::NotFound)
        {
            let parent = path
                .parent()
                .filter(|parent| !parent.as_os_str().is_empty())
                .unwrap_or(Path::new("."));
            std::fs::create_dir_all(parent).map_err(io)?;
            // 復旧用のフォルダの権限: この利用者だけが、読めて、書けて、入れる (0700)。作るときから、そうする。
            match rustix::fs::mkdir(path, rustix::fs::Mode::RWXU) {
                // 同時に起動した別のアプリが、先に作った。
                Ok(()) | Err(rustix::io::Errno::EXIST) => {}
                Err(error) => return Err(io(error.into())),
            }
            let parent = Dir::open(parent).map_err(io)?;
            files.sync_dir(&parent).map_err(io)?;
        }
        let dir = match Dir::open_exactly(path) {
            Ok(dir) => dir,
            // フォルダとして開けなかった理由が、フォルダでない (シンボリックリンク・ファイル) ことなら、そう言う。
            Err(_) if std::fs::symlink_metadata(path).is_ok_and(|found| !found.is_dir()) => {
                return Err(not_dedicated("not a folder (a symbolic link or a file)"));
            }
            Err(error) => return Err(io(error)),
        };
        let found = dir.metadata().map_err(io)?;
        if found.uid() != user() {
            return Err(not_dedicated("a folder of another user"));
        }
        if found.mode() & 0o077 != 0 {
            return Err(not_dedicated(&format!(
                "a folder that others can read or enter (mode {:o})",
                found.mode() & 0o777
            )));
        }
        let names = dir.names().map_err(io)?;
        if !names.is_empty() && !names.iter().any(|name| name == FOLDER_LOCK) {
            return Err(not_dedicated(
                "a folder with other files in it, and none of them is aoto's `.lock`",
            ));
        }
        let lock = match dir
            .find(OsStr::new(FOLDER_LOCK), Some(PRIVATE_FILE))
            .map_err(io)?
        {
            Found::File(file, found) => {
                ours_alone(&found)
                    .map_err(|what| not_dedicated(&format!("holding {what} as `.lock`")))?;
                file
            }
            Found::Other(what) => return Err(not_dedicated(&format!("holding {what} as `.lock`"))),
            Found::Missing => return Err(io(std::io::ErrorKind::NotFound.into())),
        };
        match lock.try_lock() {
            Ok(()) => {}
            Err(std::fs::TryLockError::WouldBlock) => {
                return Err(FolderError::InUse {
                    path: path.to_owned(),
                });
            }
            Err(std::fs::TryLockError::Error(error)) => return Err(io(error)),
        }
        let folder = Self {
            dir,
            _lock: Locked::holding(lock),
        };
        folder.sweep(files, &names);
        Ok(folder)
    }

    /// 止まった前の起動が残した、記録の書きかけを消す (排他を持っているので、生きているアプリのものではない)。
    fn sweep(&self, files: &(impl Files + ?Sized), names: &[OsString]) {
        use std::io::Read;
        for name in names {
            let text = name.to_string_lossy();
            // 名前を右から読む: `.<記録の名前>.aoto-tmp-<pid>-<番号>`。
            let target = text
                .strip_prefix('.')
                .and_then(|rest| rest.rsplit_once(".aoto-tmp-"))
                .map(|(target, _)| target);
            let of_a_journal = target.is_some_and(|target| {
                is_temporary_of(name, OsStr::new(target))
                    && Path::new(target).extension() == Some(OsStr::new("journal"))
            });
            if !of_a_journal {
                continue;
            }
            let Ok(Found::File(mut file, found)) = self.dir.find(name, None) else {
                continue;
            };
            let mut start = vec![0_u8; MAGIC.len()];
            let ours =
                ours_alone(&found).is_ok() && file.read_exact(&mut start).is_ok() && start == MAGIC;
            if ours {
                // 消せなくても、起動は続ける (書きかけが残るだけ)。
                let _ = removal::stale_temporary(files, &self.dir, name, &Stamp::of(&found));
            }
        }
    }

    /// フォルダのパス (エラーの文に出すためのもの)。
    #[must_use]
    pub fn path(&self) -> &Path {
        self.dir.path()
    }

    /// パスが、いまも、開いて排他してあるこのフォルダを指しているか (移された・置き換えられたなら違う)。
    #[must_use]
    pub fn is_in_place(&self) -> bool {
        let (Ok(open), Ok(named)) = (self.dir.metadata(), std::fs::symlink_metadata(self.path()))
        else {
            return false;
        };
        (open.dev(), open.ino()) == (named.dev(), named.ino())
    }

    /// 録音したテイクの置き場 (なければ作る)。このフォルダの排他が、テイクにも効く: 書くのは 1 つのアプリだけ。
    ///
    /// # Errors
    ///
    /// 作れない・開けないとき。
    pub fn takes(&self, files: &(impl Files + ?Sized)) -> std::io::Result<crate::Takes> {
        crate::Takes::open(files, &self.dir)
    }

    /// フォルダにある名前。
    ///
    /// # Errors
    ///
    /// フォルダを読めないとき。
    pub fn names(&self) -> std::io::Result<Vec<OsString>> {
        self.dir.names()
    }

    /// フォルダにある、拡張子が `extension` のふつうのファイル。
    ///
    /// # Errors
    ///
    /// フォルダを読めないとき。
    pub fn files(&self, extension: &str) -> std::io::Result<Vec<Left>> {
        let mut left = Vec::new();
        for name in self.dir.names()? {
            if Path::new(&name).extension() != Some(OsStr::new(extension)) {
                continue;
            }
            if let Found::File(_, found) = self.dir.find(&name, None)? {
                left.push(Left {
                    name,
                    bytes: found.len(),
                    modified: found.modified().ok(),
                });
            }
        }
        Ok(left)
    }
}

/// 記録から読めたもの。
#[derive(Debug, Clone, PartialEq)]
pub struct Recovered {
    pub origin: Origin,
    /// 記録を始めたときの状態に、読めた編集の行を順に当てたセッション。
    pub session: Session,
    /// 当てた編集の行の数 (下書きは、数えない)。
    pub entries: u64,
    /// 録っている途中で落ちた演奏。もう `session` に並べてある。
    pub performance: Option<Relaid>,
    /// 弾いている途中で落ちたノートを、置いたところ。置けなければ、その理由。もう `session` に入れてある。
    pub notes: Option<Result<NotedAt, String>>,
    /// 最後の行が読めなかった (書いている途中で止まった) ので、落としたか。落としたのは、その 1 行だけ:
    /// 答える前に止まった編集 1 つぶん。その前までは、すべて当ててある。
    pub torn: bool,
}

/// 記録を当て直さずに分かること: どの文書の記録で、編集の行がいくつあるか。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Outline {
    pub origin: Origin,
    /// 書き終わっている編集の行の数 (下書きは、数えない)。行の中身は確かめていない (確かめるのは [`read`])。
    /// 読む量の上限を超えるので数えなかったなら `None`。
    pub entries: Option<u64>,
}

/// 記録の先頭の行を読み、編集の行を数える。記録を始めたときのセッション (大きいことがある) は、読まずに飛ばす。
///
/// 編集の行が [`COUNTED_BYTES_EACH`] か `budget` (まだ読んでよいバイト数。読んだぶん減る) より長ければ、1 バイトも読まずに、
/// 数は不明とする。先頭の行 (長さに上限がある) は、いつも読む。
///
/// # Errors
///
/// 読めないとき、aoto の記録でないとき、いまの aoto より新しい版のとき。
pub fn outline(path: &Path, budget: &mut u64) -> Result<Outline, JournalError> {
    use std::io::{BufRead, BufReader, Read, Seek, SeekFrom};
    let io = || JournalError::io(path);
    let mut file = File::open(path).map_err(io())?;
    let mut first = Vec::new();
    BufReader::new((&mut file).take(HEADER_BYTES))
        .read_until(b'\n', &mut first)
        .map_err(io())?;
    if first.pop() != Some(b'\n') {
        return Err(JournalError::damaged(path, "the first line is cut short"));
    }
    let header = header(path, &first)?;
    // 編集の行が始まるのは、先頭の行とセッションと、それぞれの改行のあと。
    let log = (first.len() as u64)
        .saturating_add(header.snapshot.bytes())
        .saturating_add(2);
    let length = file.metadata().map_err(io())?.len().saturating_sub(log);
    if length > COUNTED_BYTES_EACH.min(*budget) {
        return Ok(Outline {
            origin: header.origin,
            entries: None,
        });
    }
    *budget = budget.saturating_sub(length);
    file.seek(SeekFrom::Start(log)).map_err(io())?;
    let mut rest = BufReader::new(file.take(length));
    let mut entries = 0_u64;
    let mut line = Vec::new();
    while rest.read_until(b'\n', &mut line).map_err(io())? > 0 {
        let is_draft = line
            .get(SEALED..)
            .is_some_and(|own| DRAFTS.iter().any(|draft| own.starts_with(draft)));
        if line.ends_with(b"\n") && !is_draft {
            entries = entries.saturating_add(1);
        }
        line.clear();
    }
    Ok(Outline {
        origin: header.origin,
        entries: Some(entries),
    })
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
    if seal(&header.origin, &header.snapshot).ok().as_ref() != Some(&header.seal) {
        return Err(JournalError::damaged(
            path,
            "its first line (which file the work was done on) does not match its checksum",
        ));
    }
    Ok(header)
}

/// 記録を読んで、最後に書き留めた状態を作り直す。記録そのものは変えない。
///
/// # Errors
///
/// 読めないとき、先頭の行・記録を始めたときのセッション・うしろに行が続いている編集の行が壊れているとき
/// ([`JournalError::Damaged`])、編集の行を当て直せないとき ([`JournalError::Replay`])。
/// 大きすぎて終わりまで読めないとき ([`JournalError::TooLarge`])。
/// 最後の行が欠けているだけなら、失敗ではない: その行を落として読み、落としたことを [`Recovered::torn`] に出す。
pub fn read(path: &Path) -> Result<Recovered, JournalError> {
    use std::io::Read;
    let too_large = || JournalError::TooLarge {
        path: path.to_owned(),
        limit: READ_LIMIT_BYTES,
    };
    let file = File::open(path).map_err(JournalError::io(path))?;
    if file.metadata().map_err(JournalError::io(path))?.len() > READ_LIMIT_BYTES {
        return Err(too_large());
    }
    let mut content = Vec::new();
    // 長さを見たあとで伸びても、途中で切れたものを読まない。
    file.take(READ_LIMIT_BYTES + 1)
        .read_to_end(&mut content)
        .map_err(JournalError::io(path))?;
    if content.len() as u64 > READ_LIMIT_BYTES {
        return Err(too_large());
    }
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
    let (mut entries, mut edits) = (0_u64, 0_u64);
    let mut draft = Drafts::default();
    for (index, written) in rest.iter().enumerate() {
        let Some(json) = std::str::from_utf8(written)
            .ok()
            .and_then(|written| written.split_once(' '))
            .map(|(_, json)| json)
            .filter(|json| line(entries, json).as_bytes().strip_suffix(b"\n") == Some(*written))
        else {
            // 落としてよいのは、最後の行だけ (書いている途中で止まった 1 行)。うしろに何か続いているなら、
            // 書きかけではなく、壊れている: ここまでの状態を「取り戻せた」と言うと、うしろの編集を黙って捨てる。
            if index + 1 < rest.len() || torn {
                return Err(JournalError::damaged(
                    path,
                    format_args!(
                        "entry {} does not match its checksum, and there are entries after it",
                        entries + 1
                    ),
                ));
            }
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
        edits += u64::from(!entry.is_draft());
        draft.see(entry, &session);
    }
    let Laid { performance, notes } = draft.settle(&mut session);
    Ok(Recovered {
        origin: header.origin,
        session,
        entries: edits,
        performance,
        notes,
        torn,
    })
}
