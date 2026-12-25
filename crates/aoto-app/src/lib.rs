//! アプリケーション層。開いている文書 ([`Document`]) を持ち、状態を変える依頼をすべて 1 つの入口で受ける。
//!
//! ```text
//! 画面 (Tauri) ───────────────┐
//! aoto --live (IPC) ──────────┼─▶ App::execute(Request) ─▶ Document ─▶ Session::dispatch(Command)
//! aoto (ファイル) ─ execute_on_file ─┘                          └─▶ 音声スレッドへ渡す (publish)
//! ```
//!
//! - 依頼の型は [`aoto_ipc::Request`] そのもの。アプリと CLI が交わす型と、実行の入口が受ける型を分けない
//!   (2 つの enum を手でそろえ続けることになるため)。
//! - [`App::execute`] が失敗したら、何も変わらない (プロジェクト、再生、未保存の印、ファイルの場所、世代、通し番号、ディスクのファイル)。
//!   ディスクについての例外は 1 つだけ: 保存しようとした場所の隣に、排他のための `.<ファイル名>.lock` が新しくできることがある
//!   (消さない決まり。[`aoto_file::save`])。ほかのファイルは、書きかけを置く名前にもとからあったものも含めて、変わらない。
//! - 成功して、鳴らすものが変わりうる依頼のあとは、`App::new` に渡した `publish` が必ず 1 度呼ばれる
//!   (編集をまとめたバッチも、中のコマンドの数によらず 1 度。履歴も revision も 1 つぶん)。
//!   そう呼ぶ場所は 1 つだけ
//!   (音声スレッドへの受け渡しは、ここ 1 か所)。渡すかどうかは、依頼の variant ごとに `reaches_the_sound` が決める。
//! - ファイルは読み書きするが、スレッド・スレッドの間のロック・音声デバイス・ウィンドウは持たない。
//! - 保存していない編集は、復旧用の記録に書き留める ([`App::with_recovery`])。アプリが落ちても、次の起動の
//!   [`View::recovery`] に「前の起動の、保存していない作業」として並び、取り戻す ([`Request::Recover`]) か
//!   捨てる ([`Request::RecoveryDiscard`]) かを選べる。
//!
//! # 外からは変えられない
//!
//! [`App`] が見せる [`Document`] は読めるだけ。中の `Session` も `&` でしか届かないので、
//! `execute` を通らずにコマンドを実行する書き方は、どれもコンパイルできない。
//!
//! ```compile_fail,E0596
//! let app = aoto_app::App::new(aoto_core::Session::demo(), |_| {});
//! app.document().session().dispatch(&aoto_core::Command::Undo);
//! ```
//!
//! ```compile_fail,E0594
//! let app = aoto_app::App::new(aoto_core::Session::demo(), |_| {});
//! app.document().session().project().tempo = 1.0;
//! ```
//!
//! ```compile_fail,E0616
//! let mut app = aoto_app::App::new(aoto_core::Session::demo(), |_| {});
//! app.document.session.dispatch(&aoto_core::Command::Undo);
//! ```
//!
//! ```compile_fail,E0599
//! let mut app = aoto_app::App::new(aoto_core::Session::demo(), |_| {});
//! app.document_mut();
//! ```
//!
//! `Document` を作る関数は、このクレートの外からは呼べない。外で手に入る自分の `Document` は、
//! `App` が持っているものの写し (`clone`) だけ。
//!
//! ```compile_fail,E0624
//! aoto_app::Document::unsaved(aoto_core::Session::demo());
//! ```
//!
//! ```compile_fail,E0599
//! aoto_app::Document::default();
//! ```
//!
//! その写しも、外からは変えられない: 項目は非公開で、変える関数は呼べない
//! (写しを変えても `App` は変わらないが、変えた写しを「いまの文書」として扱う書き方を作らせない)。
//!
//! ```compile_fail,E0616
//! let app = aoto_app::App::new(aoto_core::Session::demo(), |_| {});
//! let mut document = app.document().clone();
//! document.session.dispatch(&aoto_core::Command::Undo);
//! ```
//!
//! ```compile_fail,E0616
//! let app = aoto_app::App::new(aoto_core::Session::demo(), |_| {});
//! let mut document = app.document().clone();
//! document.saved = document.session().position();
//! ```
//!
//! ```compile_fail,E0624
//! let app = aoto_app::App::new(aoto_core::Session::demo(), |_| {});
//! let mut document = app.document().clone();
//! document.dispatch(&aoto_core::Command::Undo, None, None);
//! ```
//!
//! ```compile_fail,E0624
//! let app = aoto_app::App::new(aoto_core::Session::demo(), |_| {});
//! let mut document = app.document().clone();
//! document.reset();
//! ```
//!
//! ```compile_fail,E0624
//! let app = aoto_app::App::new(aoto_core::Session::demo(), |_| {});
//! let mut document = app.document().clone();
//! document.transact(&[aoto_core::Command::TempoSet { bpm: 100.0 }], None, None);
//! ```
//!
//! ```compile_fail,E0624
//! let app = aoto_app::App::new(aoto_core::Session::demo(), |_| {});
//! let mut document = app.document().clone();
//! document.open(std::path::Path::new("song.aoto"));
//! ```
//!
//! ```compile_fail,E0624
//! let app = aoto_app::App::new(aoto_core::Session::demo(), |_| {});
//! let mut document = app.document().clone();
//! document.save(None, false);
//! ```
//!
//! `execute` が返す [`View`] は写し。書き換えても、アプリの状態は変わらない。
//!
//! ```
//! use aoto_ipc::Request;
//!
//! let mut app = aoto_app::App::new(aoto_core::Session::demo(), |_| {});
//! let mut view = app.execute(&Request::Show).expect("show");
//! view.project.tempo = 1.0;
//! view.dirty = true;
//! assert_eq!(app.document().session().project(), &aoto_core::Project::demo());
//! assert!(!app.document().dirty());
//! ```

