//! 保存していない作業を、アプリが落ちても取り戻せるようにする: 復旧用の記録 (ジャーナル) を置くフォルダの世話。
//!
//! 記録の形と読み書きは `aoto_file::recovery`。ここは、どの記録がいまの文書のもので、どれが前の起動の残したものかを持つ。
//!
//! - フォルダは、アプリ 1 つのもの。起動したアプリは、フォルダの `.lock` を排他して持ち続ける
//!   (同じフォルダを使う 2 つめのアプリは、記録なしで動く)。この利用者だけが読めるフォルダで (0700)、
//!   aoto が記録のために作ったものでなければ、使わない (`aoto_file::recovery::Folder`)。
//! - 記録が働いているかどうかは、[`Recovery::protection`] が言う。働かなくなったら、働いていると確かめ直せるまで戻さない。
//! - いまの文書の記録は `<文書の名前>.journal`。文書の名前は起動ごと・文書ごとに違うので、前の起動の記録を上書きしない。
//! - 起動したときにフォルダにあった記録は、どれも前の起動が残したもの (生きているアプリは、排他を持っている)。
//!   取り戻すか捨てるまで、そのまま残す。
//! - まだ保存していない文書の音声ファイルは、記録の隣の `<文書の名前>.assets/`。**ここは、それを消さない**: 保存しても、捨てても、
//!   終えても、消すのは記録だけ。記録のないフォルダは、次の起動が中のものを隔離し、30 日たってから消す ([`assets::retire`])。
//! - 記録の頭 (文書のまるごと) は、書く先があれば、アプリの錠の外で書く ([`apart`])。

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use aoto_core::Session;
use aoto_file::recovery::{
    self, Entry, Folder, Journal, JournalError, Origin, Outline, Ready, COUNTED_BYTES_TOTAL,
    LOG_LIMIT_BYTES,
};
use aoto_file::{assets, AssetFolder, FileError, Identity, LeftFile, Takes};
use aoto_ipc::{DocumentId, EditCount, Protection, Recoverable};

use crate::jobs::Disk;

mod apart;

use apart::Attempt;
pub(crate) use apart::Gate;
pub use apart::{Journalist, Writing, Written};

/// 記録のファイルの拡張子。
const EXTENSION: &str = "journal";

/// 足した行を、いくつごとにディスクへ書き出すか ([`Recovery::note`])。
///
/// 行は、足した時点で OS に渡っている。プロセスが落ちただけなら、通った編集は 1 つも失われない。
/// 電源が切れたときに失われうるのは、最後の書き出しよりあとの依頼: 多くても、この数 - 1
/// (まとめて実行した編集 `batch` は、中のコマンドがいくつあっても 1 つの依頼)。
/// 編集が続かないときは、アプリ本体が時間で書き出す ([`crate::App::flush`])。
pub const SYNC_EVERY: u64 = 16;

/// 録っている演奏の下書き ([`Entry::Draft`]) を書く間隔の、いちばん短いもの。落ちたときに失う演奏は、多くて、およそこれだけ。
pub const DRAFT_EVERY: Duration = Duration::from_secs(4);

/// 下書きだけで記録が [`LOG_LIMIT_BYTES`] まで伸びるのに、少なくともこれだけかける: 大きな下書きほど、間をあける。
/// 上限まで伸びると、記録を、文書のまるごとから始め直すことになる。
const DRAFTS_FILL_THE_LOG_IN: Duration = Duration::from_secs(100);

/// 下書きを書けなかったとき、次に試すまで。そのあいだに編集が通れば、記録は、そのときに作り直す。
const DRAFT_AGAIN: Duration = Duration::from_secs(60);

/// 前の起動が残した記録の、大きさの合計の上限。
///
/// 前の起動の記録は、取り戻すか捨てるまで残す (黙って消さない)。だから、落ちるたびに増える。合計がこれを超えているあいだは、
/// 新しい記録を書き始めない: いちばん古い記録の名前と合計を理由にして、守りが弱まったと知らせる
/// ([`Protection::Degraded`])。取り戻すか捨てて合計が下がれば、次の編集からまた書き留める。
/// 記録 1 つは、多くてもプロジェクトファイルの上限 (256 MiB) + 編集の行 (4 MiB) なので、これは 4 つぶんほど。
pub const PENDING_LIMIT_BYTES: u64 = 1024 * 1024 * 1024;

