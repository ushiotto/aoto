//! 保存していない作業を、アプリが落ちても取り戻せるようにする: 復旧用の記録 (ジャーナル) を置くフォルダの世話。
//!
//! 記録の形と読み書きは `aoto_file::recovery`。ここは、どの記録がいまの文書のもので、どれが前の起動の残したものかを持つ。
//!
//! - フォルダは、アプリ 1 つのもの。起動したアプリは、フォルダの `.lock` を排他して持ち続ける
//!   (同じフォルダを使う 2 つめのアプリは、記録なしで動く)。
//! - いまの文書の記録は `<文書の名前>.journal`。文書の名前は起動ごと・文書ごとに違うので、前の起動の記録を上書きしない。
//! - 起動したときにフォルダにあった記録は、どれも前の起動が残したもの (生きているアプリは、排他を持っている)。
//!   取り戻すか捨てるまで、そのまま残す。

use std::fs::File;
use std::path::{Path, PathBuf};

use aoto_core::Session;
use aoto_file::recovery::{self, Entry, Journal, JournalError, Origin, LOG_LIMIT_BYTES};
use aoto_file::Files;
use aoto_ipc::{DocumentId, Recoverable};

/// 記録のファイルの拡張子。
const EXTENSION: &str = "journal";

/// 足した行を、いくつごとにディスクへ書き出すか ([`Recovery::note`])。
///
/// 行は、足した時点で OS に渡っている。プロセスが落ちただけなら、通った編集は 1 つも失われない。
/// 電源が切れたときに失われうるのは、最後の書き出しよりあとの編集: 多くても、この数 - 1。
/// 編集が続かないときは、アプリ本体が時間で書き出す ([`crate::App::flush`])。
pub const SYNC_EVERY: u64 = 16;

/// 前の起動が残した記録 1 つ。
#[derive(Debug)]
struct Pending {
    journal: DocumentId,
    file: PathBuf,
    /// どの文書の記録か。先頭の行が読めなければ、その理由。
    origin: Result<Origin, String>,
}

/// 復旧用の記録のフォルダと、その中の記録。
pub(crate) struct Recovery {
    /// 記録を読み書きするファイルシステム (ふだんは本物のディスク。テストは、失敗を差し込んだものを渡す)。
    files: Box<dyn Files + Send>,
    dir: PathBuf,
    /// フォルダの排他。持っているあいだ、ほかのアプリはこのフォルダの記録に触らない。
    _lock: File,
    pending: Vec<Pending>,
    /// いまの文書の記録。保存していない編集がまだなければ `None`。
    journal: Option<Journal>,
    /// 最後に書き出してから足した行の数。
    since_sync: u64,
    /// 記録を書けなかった理由 (いまの文書の、最後の編集が書き留められていない)。次に書けたら消える。
    fault: Option<String>,
}

impl Recovery {
    /// `dir` を、このアプリの記録のフォルダにする。なければ作る。
    ///
    /// # Errors
    ///
    /// フォルダを作れない・読めないとき、ほかのアプリが同じフォルダを使っているとき。
    pub(crate) fn open(dir: &Path, files: Box<dyn Files + Send>) -> Result<Self, String> {
        let problem = |error: std::io::Error| format!("{}: {error}", dir.display());
        std::fs::create_dir_all(dir).map_err(problem)?;
        let lock = File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(dir.join(".lock"))
            .map_err(problem)?;
        match lock.try_lock() {
            Ok(()) => {}
            Err(std::fs::TryLockError::WouldBlock) => {
                return Err(format!(
                    "{}: another aoto app is using this recovery folder",
                    dir.display()
                ));
            }
            Err(std::fs::TryLockError::Error(error)) => return Err(problem(error)),
        }
        let mut pending = Vec::new();
        for entry in std::fs::read_dir(dir).map_err(problem)? {
            let file = entry.map_err(problem)?.path();
            let name = file.file_name().unwrap_or_default().to_string_lossy();
            if name.starts_with('.') && name.ends_with(".tmp") {
                // 止まった自分 (前の起動) の書きかけ。
                let _ = files.remove(&file);
                continue;
            }
            let journal = file
                .extension()
                .filter(|extension| *extension == EXTENSION)
                .and_then(|_| file.file_stem()?.to_str()?.parse::<DocumentId>().ok());
            if let Some(journal) = journal {
                let origin = recovery::origin(&file).map_err(|error| error.to_string());
                pending.push(Pending {
                    journal,
                    file,
                    origin,
                });
            }
        }
        // 一覧の順は OS によって違う。
        pending.sort_by_key(|pending| pending.journal.to_string());
        Ok(Self {
            files,
            dir: dir.to_owned(),
            _lock: lock,
            pending,
            journal: None,
            since_sync: 0,
            fault: None,
        })
    }