mod document;
mod recovery;

use std::path::{Path, PathBuf};

use aoto_core::{CommandClass, CommandError, ProjectView, Session};
use aoto_file::recovery::Entry;
use aoto_file::{Disk, FileError, Files, Identity};
use aoto_ipc::{Answer, DocumentId, Failure, Refusal, Request, RequestClass, Response, View};

pub use document::{file_document, Document, ProjectFile};
use recovery::Recovery;
pub use recovery::SYNC_EVERY;

/// 依頼が通らなかった理由。
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Command(#[from] CommandError),
    #[error(transparent)]
    File(#[from] FileError),
    /// 再生のコマンドを、プロジェクトファイルに対して実行しようとした ([`execute_on_file`])。
    #[error("a project file does not store what is playing: playback needs the running app")]
    PlaybackNeedsApp,
    /// 新規・開く・保存、取り戻す・捨てるを、プロジェクトファイルに対して実行しようとした ([`execute_on_file`])。
    #[error("new / open / save / recover / recovery-discard act on the running app, not on a project file")]
    DocumentNeedsApp,
    /// その名前の、前の起動が残した作業はない。
    #[error(
        "there is no unsaved work named {journal} from a previous run \
         (the ones that exist are listed as \"recovery\" by `aoto --live show`)"
    )]
    NoSuchJournal { journal: DocumentId },
    /// 取り戻そうとした作業は、いまのファイルの中身から続くものではない。何も変えていない。
    #[error(
        "the unsaved work {journal} was done on {}, and that file has changed since (or is gone): \
         recovering it would not continue from what is in the file now. Nothing was changed. \
         To recover it anyway, add --force (`aoto --live recover {journal} --force`); \
         saving it over the file then needs `save --overwrite`. To drop it, `aoto --live recovery-discard {journal}`",
        path.display()
    )]
    JournalMismatch { journal: DocumentId, path: PathBuf },
    /// 依頼が前提にした文書が、いまの文書と違う。何も変えていない。
    #[error(
        "this is document {actual}, but the request expected document {expected} \
         (another project was opened or created since it was read, or it was read somewhere else): \
         read the project again and retry"
    )]
    StaleDocument {
        expected: DocumentId,
        actual: DocumentId,
    },
}

impl Error {
    /// 依頼の前提 (文書か revision) が、いまと違ったのか。
    #[must_use]
    pub fn is_stale(&self) -> bool {
        matches!(
            self,
            Self::StaleDocument { .. } | Self::Command(CommandError::StaleRevision { .. })
        )
    }

    /// ディスクのファイルが、信じていた中身と違ったのか (保存の競合、いまのファイルのものではない記録)。
    #[must_use]
    pub fn is_conflict(&self) -> bool {
        matches!(
            self,
            Self::File(FileError::Conflict { .. }) | Self::JournalMismatch { .. }
        )
    }