/// 1 度の起動で、隔離する前に中身を確かめる音声ファイルの、大きさの合計の目安。残りは、次の起動で。
const RETIRED_BYTES: u64 = 512 * 1024 * 1024;

/// 前の起動が残した記録 1 つ。
#[derive(Debug)]
struct Pending {
    journal: DocumentId,
    file: PathBuf,
    bytes: u64,
    modified: Option<std::time::SystemTime>,
    /// どの文書の記録で、編集の行がいくつあるか。先頭の行が読めなければ、その理由。
    outline: Result<Outline, String>,
}

/// 復旧用の記録のフォルダと、その中の記録。
pub(crate) struct Recovery {
    /// 記録を読み書きするファイルシステム (ふだんは本物のディスク。テストは、失敗を差し込んだものを渡す)。
    files: Disk,
    /// フォルダと、その排他。持っているあいだ、ほかのアプリはこのフォルダの記録に触らない。
    folder: Folder,
    pending: Vec<Pending>,
    /// いまの文書の記録。保存していない編集がまだなければ `None`。
    journal: Option<Journal>,
    /// 最後に書き出してから足した行の数。
    since_sync: u64,
    /// 記録が働かなかった理由 (書き留められていない編集がある、後始末ができなかった)。
    /// 消えるのは、いまの状態を記録として新しく書き、ディスクに届かせられたとき ([`Recovery::start`]) だけ。
    fault: Option<String>,
    /// いまの記録にある、録っている演奏の下書き。記録を始め直したら、また書く。
    draft: Option<Ready>,
    /// 次の下書きを書いてよくなる時刻 (呼び手の時計)。
    draft_from: Duration,
    /// 記録の頭を、錠の外で書く先。なければ、錠の中で書く。
    journalist: Option<Box<dyn Journalist>>,
    /// 錠の外で進んでいる書き始め。
    attempt: Option<Attempt>,
    /// これまでの書き始めの数。
    attempts: u64,
    /// 行がこれより長くなるまで、始め直しを試さない (前の試みが、うまくいかなかった)。
    retry_beyond: u64,
    /// 行がこれより長くなったら、記録を始め直す ([`LOG_LIMIT_BYTES`]。テストは、短くする)。
    limit: u64,
    /// いま実行している依頼の答えを、すぐに言う ([`Recovery::asked`])。
    at_once: bool,
    /// いま実行している依頼が、編集を書き留めたか。
    noted: bool,
}

/// フォルダを使えた・記録を書けた、とは言えない理由。
pub(crate) type Problem = String;

impl Recovery {
    /// `dir` を、このアプリの記録のフォルダにする。なければ作る。
    ///
    /// # Errors
    ///
    /// フォルダを作れない・読めないとき、aoto の記録のフォルダではないとき、ほかのアプリが同じフォルダを使っているとき
    /// ([`Folder::open`])。
    pub(crate) fn open(dir: &Path, files: Disk) -> Result<Self, Problem> {
        let folder = Folder::open(&*files, dir).map_err(|error| error.to_string())?;
        let mut left = folder
            .files(EXTENSION)
            .map_err(|error| format!("{}: {error}", dir.display()))?;
        // 編集の数を数えるために読む量は、合わせて上限まで。新しい記録から数える (取り戻すかを決めるのは、たいてい最後の作業)。
        left.sort_by_key(|left| std::cmp::Reverse(left.modified));
        let mut budget = COUNTED_BYTES_TOTAL;
        let mut pending = Vec::new();
        for left in left {
            let file = dir.join(&left.name);
            let journal = file
                .file_stem()
                .and_then(|stem| stem.to_str()?.parse::<DocumentId>().ok());
            if let Some(journal) = journal {
                let outline =
                    recovery::outline(&file, &mut budget).map_err(|error| error.to_string());
                pending.push(Pending {
                    journal,
                    file,
                    bytes: left.bytes,
                    modified: left.modified,
                    outline,
                });
            }
        }
        // 一覧の順は OS によって違う。
        pending.sort_by_key(|pending| pending.journal.to_string());
        let recovery = Self {
            files,
            folder,
            pending,
            journal: None,
            since_sync: 0,
            fault: None,
            draft: None,
            draft_from: Duration::ZERO,
            journalist: None,
            attempt: None,
            attempts: 0,
            retry_beyond: 0,
            limit: LOG_LIMIT_BYTES,
            at_once: false,
            noted: false,
        };
        recovery.retire_orphans();
        Ok(recovery)
    }