    fn file_of(&self, document: DocumentId) -> PathBuf {
        self.dir.join(format!("{document}.{EXTENSION}"))
    }

    /// 前の起動が残した記録の一覧。`current` は、いまの文書のファイル。
    pub(crate) fn recoverable(&self, current: Option<&Path>) -> Vec<Recoverable> {
        self.pending
            .iter()
            .map(|pending| {
                let path = pending.origin.as_ref().ok().map(|origin| &origin.path);
                Recoverable {
                    journal: pending.journal,
                    path: path
                        .and_then(Option::as_deref)
                        .map(|path| path.to_string_lossy().into_owned()),
                    current: path.is_some_and(|path| path.as_deref() == current),
                    problem: pending.origin.as_ref().err().cloned(),
                }
            })
            .collect()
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
    /// 消せないとき。その場合、記録は一覧に残る。
    pub(crate) fn discard(&mut self, journal: DocumentId) -> Result<(), JournalError> {
        if let Some(file) = self.pending(journal) {
            recovery::remove(&*self.files, file)?;
            self.pending.retain(|pending| pending.journal != journal);
        }
        Ok(())
    }

    /// 文書 `document` の記録を、`session` から始める (前のものがあれば置き換える)。
    ///
    /// # Errors
    ///
    /// 書けないとき。
    pub(crate) fn start(
        &mut self,
        document: DocumentId,
        origin: &Origin,
        session: &Session,
    ) -> Result<(), JournalError> {
        let journal = Journal::create(&*self.files, &self.file_of(document), origin, session)?;
        self.journal = Some(journal);
        self.since_sync = 0;
        Ok(())
    }

    /// 文書 `document` で通った編集を書き留める。`session` は、その編集のあとの状態。
    ///
    /// 記録がまだなければ (保存してから最初の編集)、`session` から始める。あれば、1 行足す。
    /// 書けなくても、編集は通ったまま: 理由を覚えておき ([`Recovery::fault`])、次の編集で記録を作り直す。
    pub(crate) fn note(
        &mut self,
        document: DocumentId,
        origin: &Origin,
        session: &Session,
        entry: &Entry,
    ) {
        let appended = match &mut self.journal {
            Some(journal) if journal.log_bytes() <= LOG_LIMIT_BYTES => {
                self.since_sync += 1;
                journal.append(&*self.files, entry).and_then(|()| {
                    if self.since_sync >= SYNC_EVERY {
                        self.since_sync = 0;
                        journal.sync(&*self.files)?;
                    }
                    Ok(())
                })
            }
            // 記録がない (始めていない、前に書けなかった) か、行が増えすぎた。いまの状態から始め直す。
            _ => self.start(document, origin, session),
        };
        self.fault = appended.err().map(|error| {
            self.journal = None;
            error.to_string()
        });
    }

    /// 足した行を、ディスクに届くまで書き出す。
    pub(crate) fn flush(&mut self) {
        if let Some(journal) = &mut self.journal {
            self.since_sync = 0;
            if let Err(error) = journal.sync(&*self.files) {
                self.fault = Some(error.to_string());
                self.journal = None;
            }
        }
    }

    /// いまの文書 `document` の記録をやめて、消す (保存した、捨てた)。
    pub(crate) fn forget(&mut self, document: DocumentId) {
        self.journal = None;
        self.since_sync = 0;
        self.erase(document);
    }

    /// 文書 `document` の記録のファイルを消す。
    pub(crate) fn erase(&mut self, document: DocumentId) {
        self.fault = recovery::remove(&*self.files, &self.file_of(document))
            .err()
            .map(|error| error.to_string());
    }

    /// 記録の後始末ができなかった理由を覚えておく。
    pub(crate) fn keep_fault(&mut self, problem: String) {
        self.fault = Some(problem);
    }

    pub(crate) fn fault(&self) -> Option<&str> {
        self.fault.as_deref()
    }
}