    /// ほかの aoto がファイルを書き換えている最中で、待つ時間を過ぎたのか。
    #[must_use]
    pub fn is_locked(&self) -> bool {
        matches!(self, Self::File(FileError::Locked { .. }))
    }
}

/// 開いている文書と、それを変える 1 つの入口。
pub struct App {
    document: Document,
    /// 状態の通し番号 ([`View::sequence`])。何かを変えうる依頼が通るたびに 1 増える。
    sequence: u64,
    /// 鳴らすものが変わりうる依頼が通るたびに、変わったあとの文書を受け取る。
    publish: Box<dyn FnMut(&Document) + Send>,
    /// 復旧用の記録。使わないアプリ ([`App::new`]、ファイルモード) と、フォルダを使えなかったアプリでは `None`。
    recovery: Option<Recovery>,
    /// 復旧用の記録のフォルダを使えなかった理由。
    recovery_refused: Option<String>,
}

impl App {
    /// `session` を、まだ保存していない文書として開いた状態から始める。
    ///
    /// `publish` は、音を鳴らす側へいまの状態を渡すためのもの。ここで 1 度 (最初の状態)、そのあとは
    /// プロジェクト・再生の状態・世代のどれかが変わりうる依頼が通るたびに、ちょうど 1 度呼ばれる
    /// (失敗した依頼、読むだけの依頼、保存では呼ばれない)。渡す先がなければ `|_| {}`。
    ///
    /// `publish` は [`App::execute`] の中から、`App` を `&mut` で借りたまま呼ばれる
    /// (アプリ本体では、`App` を入れた `Mutex` を持ったまま)。だから、`publish` の中では:
    ///
    /// - **`App` に戻らない。** 同じ `App` の `execute` や `document` を呼ぶ (その `Mutex` を取る) と、自分を待って止まる。
    /// - **待たない。** ファイル・通信・ほかのロックを待つあいだ、画面と CLI からの依頼がすべて止まる。
    ///
    /// 受け取った文書から要るものを写して、待たずに置ける場所 (待たない列など) に置くだけにする。
    #[must_use]
    pub fn new(session: Session, publish: impl FnMut(&Document) + Send + 'static) -> Self {
        Self::opening(Document::unsaved(session), publish)
    }

    /// [`App::new`] に加えて、保存していない編集を `recovery` (フォルダ) に書き留める。
    ///
    /// フォルダは、このアプリだけのもの (プロジェクトファイルの隣ではなく、アプリの状態を置く場所)。
    /// 起動したときにそこにあった記録は、前の起動が残した、保存していない作業として [`View::recovery`] に並ぶ。
    ///
    /// - **大きさ。** 記録 1 つは、セッション 1 つぶん (プロジェクトファイルの大きさの上限まで) + 編集の行
    ///   (`aoto_file::recovery::LOG_LIMIT_BYTES` を超えたら、いまの状態から始め直す)。いまの文書の記録は 1 つで、
    ///   保存・新規・開くで消える。前の起動の記録は、取り戻すか捨てるまで残る。
    /// - **失われうる範囲。** 通った編集は、依頼に答える前に記録へ渡す。アプリのプロセスが落ちただけなら、通った編集は
    ///   1 つも失われない。電源が切れたときは、最後にディスクへ書き出したあとの編集が失われうる: 書き出すのは
    ///   編集 [`SYNC_EVERY`] 個ごとと、[`App::flush`] を呼んだとき。
    /// - 記録を書くのは、依頼を実行するスレッド (制御側)。音声スレッドは触らない。
    ///
    /// フォルダを使えなければ (作れない、ほかのアプリが使っている)、記録なしで動く ([`App::recovery_fault`])。
    #[must_use]
    pub fn with_recovery(
        session: Session,
        recovery: &Path,
        publish: impl FnMut(&Document) + Send + 'static,
    ) -> Self {
        Self::with_recovery_on(session, recovery, Box::new(Disk), publish)
    }