    /// 記録のない文書の音声ファイルを隔離する (保存した・捨てた文書のもの、取り込んで記録する前に落ちたもの)。
    /// 記録の名前のファイルがあれば、読めなくても触らない。できなくても、起動は続ける (次の起動が、また試す)。
    fn retire_orphans(&self) {
        let Ok(names) = self.folder.names() else {
            return;
        };
        let keep = self.assets_on_disk().ok();
        for name in &names {
            let document = name.to_str().and_then(|name| name.strip_suffix(".assets"));
            let Some(document) = document.and_then(|name| name.parse::<DocumentId>().ok()) else {
                continue;
            };
            let journal = format!("{document}.{EXTENSION}");
            if names.iter().any(|name| name.to_str() == Some(&journal)) {
                continue;
            }
            let _ = self.assets_of(document).and_then(|folder| {
                assets::retire(&*self.files, &folder, keep.as_ref(), RETIRED_BYTES)
            });
        }
    }

    /// ディスクにいまある記録すべて (いまの起動のものも) が指す音声ファイル。
    ///
    /// # Errors
    ///
    /// 1 つでも、読めない・終わりが欠けている・記録の名前なのにふつうのファイルでないものがあるとき。その理由。
    pub(crate) fn assets_on_disk(&self) -> Result<BTreeSet<Identity>, Problem> {
        let shown = self.folder.path().display();
        if !self.folder.is_in_place() {
            return Err(format!(
                "the folder for unsaved work was moved or replaced ({shown}), so what unsaved work uses is unknown"
            ));
        }
        let names = self.folder.names().map_err(|error| {
            format!("the folder for unsaved work cannot be read ({shown}: {error})")
        })?;
        let mut used = BTreeSet::new();
        for name in names {
            let file = self.folder.path().join(name);
            if file
                .extension()
                .is_none_or(|extension| extension != EXTENSION)
            {
                continue;
            }
            let unknown = |problem: &str| {
                format!(
                    "the unsaved work in {} cannot be read to its end ({problem}), so which audio files it uses \
                     is unknown. Recover it or discard it first (`aoto --live show` lists it under \"recovery\")",
                    file.display()
                )
            };
            let regular = std::fs::symlink_metadata(&file).is_ok_and(|found| found.is_file());
            if !regular {
                return Err(unknown("it is not a file"));
            }
            let work = recovery::read(&file).map_err(|error| unknown(&error.to_string()))?;
            if work.torn {
                return Err(unknown("its last entry is cut short"));
            }
            used.extend(work.session.asset_contents());
        }
        Ok(used)
    }

    /// 録音したテイクの置き場。
    pub(crate) fn takes(&self) -> std::io::Result<Takes> {
        self.folder.takes(&*self.files)
    }

    fn file_of(&self, document: DocumentId) -> PathBuf {
        self.folder.path().join(format!("{document}.{EXTENSION}"))
    }

    /// 前の起動が残した記録の一覧。`current` は、いまの文書のファイル。
    pub(crate) fn recoverable(&self, current: Option<&Path>) -> Vec<Recoverable> {
        self.pending
            .iter()
            .map(|pending| {
                let outline = pending.outline.as_ref();
                let path = outline.ok().map(|outline| &outline.origin.path);
                Recoverable {
                    journal: pending.journal,
                    path: path
                        .and_then(Option::as_deref)
                        .map(|path| path.to_string_lossy().into_owned()),
                    current: path.is_some_and(|path| path.as_deref() == current),
                    bytes: pending.bytes,
                    modified_ms: pending.modified.and_then(|modified| {
                        let since = modified.duration_since(std::time::UNIX_EPOCH).ok()?;
                        u64::try_from(since.as_millis()).ok()
                    }),
                    // 記録は、編集が 1 つ通ったあとの状態から始まる。その 1 つは、行にはならない。
                    edits: outline.ok().map(|outline| match outline.entries {
                        Some(entries) => EditCount::AtLeast {
                            count: entries.saturating_add(1),
                        },
                        None => EditCount::Unknown,
                    }),
                    problem: outline.err().cloned(),
                }
            })
            .collect()
    }

    /// 前の起動が残した記録の、大きさの合計。
    pub(crate) fn pending_bytes(&self) -> u64 {
        self.pending
            .iter()
            .fold(0, |total, pending| total.saturating_add(pending.bytes))
    }

    /// 前の起動の記録が上限を超えているなら、その知らせ (合計と、いちばん古い記録)。
    fn over_the_limit(&self) -> Option<Problem> {
        let total = self.pending_bytes();
        let oldest = self.pending.iter().min_by_key(|pending| pending.modified)?;
        (total > PENDING_LIMIT_BYTES).then(|| {
            format!(
                "unsaved work from previous runs takes {total} bytes, more than the limit of \
                 {PENDING_LIMIT_BYTES} bytes, so new edits are not being journalled. Nothing was removed. \
                 Recover or discard previous work, the oldest first: {} \
                 (`aoto --live recover {}` / `aoto --live recovery-discard {}`). The journals are in {}",
                oldest.journal,
                oldest.journal,
                oldest.journal,
                self.folder.path().display()
            )
        })
    }

    /// 保存していない編集が、いま守られているか。
    pub(crate) fn protection(&self) -> Protection {
        let fault = || self.fault.clone().or_else(|| self.lost());
        match self.over_the_limit().or_else(fault) {
            Some(reason) => Protection::Degraded { reason },
            None => Protection::Protected,
        }
    }

    /// 前の記録がないまま、書く側が消えたなら、その理由。
    fn lost(&self) -> Option<Problem> {
        let attempt = self.attempt.as_ref().filter(|_| self.journal.is_none());
        attempt.and_then(Attempt::lost)
    }

    /// 記録の頭を、これからは `journalist` に任せる。
    pub(crate) fn hand_to(&mut self, journalist: Box<dyn Journalist>) {
        self.journalist = Some(journalist);
    }

    /// 依頼を 1 つ実行しはじめる。`at_once` なら、答えを待たせられない: 記録の頭が要れば、錠の中で書く。
    pub(crate) fn asked(&mut self, at_once: bool) {
        self.at_once = at_once;
        self.noted = false;
    }

    /// 依頼を実行し終えた。その答えを止めておく門があれば返す。`tells` は、ほかの編集の結果を答える依頼か。
    pub(crate) fn done(&mut self, tells: bool) -> Option<Arc<Gate>> {
        self.at_once = false;
        let noted = std::mem::take(&mut self.noted);
        // 前の記録があれば、編集はもうそこにある。
        let attempt = self.attempt.as_ref().filter(|_| self.journal.is_none());
        (attempt.filter(|_| noted || tells)).map(|own| Arc::clone(&own.gate))
    }

    /// 前の起動が残した記録 `journal` のファイル。
    pub(crate) fn pending(&self, journal: DocumentId) -> Option<&Path> {
        self.pending
            .iter()
            .find(|pending| pending.journal == journal)
            .map(|pending| pending.file.as_path())
    }

    /// 前の起動が残した記録 `journal` を消す。
    ///
    /// # Errors
    ///
    /// 消せないとき ([`JournalError::Io`])。その場合、記録はディスクにも一覧にも残る。
    /// 消したが、そのことを書き出せなかったとき ([`JournalError::NotDurable`])。その場合、記録はディスクにも一覧にもない。
    pub(crate) fn discard(&mut self, journal: DocumentId) -> Result<(), JournalError> {
        let Some(file) = self.pending(journal) else {
            return Ok(());
        };
        let removed = recovery::remove(&*self.files, file);
        if matches!(removed, Ok(()) | Err(JournalError::NotDurable { .. })) {
            self.pending.retain(|pending| pending.journal != journal);
        }
        removed
    }