    /// [`App::with_recovery`] を、記録を読み書きするファイルシステム (`files`) を決めて行う。
    /// テストが、失敗を差し込んだものや、操作を数えるものを渡す。
    #[must_use]
    pub fn with_recovery_on(
        session: Session,
        recovery: &Path,
        files: Box<dyn Files + Send>,
        publish: impl FnMut(&Document) + Send + 'static,
    ) -> Self {
        let mut app = Self::opening(Document::unsaved(session), publish);
        match Recovery::open(recovery, files) {
            Ok(recovery) => app.recovery = Some(recovery),
            Err(problem) => app.recovery_refused = Some(problem),
        }
        app
    }

    fn opening(document: Document, publish: impl FnMut(&Document) + Send + 'static) -> Self {
        let mut app = Self {
            document,
            sequence: 0,
            publish: Box::new(publish),
            recovery: None,
            recovery_refused: None,
        };
        (app.publish)(&app.document);
        app
    }

    /// いまの文書 (読むだけ)。
    #[must_use]
    pub fn document(&self) -> &Document {
        &self.document
    }

    /// いまの文書を、もう 1 度 `publish` に渡す。文書は何も変わらない (依頼ではない)。
    ///
    /// 音を鳴らす側の都合で、同じ状態から作り直してもらうためのもの: 音声デバイスが開いてサンプルレートが分かったとき、
    /// それまでに渡した状態を、そのレートで作り直す。
    pub fn republish(&mut self) {
        (self.publish)(&self.document);
    }

    /// 復旧用の記録に足した編集を、ディスクに届くまで書き出す。文書は何も変わらない (依頼ではない)。
    ///
    /// アプリ本体が、時間を決めて呼ぶ (編集が続かないあいだに電源が切れても、失われるのがその時間ぶんで済むように)。
    /// 書き出すものがなければ、何もしない。
    pub fn flush(&mut self) {
        if let Some(recovery) = &mut self.recovery {
            recovery.flush();
        }
    }

    /// 復旧用の記録が、いま働いていない理由: フォルダを使えなかった、最後の編集を書き留められなかった。
    /// 働いていれば `None`。
    #[must_use]
    pub fn recovery_fault(&self) -> Option<&str> {
        match &self.recovery {
            Some(recovery) => recovery.fault(),
            None => self.recovery_refused.as_deref(),
        }
    }

    /// 画面が描くのに必要なものの写し。
    #[must_use]
    pub fn view(&self) -> View {
        let session = self.document.session();
        View {
            document: self.document.id(),
            sequence: self.sequence,
            project: session.project().clone(),
            revision: session.revision(),
            runtime: session.runtime().clone(),
            path: self
                .document
                .path()
                .map(|path| path.to_string_lossy().into_owned()),
            dirty: self.document.dirty(),
            recovery: self.recovery.as_ref().map_or_else(Vec::new, |recovery| {
                recovery.recoverable(self.document.path())
            }),
        }
    }

    /// 通った編集を、復旧用の記録に書き留める。
    fn journal(&mut self, entry: &Entry) {
        if let Some(recovery) = &mut self.recovery {
            let document = &self.document;
            recovery.note(document.id(), &document.origin(), document.session(), entry);
        }
    }

    /// いまの文書の記録を消す (保存した。新規・開くで、保存していない変更を捨てた)。`document` は、その文書の名前。
    fn forget_journal(&mut self, document: DocumentId) {
        if let Some(recovery) = &mut self.recovery {
            recovery.forget(document);
        }
    }

    /// 前の起動が残した作業 `journal` を取り戻して、いまの文書にする。
    fn recover(&mut self, journal: DocumentId, force: bool) -> Result<(), Error> {
        let missing = || Error::NoSuchJournal { journal };
        let recovery = self.recovery.as_mut().ok_or_else(missing)?;
        let file = recovery.pending(journal).ok_or_else(missing)?;
        let recovered = aoto_file::recovery::read(file).map_err(FileError::from)?;
        // 記録が始まったときのファイルの中身が、いまもそこにあるか。まだ保存していなかった文書の記録は、比べる相手がない。
        let matches = match &recovered.origin.path {
            Some(path) => {
                let found = aoto_file::save::resolve(path).and_then(|target| {
                    Identity::of_file(&target).map_err(FileError::io_at(path))
                })?;
                if found != recovered.origin.base && !force {
                    return Err(Error::JournalMismatch {
                        journal,
                        path: path.clone(),
                    });
                }
                found == recovered.origin.base
            }
            None => true,
        };
        // 取り戻した文書の記録を先に置く。置けなければ、何も変えない (前の起動の記録は、そのまま残る)。
        let (replaced, next) = (self.document.id(), self.document.next_id());
        let mut origin = recovered.origin.clone();
        origin.saved = origin.saved.filter(|_| matches);
        recovery
            .start(next, &origin, &recovered.session)
            .map_err(FileError::from)?;
        // ここから先は失敗しない。
        self.document.recover(recovered, matches);
        if let Some(recovery) = &mut self.recovery {
            recovery.erase(replaced);
            if let Err(error) = recovery.discard(journal) {
                // 消せなかった記録は、一覧に残る (取り戻した文書の記録は、もう別にある)。
                recovery.keep_fault(error.to_string());
            }
        }
        Ok(())
    }

    /// 前の起動が残した作業 `journal` を捨てる。
    fn discard(&mut self, journal: DocumentId) -> Result<(), Error> {
        let missing = || Error::NoSuchJournal { journal };
        let recovery = self.recovery.as_mut().ok_or_else(missing)?;
        recovery.pending(journal).ok_or_else(missing)?;
        Ok(recovery.discard(journal).map_err(FileError::from)?)
    }

    /// 依頼を実行し、そのあとの状態を返す。画面からも CLI からも、状態を変える操作はすべてここを通る。
    ///
    /// 依頼に前提 (`expected`: 文書と revision) があれば、何かを変える前に、いまの文書と比べる。
    ///
    /// 通し番号 ([`View::sequence`]) は、読むだけでない依頼が通るたびに 1 増える。失敗した依頼と、読むだけの依頼では増えない。
    ///
    /// # Errors
    ///
    /// 前提がいまと違うとき ([`Error::is_stale`])、コマンドが通らないとき ([`Error::Command`])、
    /// ファイルが読めない・書けないとき ([`Error::File`])。その場合、何も変わらず、`publish` も呼ばれない。
    pub fn execute(&mut self, request: &Request) -> Result<View, Error> {
        match request {
            Request::Show => {}
            Request::Dispatch {
                command,
                expected,
                gesture,
            } => {
                self.document.expect(*expected)?;
                self.document
                    .dispatch(command, expected.revision, gesture.as_deref())?;
                if command.class() == CommandClass::Edit {
                    self.journal(&Entry::Dispatch {
                        command: command.clone(),
                        gesture: gesture.clone(),
                    });
                }
            }
            Request::Batch {
                commands,
                expected,
                gesture,
            } => {
                self.document.expect(*expected)?;
                self.document
                    .transact(commands, expected.revision, gesture.as_deref())?;
                self.journal(&Entry::Batch {
                    commands: commands.clone(),
                    gesture: gesture.clone(),
                });
            }
            Request::New { expected } => {
                self.document.expect(*expected)?;
                let replaced = self.document.id();
                self.document.reset();
                self.forget_journal(replaced);
            }
            Request::Open { path, expected } => {
                self.document.expect(*expected)?;
                let replaced = self.document.id();
                self.document.open(path)?;
                self.forget_journal(replaced);
            }
            Request::Save {
                path,
                overwrite,
                expected,
            } => {
                self.document.expect(*expected)?;
                self.document.save(path.as_deref(), *overwrite)?;
                // 保存した変更は、もうファイルにある。
                self.forget_journal(self.document.id());
            }
            Request::Recover {
                journal,
                force,
                expected,
            } => {
                self.document.expect(*expected)?;
                self.recover(*journal, *force)?;
            }
            Request::RecoveryDiscard { journal, expected } => {
                self.document.expect(*expected)?;
                self.discard(*journal)?;
            }
        }
        // ここへ来るのは、依頼が通ったときだけ。
        if request.class() != RequestClass::Read {
            self.sequence = self.sequence.saturating_add(1);
        }
        if reaches_the_sound(request) {
            (self.publish)(&self.document);
        }
        Ok(self.view())
    }
}