    /// 文書 `document` の記録を、`session` から始める (前のものがあれば置き換える)。
    /// 通ったら、記録は働いている: いまの状態が、まるごとディスクに届いた。
    ///
    /// # Errors
    ///
    /// 書けないとき、前の起動の記録が上限を超えているとき。その名前に記録がなかったなら、失敗のあとも、ない。
    pub(crate) fn start(
        &mut self,
        document: DocumentId,
        origin: &Origin,
        session: &Session,
    ) -> Result<(), Problem> {
        if let Some(full) = self.over_the_limit() {
            return Err(full);
        }
        let journal = Journal::create(&*self.files, &self.file_of(document), origin, session)
            .map_err(|error| error.to_string())?;
        self.journal = Some(journal);
        self.is_working();
        Ok(())
    }

    /// 記録は、いま、まるごとディスクに届いた。進んでいた書き始めは、もう要らない。
    fn is_working(&mut self) {
        self.since_sync = 0;
        self.retry_beyond = 0;
        self.fault = None;
        self.give_up();
    }

    /// 進んでいる書き始めを、なかったことにする: 書き終えても、名前は付かない ([`Recovery::written`])。待っている答えは、いまの守りの状態で放す。
    fn give_up(&mut self) {
        if let Some(attempt) = self.attempt.take() {
            attempt.gate.open(self.protection());
        }
    }

    /// 記録を、`session` から始める。書く先があり、答えを待たせてよければ、錠の外で。
    fn begin(
        &mut self,
        document: DocumentId,
        origin: &Origin,
        session: &Session,
    ) -> Result<(), Problem> {
        if self.journalist.is_none() || self.at_once {
            return self.start_with_draft(document, origin, session);
        }
        if let Some(full) = self.over_the_limit() {
            return Err(full);
        }
        self.attempts = self.attempts.saturating_add(1);
        let place = (self.file_of(document), origin);
        let files = Arc::clone(&self.files);
        let (mut attempt, writing) = Attempt::new(self.attempts, files, place, session);
        let journalist = self.journalist.as_mut();
        if journalist.is_none_or(|own| own.start(writing).is_err()) {
            // 書く先がもうない。待たせずに、ここで書く。
            return self.start_with_draft(document, origin, session);
        }
        attempt.keep(self.draft.iter().cloned().collect());
        self.attempt = Some(attempt);
        Ok(())
    }

    /// 書く側が消えていたら、その書き始めを片付ける。
    fn tidy(&mut self) {
        if let Some(lost) = self.attempt.as_ref().and_then(Attempt::lost) {
            self.attempt = None;
            self.could_not_begin(lost);
        }
    }

    /// 書き始めが、名前を付ける前にだめになった。前の記録があれば、そこに足し続ける。
    fn could_not_begin(&mut self, problem: Problem) {
        match &self.journal {
            Some(journal) => {
                self.retry_beyond = journal.log_bytes().saturating_add(self.limit);
            }
            None => self.fault = Some(problem),
        }
    }

    /// 錠の外で書き終えたものに、そのあいだの編集を足して、記録の名前を付ける。もう要らないものなら、消す。
    pub(crate) fn written(&mut self, written: Written) {
        let (outcome, _ticket) = written.of(self.attempt.as_ref());
        let (Some(outcome), Some(attempt)) = (outcome, self.attempt.as_ref()) else {
            return;
        };
        match outcome {
            Ok(unplaced) => match unplaced.place(&*self.files, &attempt.kept) {
                Ok(journal) => {
                    self.journal = Some(journal);
                    self.is_working();
                }
                Err(error) => self.failed_if(Err(error.to_string())),
            },
            Err(problem) => {
                self.could_not_begin(problem);
                self.give_up();
            }
        }
    }

    /// 書き始めている途中なら、待たずに、ここで書き終える (アプリが終わる)。
    pub(crate) fn settle(&mut self, document: DocumentId, origin: &Origin, session: &Session) {
        self.tidy();
        if self.attempt.is_some() && self.journal.is_none() {
            let started = self.start_with_draft(document, origin, session);
            self.failed_if(started);
        }
    }