/// 通った依頼のあと、音を鳴らす側へいまの文書を渡すか。
///
/// 渡すのは、プロジェクト・再生の状態・世代のどれかが変わりうる依頼。迷ったら渡す
/// (渡しすぎは同じものをもう 1 度渡すだけだが、渡し忘れると、画面と違うものが鳴る)。
#[deny(
    clippy::wildcard_enum_match_arm,
    clippy::match_wildcard_for_single_variants,
    reason = "Request に variant を足したら、音を鳴らす側へ渡すかどうかをここで選ぶ (「それ以外」の腕を書かない)"
)]
fn reaches_the_sound(request: &Request) -> bool {
    match request {
        // 読むだけ。保存も、前の起動の記録を捨てるのも、鳴らすものを変えない。
        Request::Show | Request::Save { .. } | Request::RecoveryDiscard { .. } => false,
        // 編集・Undo・Redo はプロジェクトを、再生のコマンドは再生の状態を変える。
        // バッチは、中のコマンドがいくつあっても 1 つの依頼なので、渡すのも 1 度。
        // 新規と開く、取り戻すは、別のプロジェクトに替わり、再生が止まり、世代が進む。
        Request::Dispatch { .. }
        | Request::Batch { .. }
        | Request::New { .. }
        | Request::Open { .. }
        | Request::Recover { .. } => true,
    }
}

/// プロジェクトファイル `path` に対して、依頼を 1 つ実行する ([`ProjectFile::execute`])。
///
/// # Errors
///
/// [`ProjectFile::execute`] と同じ。
pub fn execute_on_file(path: &Path, request: &Request) -> Result<ProjectView, Error> {
    ProjectFile::at(path).execute(request)
}

impl ProjectFile {
    /// このファイルに対して、依頼を 1 つ実行する (CLI のファイルモード)。
    /// ファイルがなければ、空のプロジェクトから始める。
    ///
    /// 文書の名前は、ファイルの場所から決まる ([`ProjectFile::document`])。依頼の前提 (`expected`) は、起動中のアプリと
    /// 同じように、何かを変える前に確かめる (ファイルを排他したあと、書く前)。
    ///
    /// 読むだけの依頼はファイルを変えない。編集は、読んで・[`App::execute`] で実行して・保存する。
    /// そのあいだファイルを排他するので、同時に動いた別の aoto の変更を消さない ([`aoto_file::edit`])。
    ///
    /// # Errors
    ///
    /// [`App::execute`] が失敗したとき、ファイルが読めない・書けないとき。
    /// 再生のコマンド ([`Error::PlaybackNeedsApp`]) と文書の操作 ([`Error::DocumentNeedsApp`]) は、
    /// ファイルに残るものがないので、実行せずに断る。どの場合も、ファイルは変わらない。
    pub fn execute(&self, request: &Request) -> Result<ProjectView, Error> {
        let path = self.path();
        let run = |session: Session| -> Result<Session, Error> {
            let mut app = App::opening(Document::on_file(self, session), |_| {});
            app.execute(request)?;
            Ok(app.document.into_session())
        };
        match request.class() {
            RequestClass::Read => Ok(run(aoto_file::load_or_default(path)?)?.view()),
            RequestClass::Command(CommandClass::Edit) => aoto_file::edit(path, |session| {
                *session = run(std::mem::take(session))?;
                Ok(session.view())
            }),
            RequestClass::Command(CommandClass::Runtime) => Err(Error::PlaybackNeedsApp),
            RequestClass::Document => Err(Error::DocumentNeedsApp),
        }
    }
}

/// [`App::execute`] の結果を、CLI に返す応答にする。
#[must_use]
pub fn response(result: &Result<View, Error>) -> Response {
    match result {
        Ok(view) => Response::Ok(Answer {
            view: ProjectView {
                revision: view.revision,
                project: view.project.clone(),
                runtime: view.runtime.clone(),
                parameters: aoto_core::Catalog,
            },
            path: view.path.as_deref().map(std::path::PathBuf::from),
            document: view.document,
            sequence: view.sequence,
            recovery: view.recovery.clone(),
        }),
        Err(error) => Response::Error(failure(error)),
    }
}

/// 通らなかった理由を、CLI にも画面にも同じ種類で伝える形にする。
fn failure(error: &Error) -> Failure {
    let message = error.to_string();
    if error.is_stale() {
        Failure::Stale { message }
    } else if error.is_conflict() {
        Failure::Conflict { message }
    } else if error.is_locked() {
        Failure::Locked { message }
    } else {
        Failure::Rejected { message }
    }
}

/// [`App::execute`] が通らなかった理由を、画面に返す断りにする。種類は、CLI への応答 ([`response`]) と同じ。
#[must_use]
pub fn refusal(error: &Error) -> Refusal {
    Refusal::from(&failure(error))
}