    /// いまの文書 `document` の記録を、`session` から始め直す。いま書いている記録には、もう足さない: その出どころ (文書の場所) は
    /// 古いかもしれず、置き換えたあとで失敗したなら、フォルダにないファイルかもしれない。
    ///
    /// 書けなければ、守りが弱まったと知らせ、次の編集が記録を作り直す。それまでは、ディスクに前の記録が残っていれば、そこまでを取り戻せる。
    pub(crate) fn restart(&mut self, document: DocumentId, origin: &Origin, session: &Session) {
        self.journal = None;
        let started = self.start_with_draft(document, origin, session);
        self.failed_if(started);
    }

    /// [`Recovery::start`] のあと、録っている演奏の下書きがあれば、それも書く。
    fn start_with_draft(
        &mut self,
        document: DocumentId,
        origin: &Origin,
        session: &Session,
    ) -> Result<(), Problem> {
        self.start(document, origin, session)?;
        self.append_draft()
    }

    fn append_draft(&mut self) -> Result<(), Problem> {
        let (Some(journal), Some(draft)) = (&mut self.journal, &self.draft) else {
            return Ok(());
        };
        self.since_sync += 1;
        let appended = journal.append_ready(&*self.files, draft);
        appended.map_err(|error| error.to_string())
    }

    fn failed_if(&mut self, done: Result<(), Problem>) {
        if let Err(problem) = done {
            self.journal = None;
            self.fault = Some(problem);
            self.give_up();
        }
    }

    /// 通った編集 (か下書き) の行を足す。記録がなければ、`session` から始める (`session` は、行のすべてのあとの状態)。
    fn put(
        &mut self,
        lines: Vec<Ready>,
        document: DocumentId,
        origin: &Origin,
        session: &Session,
    ) -> Result<(), Problem> {
        self.tidy();
        let apart = self.journalist.is_some() && !self.at_once;
        let Some(journal) = &mut self.journal else {
            // 錠の外で書いているなら、そこに足すまで取っておく。
            return if apart && self.attempt.is_some() {
                self.keep(lines)
            } else {
                self.begin(document, origin, session)
            };
        };
        // 行が増えすぎた。いまの状態から始め直す。
        let limit = self.limit;
        let full = |bytes: u64| bytes > limit;
        if full(journal.log_bytes()) && !apart {
            return self.start_with_draft(document, origin, session);
        }
        for own in &lines {
            self.since_sync += 1;
            (journal.append_ready(&*self.files, own)).map_err(|error| error.to_string())?;
        }
        if self.since_sync >= SYNC_EVERY {
            self.since_sync = 0;
            (journal.sync(&*self.files)).map_err(|error| error.to_string())?;
        }
        let bytes = journal.log_bytes();
        if self.attempt.is_some() {
            self.keep(lines)
        } else if full(bytes) && bytes > self.retry_beyond {
            // 行は、もう前の記録にある。始め直しが済むまで、足し続ける。
            self.begin(document, origin, session)
        } else {
            Ok(())
        }
    }

    /// 錠の外で書いているあいだに通ったものを、取っておく。たまりすぎたら (書き終わらないほど遅いディスク)、その書き始めはあきらめる。
    fn keep(&mut self, lines: Vec<Ready>) -> Result<(), Problem> {
        let kept = self.attempt.as_mut().map_or(0, |own| own.keep(lines));
        if kept <= self.limit {
            return Ok(());
        }
        let slow = "the disk is too slow to begin the recovery journal".to_owned();
        if self.journal.is_none() {
            return Err(slow);
        }
        self.could_not_begin(slow);
        self.give_up();
        Ok(())
    }

    /// いま (`now`)、録っている演奏の下書きを書いてよいか。
    pub(crate) fn takes_draft(&self, now: Duration) -> bool {
        now >= self.draft_from
    }

    /// 下書きが、いまの記録にあるか。
    pub(crate) const fn has_draft(&self) -> bool {
        self.draft.is_some()
    }

    /// 録っている演奏の下書きを書く。前のものと同じなら、書かない。記録がなければ、始める。
    ///
    /// 書けなければ、編集と同じに、理由を覚えておく。演奏も録音も、そのまま続く。
    pub(crate) fn draft(
        &mut self,
        (document, now): (DocumentId, Duration),
        origin: &Origin,
        session: &Session,
        draft: Ready,
    ) {
        let share = draft.bytes() as f64 / LOG_LIMIT_BYTES as f64;
        self.draft_from = now + DRAFT_EVERY.max(DRAFTS_FILL_THE_LOG_IN.mul_f64(share));
        let begun = self.journal.is_some() || self.attempt.is_some();
        if begun && self.draft.as_ref() == Some(&draft) {
            return;
        }
        self.draft = Some(draft.clone());
        let written = self.put(vec![draft], document, origin, session);
        if written.is_err() {
            self.draft_from = now + DRAFT_AGAIN;
        }
        self.failed_if(written);
    }

    /// 演奏が、何も並べずに終わった: 下書きをなかったことにする。`dirty` は、ほかに保存していない編集があるか。
    pub(crate) fn drop_draft(
        &mut self,
        document: DocumentId,
        origin: &Origin,
        session: &Session,
        dirty: bool,
    ) {
        if self.draft.is_none() {
            return;
        }
        if dirty {
            let empty = Entry::Draft {
                performed: Vec::new(),
                lines: Vec::new(),
            };
            self.note(document, origin, session, &[empty]);
        } else {
            self.forget(document);
        }
    }

    /// 下書きのあった演奏は、もういまの文書のものではない。記録には触らない。
    pub(crate) fn lose_draft(&mut self) {
        self.draft = None;
        self.draft_from = Duration::ZERO;
    }

    /// 文書 `document` で通った編集 `entries` を、順に書き留める。`session` は、そのすべてのあとの状態。
    ///
    /// 記録がまだなければ (保存してから最初の編集)、`session` から始める。あれば、編集 1 つに 1 行足す。
    /// 書けなくても、編集は通ったまま: 理由を覚えておき ([`Recovery::protection`])、次の編集で記録を作り直す。
    pub(crate) fn note(
        &mut self,
        document: DocumentId,
        origin: &Origin,
        session: &Session,
        entries: &[Entry],
    ) {
        let ends = |own: &Entry| {
            matches!(own, Entry::Perform { .. } | Entry::Noted { .. }) || own.is_draft()
        };
        if entries.iter().any(ends) {
            self.lose_draft();
        }
        self.noted = true;
        let lines: Result<Vec<Ready>, _> = entries.iter().map(Entry::ready).collect();
        let appended = lines
            .map_err(|error| error.to_string())
            .and_then(|lines| self.put(lines, document, origin, session));
        self.failed_if(appended);
    }

    /// これから保存すること ([`Entry::Saving`]) を書いて、ディスクに届かせる。
    ///
    /// 記録の頭を錠の外で書いているだけなら、そこに足すまで取っておく (名前の付いた記録がないので、落ちれば、残るのはファイルだけ)。
    /// ただし、消せなかった・書けなかった記録が、まだディスクにあるかもしれなければ (`fault`)、待たない: それは、これから書く中身を知らず、
    /// 落ちたあとの `recover` が、保存したファイルを、人の変更だと断る。いまの状態から、曲より先に書く。名前は同じ (文書 1 つに 1 つ)
    /// なので、残っていた記録は置き換わり、2 つ並ぶことはない: ディスクにあるのは、いつも、曲を知っている記録か、何もないか。
    /// それも書けなければ、残っていた記録のまま、保存は進む ([`Recovery::protection`] が弱まったと言う)。
    /// 書けなければ、`origin` と `session` (保存する、いまの状態) から始め直す: ファイルにあるかもしれない中身は、先頭の行に入る。
    pub(crate) fn saving(
        &mut self,
        saving: &Entry,
        document: DocumentId,
        origin: &Origin,
        session: &Session,
    ) {
        self.tidy();
        let written = saving.ready().and_then(|line| {
            if let Some(attempt) = &mut self.attempt {
                attempt.keep(vec![line.clone()]);
            }
            let Some(journal) = &mut self.journal else {
                return Ok(self.attempt.is_some() && self.fault.is_none());
            };
            self.since_sync = 0;
            journal.append_ready(&*self.files, &line)?;
            journal.sync(&*self.files)?;
            Ok(true)
        });
        if !matches!(written, Ok(true)) {
            let mut origin = origin.clone();
            origin.see(saving);
            self.restart(document, &origin, session);
        }
    }

    /// 保存が済んだこと ([`Entry::Saved`]) を書いて、ディスクに届かせる。`origin` は、済んだあとの出どころ。
    ///
    /// 記録がなければ、書くことはない (次の編集が、`origin` から始める)。書けなければ、始め直す。
    pub(crate) fn settled(
        &mut self,
        saved: &Entry,
        document: DocumentId,
        origin: &Origin,
        session: &Session,
    ) {
        self.tidy();
        let written = saved.ready().and_then(|line| {
            if let Some(attempt) = &mut self.attempt {
                attempt.keep(vec![line.clone()]);
            }
            let Some(journal) = &mut self.journal else {
                return Ok(());
            };
            self.since_sync = 0;
            journal.append_ready(&*self.files, &line)?;
            journal.sync(&*self.files)
        });
        if written.is_err() {
            self.restart(document, origin, session);
        }
    }

    /// いまの文書の記録を、書き出してから手放す。ファイルは残る。
    pub(crate) fn leave(&mut self) {
        self.flush();
        self.journal = None;
        self.since_sync = 0;
        self.lose_draft();
        self.retry_beyond = 0;
        self.give_up();
    }

    /// いまの文書の記録を始めておらず、守りが弱まってもいないか。
    pub(crate) const fn is_idle(&self) -> bool {
        self.journal.is_none() && self.attempt.is_none() && self.fault.is_none()
    }

    /// 足した行を、ディスクに届くまで書き出す。
    pub(crate) fn flush(&mut self) {
        self.tidy();
        if let Some(journal) = &mut self.journal {
            self.since_sync = 0;
            if let Err(error) = journal.sync(&*self.files) {
                self.failed_if(Err(error.to_string()));
            }
        }
    }

    /// いまの文書 `document` の記録をやめて、消す (保存した、捨てた)。
    pub(crate) fn forget(&mut self, document: DocumentId) {
        self.journal = None;
        self.since_sync = 0;
        // まだ録っていれば、すぐに、また書く。
        self.lose_draft();
        self.erase(document);
        self.retry_beyond = 0;
        self.give_up();
    }

    /// 文書 `document` の記録のファイルを消す。音声ファイルには触らない。消せなければ、理由を覚えておく (次の起動で、前の起動の作業として並ぶ)。
    pub(crate) fn erase(&mut self, document: DocumentId) {
        if let Err(error) = recovery::remove(&*self.files, &self.file_of(document)) {
            self.fault = Some(error.to_string());
        }
    }

    /// 記録と、まだ保存していない文書の音声ファイルを置くフォルダ。
    pub(crate) fn path(&self) -> &Path {
        self.folder.path()
    }

    /// まだ保存していない文書 `document` の、音声ファイルのフォルダ (`<文書の名前>.assets`)。
    ///
    /// # Errors
    ///
    /// 記録のフォルダを開けないとき。
    pub(crate) fn assets_of(&self, document: DocumentId) -> Result<AssetFolder, FileError> {
        AssetFolder::staging(&*self.files, self.folder.path(), &document.to_string())
    }

    /// 文書 `document` の音声ファイルのうち、行き先に写せなかったもの `left` を、片付けずに残すと書き付ける。
    ///
    /// # Errors
    ///
    /// 書き付けられないとき。
    pub(crate) fn keep_behind(
        &self,
        document: DocumentId,
        left: &[LeftFile],
    ) -> Result<(), Problem> {
        let folder = self.assets_of(document);
        let kept = folder.and_then(|folder| assets::keep_behind(&*self.files, &folder, left));
        kept.map_err(|error| error.to_string())
    }

    /// [`Recovery::keep_behind`] の書き付けを取り下げる。できなくても、片付けないものが増えるだけ。
    pub(crate) fn forget_behind(&self, document: DocumentId) {
        let folder = self.assets_of(document);
        let _ = folder.and_then(|folder| assets::forget_behind(&*self.files, &folder));
    }

    /// 記録の後始末ができなかった理由を覚えておく。
    pub(crate) fn keep_fault(&mut self, problem: Problem) {
        self.fault = Some(problem);
    }
}

#[cfg(test)]
mod tests;
