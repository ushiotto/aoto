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
//!   種類つきの例外が 1 つ: [`Error::is_not_durable`] (保存の置き換え・記録の削除は済んだが、ディスクへの書き出しを
//!   確かめられなかった)。そのときは、**依頼は実行されていて**、アプリの状態は、ディスクにいまあるものに合わせてある
//!   (通し番号も進む)。同じ依頼を送り直すと、2 度実行することになる。
//!   ディスクについての例外は 1 つだけ: 保存しようとした場所の隣に、排他のための `.<ファイル名>.lock` が新しくできることがある
//!   (消さない決まり。[`aoto_file::save`])。ほかのファイルは、書きかけを置く名前にもとからあったものも含めて、変わらない。
//! - 成功して、鳴らすものが変わりうる依頼のあとは、`App::new` に渡した `publish` が必ず 1 度呼ばれる
//!   (編集をまとめたバッチも、中のコマンドの数によらず 1 度。履歴も revision も 1 つぶん)。
//!   そう呼ぶ場所は 1 つだけ
//!   (音声スレッドへの受け渡しは、ここ 1 か所)。渡すかどうかは、依頼の variant ごとに `reaches_the_sound` が決める。
//! - ファイルは読み書きするが、スレッド・スレッドの間のロック・音声デバイス・ウィンドウは持たない。
//! - 保存していない編集は、復旧用の記録に書き留める ([`App::with_recovery`])。アプリが落ちても、次の起動の
//!   [`View::recovery`] に「前の起動の、保存していない作業」として並び、取り戻す ([`Request::Recover`]) か
//!   捨てる ([`Request::RecoveryDiscard`]) かを選べる。書き留めが働いているかどうかは、どの応答にも出る
//!   ([`View::protection`])。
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
//! document.save(&aoto_file::Disk, None, None, None, &mut Vec::new());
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

use aoto_core::{
    AssetRef, Command, CommandClass, CommandError, LaunchReport, ProjectView, Session,
};
use aoto_file::assets::{self, Located};
use aoto_file::recovery::Entry;
use aoto_file::{
    AssetCheck, AssetError, AssetFolder, Depth, Disk, FileError, Files, Held, Identity, LeftFile,
    Quarantined, References, Unused, UnusedFile, LOCK_WAIT,
};
use aoto_ipc::{
    Answer, AssetAnswer, AssetDepth, AssetFile, AssetReport, AssetState, AssetStatus, AudioChange,
    AudioRefusal, AudioReport, DocumentId, Failure, FileIdentity, Heard, LeftAsset, LeftBehind,
    Playhead, PlayheadChange, Protection, ProtectionChange, QuarantinedAssets, Refusal, Request,
    RequestClass, Response, View,
};

pub use document::{file_document, Document, ProjectFile};
use recovery::Recovery;
pub use recovery::{PENDING_LIMIT_BYTES, SYNC_EVERY};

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
    /// 新規・開く・保存、取り戻す・捨てる、終了を、プロジェクトファイルに対して実行しようとした ([`execute_on_file`])。
    #[error("new / open / save / recover / recovery-discard / asset-unused / asset-purge / asset-restore / quit act on the running app, not on a project file")]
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
    /// 取り戻そうとした作業を、記録として置き直せなかった (空きがない、など)。何も変えていない:
    /// 取り戻した作業が、書き留められないままいまの文書になることはない。
    #[error(
        "the unsaved work {journal} was not recovered, and nothing was changed: \
         it could not be journalled again ({problem})"
    )]
    NotJournalled {
        journal: DocumentId,
        problem: String,
    },
    /// 保存の `overwrite` に書かれたものが、指紋として読めない。
    #[error("overwrite: {0}")]
    InvalidIdentity(#[from] aoto_file::InvalidIdentity),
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
    /// 保存していない変更があるのに、捨てると言わずにアプリを終えようとした。何も変えていない。
    #[error(
        "there are unsaved changes, so the app was not quit: save first (`aoto --live save [PATH]`), \
         or quit with --discard to throw them away"
    )]
    UnsavedChanges,
    /// 終える依頼が通ったあとに、何かを変える依頼か、もう 1 度の終了が届いた。何も変えていない。
    #[error("the app is quitting, so nothing was changed: start it again, then repeat this")]
    Quitting,
    /// 音声の依頼を、音を鳴らす側が断った (知らないデバイス、受け付けないレート、音声デバイスのない実行先)。
    #[error(transparent)]
    Audio(#[from] AudioRefusal),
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

    /// **依頼は実行された**が、ディスクへの書き出しを確かめられなかったのか (保存の置き換えは済んだ・記録は消えた)。
    /// ほかの失敗と違って、状態は変わっている。同じ依頼を送り直すと、2 度実行することになる。
    #[must_use]
    pub fn is_not_durable(&self) -> bool {
        matches!(
            self,
            Self::File(
                FileError::NotDurable { .. }
                    | FileError::Recovery(aoto_file::recovery::JournalError::NotDurable { .. })
            )
        )
    }

    /// 保存の競合で、そのときディスクにあった版の指紋 (確かめたうえで置き換えるときに、依頼に書くもの)。
    #[must_use]
    pub fn found(&self) -> Option<FileIdentity> {
        match self {
            Self::File(FileError::Conflict { found, .. }) => found.map(|found| FileIdentity {
                bytes: found.bytes(),
                sha256: found.sha256(),
            }),
            _ => None,
        }
    }

    /// ほかの aoto がファイルを書き換えている最中で、待つ時間を過ぎたのか。
    #[must_use]
    pub fn is_locked(&self) -> bool {
        matches!(self, Self::File(FileError::Locked { .. }))
    }
}

/// 音声の依頼 ([`Request`] の `audio_*`) の中身。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AudioAsk<'a> {
    /// いまの状態。
    Status,
    /// 出力デバイスの一覧。
    Devices,
    /// いま出ている音の大きさ。
    Meters,
    /// 設定を変える。
    Set(&'a AudioChange),
    /// いまの設定で開き直す。
    Restart,
}

/// 音を鳴らす側。[`App`] が、変わったあとの文書と、音声の依頼を渡す先。
///
/// どちらも [`App::execute`] の中から、`App` を `&mut` で借りたまま呼ばれる (アプリ本体では、`App` を入れた `Mutex` を
/// 持ったまま)。だから、この中では **`App` に戻らない** (同じ `App` の `execute` や `document` を呼ぶと、自分を待って止まる)。
///
/// 文書を受け取るだけの関数 (`|document| …`) を渡す [`App::new`] は、音声の依頼を、どれも
/// [`AudioRefusal::needs_app`] で断る (テストと、プロジェクトファイルに対する実行)。
pub trait Sound: Send {
    /// いまの文書を鳴らす。最初の状態と、プロジェクト・再生の状態・世代のどれかが変わりうる依頼が通るたびに、ちょうど 1 度。
    /// **待たない** (ファイル・通信・ほかのロックを待つあいだ、画面と CLI からの依頼がすべて止まる)。
    fn publish(&mut self, document: &Document);

    /// 音声の依頼を実行する。`document` は、いまの文書 (流れを開き直したら、これを鳴らす)。
    /// デバイスを開き直すあいだは待ってよい (そのあいだ、ほかの依頼は待つ)。
    ///
    /// # Errors
    ///
    /// 断るとき。その場合、設定も流れも変えない。
    fn audio(
        &mut self,
        ask: AudioAsk<'_>,
        document: &Document,
    ) -> Result<AudioReport, AudioRefusal>;

    /// 音声スレッドが最後に書いた再生位置。音声の流れを持たなければ `None` (答えには、命じた位置が載る)。
    /// `document` は、いまの文書 (流れがないあいだは、次に流れを開いたらどこから続くかを、これで決める)。
    /// 数を読むだけ (待たない)。
    fn playhead(&self, document: &Document) -> Option<Heard> {
        let _ = document;
        None
    }

    /// 音声スレッドが、`document` の起動の依頼をどこまで当てたか。コマンドを実行する前に読み、当て終わった依頼を消す
    /// ([`aoto_core::Session::with_settled_launches`])。数を読むだけ (待たない)。
    fn launches(&self, document: &Document) -> Acknowledged {
        let _ = document;
        Acknowledged {
            report: LaunchReport::default(),
            idle: true,
        }
    }
}

/// 起動の依頼の受け取り状況 ([`Sound::launches`])。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Acknowledged {
    /// どこまで当て、何が鳴り、何が待っているか。
    pub report: LaunchReport,
    /// 受け取るものが、いまは無いか (音声の流れが開いていない)。真なら、置き換えられた依頼は、当たるのを待たずに消せる。
    pub idle: bool,
}

/// 文書を受け取るだけの、音声デバイスを持たない「音を鳴らす側」。
struct Publish<F>(F);

impl<F: FnMut(&Document) + Send> Sound for Publish<F> {
    fn publish(&mut self, document: &Document) {
        (self.0)(document);
    }

    fn audio(
        &mut self,
        _ask: AudioAsk<'_>,
        _document: &Document,
    ) -> Result<AudioReport, AudioRefusal> {
        Err(AudioRefusal::needs_app())
    }
}

/// 開いている文書と、それを変える 1 つの入口。
pub struct App {
    document: Document,
    /// 状態の通し番号 ([`View::sequence`])。何かを変えうる依頼が通るたびに 1 増える。
    sequence: u64,
    /// 音を鳴らす側。鳴らすものが変わりうる依頼が通るたびに、変わったあとの文書を受け取る。音声の依頼も、ここへ渡す。
    sound: Box<dyn Sound>,
    /// 復旧用の記録。使わないアプリ ([`App::new`]、ファイルモード) と、フォルダを使えなかったアプリでは、使わない理由。
    recovery: Result<Recovery, String>,
    /// プロジェクトファイルの保存が頼むファイルシステム (ふだんは本物のディスク。テストは、失敗を差し込んだものを渡す)。
    files: Box<dyn Files + Send>,
    /// 終える依頼 ([`Request::Quit`]) が通ったか。通ったあとは、読むだけの依頼のほかは、どれも断る
    /// (通しても、プロセスと一緒に失われるため)。
    quitting: bool,
    /// 開いている文書の、音声ファイルのフォルダを押さえておくもの (ほかの aoto の片付けを止める)。
    held: Held,
    /// 復旧用の記録のフォルダ (使えなかったときも)。この中には保存しない。
    recovery_area: Option<PathBuf>,
}

/// 依頼が、音声ファイルについてしたこと ([`View`] に載せる)。
#[derive(Default)]
struct AssetWork {
    left_behind: Option<LeftBehind>,
    report: Option<Box<AssetReport>>,
}

/// [`App::new`] で作ったアプリが、編集を書き留めない理由。
const NO_RECOVERY_FOLDER: &str = "this aoto was started without a recovery folder";

impl App {
    /// `session` を、まだ保存していない文書として開いた状態から始める。
    ///
    /// `publish` は、音を鳴らす側へいまの状態を渡すためのもの ([`Sound::publish`])。ここで 1 度 (最初の状態)、そのあとは
    /// プロジェクト・再生の状態・世代のどれかが変わりうる依頼が通るたびに、ちょうど 1 度呼ばれる
    /// (失敗した依頼、読むだけの依頼、保存、音声の依頼では呼ばれない)。渡す先がなければ `|_| {}`。
    /// 音声の依頼は、どれも断る (音声デバイスを持つ側をつなぐのは [`App::with_sound`])。
    ///
    /// `publish` は [`App::execute`] の中から、`App` を `&mut` で借りたまま呼ばれる
    /// (アプリ本体では、`App` を入れた `Mutex` を持ったまま)。だから、`publish` の中では:
    ///
    /// - **`App` に戻らない。** 同じ `App` の `execute` や `document` を呼ぶ (その `Mutex` を取る) と、自分を待って止まる。
    /// - **待たない。** ファイル・通信・ほかのロックを待つあいだ、画面と CLI からの依頼がすべて止まる。
    ///
    /// 受け取った文書から要るものを写して、待たずに置ける場所 (待たない列など) に置くだけにする。
    ///
    /// 保存していない編集は、書き留めない ([`Protection::Off`])。書き留めるアプリは [`App::with_recovery`]。
    #[must_use]
    pub fn new(session: Session, publish: impl FnMut(&Document) + Send + 'static) -> Self {
        Self::with_sound(session, Publish(publish))
    }

    /// [`App::new`] と同じ。`sound` は、音声の依頼も受ける、音を鳴らす側 (アプリ本体の、音声デバイスを持つ側)。
    #[must_use]
    pub fn with_sound(session: Session, sound: impl Sound + 'static) -> Self {
        Self::opening(Document::unsaved(session), NO_RECOVERY_FOLDER, sound)
    }

    /// [`App::with_sound`] に加えて、保存していない編集を `recovery` (フォルダ) に書き留める ([`App::with_recovery`])。
    /// フォルダを決められなかったのなら、その理由を渡す: 書き留めずに動き、応答にその理由を出す ([`App::unprotected`])。
    /// アプリ本体が使う。
    #[must_use]
    pub fn with_sound_and_recovery(
        session: Session,
        sound: impl Sound + 'static,
        recovery: Result<&Path, &str>,
    ) -> Self {
        match recovery {
            Ok(recovery) => {
                let mut app = Self::with_sound(session, sound);
                app.recovery = Recovery::open(recovery, Box::new(Disk));
                app.recovery_area = Some(recovery.to_owned());
                app
            }
            Err(reason) => Self::opening(Document::unsaved(session), reason, sound),
        }
    }

    /// [`App::new`] と同じ。保存していない編集を書き留めない理由 (`reason`) を、応答に出す
    /// ([`Protection::Off`])。記録のフォルダを決められなかったアプリ本体が使う。
    #[must_use]
    pub fn unprotected(
        session: Session,
        reason: &str,
        publish: impl FnMut(&Document) + Send + 'static,
    ) -> Self {
        Self::opening(Document::unsaved(session), reason, Publish(publish))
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
    /// フォルダを使えなければ (作れない、aoto の記録のフォルダではない、ほかのアプリが使っている)、記録なしで動く
    /// ([`App::protection`] が [`Protection::Off`] と、その理由を言う)。
    #[must_use]
    pub fn with_recovery(
        session: Session,
        recovery: &Path,
        publish: impl FnMut(&Document) + Send + 'static,
    ) -> Self {
        Self::with_recovery_on(session, recovery, Disk, publish)
    }

    /// [`App::with_recovery`] を、ファイルシステム (`files`) を決めて行う: 記録の読み書きも、プロジェクトファイルの保存も、
    /// これに頼む。テストが、失敗を差し込んだものや、操作を数えるものを渡す。
    #[must_use]
    pub fn with_recovery_on(
        session: Session,
        recovery: &Path,
        files: impl Files + Clone + Send + 'static,
        publish: impl FnMut(&Document) + Send + 'static,
    ) -> Self {
        let mut app = Self::new(session, publish);
        app.recovery = Recovery::open(recovery, Box::new(files.clone()));
        app.recovery_area = Some(recovery.to_owned());
        app.files = Box::new(files);
        app
    }

    fn opening(document: Document, unprotected: &str, sound: impl Sound + 'static) -> Self {
        let mut app = Self {
            document,
            sequence: 0,
            sound: Box::new(sound),
            recovery: Err(unprotected.to_owned()),
            files: Box::new(Disk),
            quitting: false,
            held: Held::default(),
            recovery_area: None,
        };
        app.hold_assets();
        app.sound.publish(&app.document);
        app
    }

    /// いまの文書 (読むだけ)。
    #[must_use]
    pub fn document(&self) -> &Document {
        &self.document
    }

    /// 復旧用の記録に足した編集を、ディスクに届くまで書き出す。文書は何も変わらない (依頼ではない)。
    ///
    /// アプリ本体が、時間を決めて呼ぶ (編集が続かないあいだに電源が切れても、失われるのがその時間ぶんで済むように)。
    /// 書き出すものがなければ、何もしない。
    pub fn flush(&mut self) {
        if let Ok(recovery) = &mut self.recovery {
            recovery.flush();
        }
    }

    /// 終える依頼は通ったが、プロセスを終えられなかった。また、依頼を受ける状態に戻す。
    ///
    /// 通ったときに記録は消してあるので、保存していない変更があれば、いまの状態から記録を始め直す。
    /// 取り込んだ音声ファイルは、終える依頼では消えないので、そのままある
    /// (書けなければ、守りが弱まったと [`View::protection`] に出る)。
    pub fn resume(&mut self) {
        if std::mem::take(&mut self.quitting) && self.document.dirty() {
            self.restart_journal();
        }
    }

    /// 保存していない編集が、いま復旧用の記録に書き留められているか ([`View::protection`])。
    ///
    /// 書き留められなくなったら (空きがない、など)、[`Protection::Degraded`] になり、記録が働いていると確かめ直せるまで
    /// (いまの状態を、記録として新しく書き、ディスクに届かせるまで) 戻らない。
    #[must_use]
    pub fn protection(&self) -> Protection {
        match &self.recovery {
            Ok(recovery) => recovery.protection(),
            Err(reason) => Protection::Off {
                reason: reason.clone(),
            },
        }
    }

    /// いまの再生位置と、それがどの状態のものか。アプリ本体が、答えのあとで位置を訂正するのに使う。
    #[must_use]
    pub fn playhead(&self) -> PlayheadChange {
        let session = self.document.session();
        PlayheadChange {
            document: self.document.id(),
            sequence: self.sequence,
            playhead: Playhead::of(
                session.project(),
                session.runtime(),
                self.sound.playhead(&self.document),
            ),
        }
    }

    /// 画面が描くのに必要なものの写し。
    #[must_use]
    pub fn view(&self) -> View {
        self.view_with(Depth::Quick)
    }

    /// `depth` まで確かめた、使っている音声ファイルの状態。
    fn asset_states(&self, depth: Depth) -> Vec<AssetState> {
        let project = &self.document.session().project().assets;
        if project.is_empty() {
            return Vec::new();
        }
        let contents = project.iter().map(|asset| &asset.source.content);
        let checks = match self.asset_folder() {
            Ok(folder) => folder.check(contents, depth),
            Err(Error::File(FileError::Asset(AssetError::NoFolder))) => {
                vec![AssetCheck::Missing; project.len()]
            }
            Err(_) => vec![AssetCheck::Unreadable; project.len()],
        };
        let state = |(asset, check): (&aoto_core::Asset, AssetCheck)| AssetState {
            asset: asset.id,
            file: asset.file_name(),
            checked: match depth {
                Depth::Quick => AssetDepth::Length,
                Depth::Full => AssetDepth::Content,
            },
            state: match check {
                AssetCheck::Ok => AssetStatus::Ok,
                AssetCheck::Missing => AssetStatus::Missing,
                AssetCheck::Changed => AssetStatus::Changed,
                AssetCheck::Unreadable => AssetStatus::Unreadable,
            },
        };
        project.iter().zip(checks).map(state).collect()
    }

    /// いまの文書の音声ファイルのフォルダ: 保存してあれば、その隣。まだなら、復旧用の記録の隣。
    fn asset_folder(&self) -> Result<AssetFolder, Error> {
        Ok(match (self.document.path(), &self.recovery) {
            (Some(path), _) => AssetFolder::of_project(path)?,
            (None, Ok(recovery)) => recovery.assets_of(self.document.id())?,
            (None, Err(_)) => return Err(FileError::from(AssetError::NoFolder).into()),
        })
    }

    /// いまの文書の音声ファイルのフォルダを押さえる。もう押さえてあれば、何もしない。
    fn hold_assets(&mut self) {
        match self.asset_folder() {
            Ok(folder) => self.held.follow(&folder),
            Err(_) => self.held.release(),
        }
    }

    /// 足りない音声ファイルがあるときの、探したフォルダと、戻し方。
    fn asset_help(&self, states: &[AssetState]) -> Option<String> {
        let missing = |state: &&AssetState| state.state == AssetStatus::Missing;
        let count = states.iter().filter(missing).count();
        let folder = self.asset_folder().ok().filter(|_| count > 0)?;
        let mut help = vec![format!(
            "{count} audio file(s) are not in {}.",
            folder.path().display()
        )];
        if let Some(project) = self.document.path().and_then(Path::file_name) {
            help.push(format!("That folder goes with the project file by its name: if {} was renamed or copied without its folder, \
                 rename (or copy) the old `<old name>.assets` folder to that name, or copy what is missing \
                 from it with `asset-collect <FOLDER>`.",
                project.display()
            ));
        }
        help.push("To bring back one file, use `asset-locate <ASSET> <FILE>`.".to_owned());
        let assets = &self.document.session().project().assets;
        let quarantined = assets
            .iter()
            .zip(states)
            .filter(|(_, state)| missing(state));
        let quarantined = quarantined
            .filter(|(asset, _)| folder.is_quarantined(&asset.source.content))
            .count();
        if quarantined > 0 {
            help.push(format!("{quarantined} of them are in the quarantine there: `aoto --live asset-restore` puts them back."
            ));
        }
        Some(help.join(" "))
    }

    /// 編集を 1 つ実行して、書き留める。
    fn edit(&mut self, command: Command, expected: aoto_ipc::Expected) -> Result<(), Error> {
        let launches = self.sound.launches(&self.document);
        (self.document).dispatch(&command, expected.revision, None, &launches)?;
        self.journal(&Entry::Dispatch {
            command,
            gesture: None,
        });
        Ok(())
    }

    /// 音声ファイルを取り込む。写し終えてから、参照を足す。参照を足せないと分かっているときは、写さない。
    fn import(&mut self, path: &Path, expected: aoto_ipc::Expected) -> Result<(), Error> {
        self.document.expect(expected)?;
        self.document.session().project().check_room_for_asset()?;
        let folder = self.asset_folder()?;
        let source = assets::import(&*self.files, LOCK_WAIT, &folder, &mut self.held, path)?;
        let source = Box::new(source);
        self.edit(Command::AssetAdd { source }, expected)
    }

    /// なくなった・書き換えられた音声ファイルを戻す (`replace` なら、違う中身に替える)。
    fn locate(
        &mut self,
        asset: AssetRef,
        path: &Path,
        replace: bool,
        expected: aoto_ipc::Expected,
    ) -> Result<(), Error> {
        self.document.expect(expected)?;
        let wanted = self
            .document
            .session()
            .project()
            .asset(asset)?
            .source
            .content;
        let folder = self.asset_folder()?;
        let (files, held) = (&*self.files, &mut self.held);
        match assets::locate(files, LOCK_WAIT, &folder, held, path, &wanted, replace)? {
            Located::Found => Ok(()),
            Located::Replacement(source) => {
                let source = Box::new(source);
                self.edit(Command::AssetReplace { asset, source }, expected)
            }
        }
    }

    /// 足りない音声ファイルを、見つかったフォルダ `from` から写す。返すのは、写せなかったもの。
    fn collect(
        &mut self,
        from: &Path,
        expected: aoto_ipc::Expected,
    ) -> Result<Option<LeftBehind>, Error> {
        self.document.expect(expected)?;
        let from = AssetFolder::at(from)?;
        if !from.exists()? {
            let missing = std::io::ErrorKind::NotFound.into();
            return Err(FileError::io_at(&from.path())(missing).into());
        }
        let folder = self.asset_folder()?;
        let wanted = self.document.session().asset_contents();
        let (files, held) = (&*self.files, &mut self.held);
        let left = assets::bring(files, LOCK_WAIT, &from, &folder, held, &wanted)?;
        Ok(left_behind(&from.path(), left))
    }

    /// 使われていない音声ファイルを並べる。`purge` なら、隔離する。
    fn unused(&mut self, purge: bool) -> Result<Box<AssetReport>, Error> {
        let folder = self.asset_folder()?;
        let (document, recovery) = (&self.document, &self.recovery);
        let references = || references(document, recovery);
        let (files, held) = (&*self.files, &mut self.held);
        let unused = match (document.path(), purge) {
            (Some(path), true) => {
                aoto_file::purge_assets(files, LOCK_WAIT, path, held, references)?
            }
            (Some(path), false) => aoto_file::unused_assets(path, references()?)?,
            (None, true) => assets::purge(files, LOCK_WAIT, &folder, held, references)?,
            (None, false) => assets::unused(&folder, &references()?.keep)?,
        };
        Ok(Box::new(report(unused)))
    }

    /// 隔離した音声ファイルを、もとの場所に戻す。
    fn restore(&mut self, batch: Option<&str>) -> Result<Box<AssetReport>, Error> {
        let folder = self.asset_folder()?;
        let (files, held) = (&*self.files, &mut self.held);
        let (restored, left) = assets::restore(files, LOCK_WAIT, &folder, held, batch)?;
        Ok(Box::new(AssetReport {
            restored: restored.into_iter().map(asset_file).collect(),
            left: left.into_iter().map(left_asset).collect(),
            ..AssetReport::default()
        }))
    }

    /// 保存する。まだどこにも保存していなかった文書なら、写せなかった音声ファイルを、もとの場所に残す。
    fn save(
        &mut self,
        path: Option<&Path>,
        acknowledged: Option<Identity>,
    ) -> Result<Option<LeftBehind>, Error> {
        if let Some(target) = path.or(self.document.path()) {
            let elsewhere = path.is_some_and(|path| self.document.path() != Some(path));
            if elsewhere {
                aoto_file::save::check_destination(target, self.recovery_area.as_deref())?;
            }
        }
        // いまのフォルダを開けなくても、保存は止めない (持っていけなかったものは、`View::assets` に出る)。
        let from = self.asset_folder().ok();
        let shown = from.as_ref().map_or_else(PathBuf::new, AssetFolder::path);
        let unsaved = self.document.path().is_none();
        let mut left = Vec::new();
        let files = &*self.files;
        let saved = (self.document).save(files, path, acknowledged, from, &mut left);
        let saved = saved.map_err(Error::from);
        if saved.as_ref().is_err_and(|error| !error.is_not_durable()) {
            return saved.map(|()| None);
        }
        let mut keep_journal = saved.is_err();
        if unsaved && !left.is_empty() {
            // 残すと書き付けられなければ、記録を残す: 記録のあるフォルダは、次の起動も片付けない。
            if let Ok(recovery) = &mut self.recovery {
                if let Err(problem) = recovery.keep_behind(self.document.id(), &left) {
                    recovery.keep_fault(problem);
                    keep_journal = true;
                }
            }
        }
        if keep_journal {
            // 記録の出どころを、ディスクにいまあるファイルに合わせる。
            self.restart_journal();
        } else {
            // 保存した変更は、もうファイルにある。
            self.forget_journal(self.document.id());
        }
        saved.map(|()| left_behind(&shown, left))
    }

    fn view_with(&self, depth: Depth) -> View {
        let session = self.document.session();
        let assets = self.asset_states(depth);
        View {
            document: self.document.id(),
            sequence: self.sequence,
            project: session.project().clone(),
            revision: session.revision(),
            runtime: session.runtime().clone(),
            playhead: self.playhead().playhead,
            path: self
                .document
                .path()
                .map(|path| path.to_string_lossy().into_owned()),
            dirty: self.document.dirty(),
            recovery: self.recovery.as_ref().map_or_else(
                |_| Vec::new(),
                |recovery| recovery.recoverable(self.document.path()),
            ),
            recovery_bytes: self.recovery.as_ref().map_or(0, Recovery::pending_bytes),
            protection: self.protection(),
            recovered: self.document.recovered().cloned(),
            audio: None,
            asset_help: self.asset_help(&assets),
            assets,
            left_behind: None,
            asset_report: None,
            refused_routes: session.project().refused_routes(),
        }
    }

    /// 通った編集を、復旧用の記録に書き留める。
    fn journal(&mut self, entry: &Entry) {
        if let Ok(recovery) = &mut self.recovery {
            let document = &self.document;
            recovery.note(document.id(), &document.origin(), document.session(), entry);
        }
    }

    /// いまの文書の記録を消す (保存した。新規・開く・終えるで、保存していない変更を捨てた)。`document` は、その文書の名前。
    fn forget_journal(&mut self, document: DocumentId) {
        if let Ok(recovery) = &mut self.recovery {
            recovery.forget(document);
        }
    }

    /// いまの文書の記録を、いまの状態と、いまのファイルから始め直す (置き換えは済んだが、書き出しを確かめられなかった保存のあと:
    /// 記録の出どころを、ディスクにいまある中身に合わせる)。書けなければ、守りが弱まったと知らせる。
    fn restart_journal(&mut self) {
        if let Ok(recovery) = &mut self.recovery {
            let document = &self.document;
            let started = recovery.start(document.id(), &document.origin(), document.session());
            if let Err(problem) = started {
                recovery.keep_fault(problem);
            }
        }
    }

    /// 前の起動が残した作業 `journal` を取り戻して、いまの文書にする。
    ///
    /// 順に進む: 記録を読む → いまのファイルと比べる → 取り戻した文書の記録を置く (ここまでの失敗は、何も変えない:
    /// 置いたあとでフォルダを書き出せなかったら、置いたものを消す) → 文書を替える → 前の文書の記録と、取り戻した記録を消す。
    /// 最後の後始末が失敗しても、取り戻したことは変わらない (消せなかった記録は、ディスクにも一覧にも残る。
    /// 守りが弱まったことは [`View::protection`] に出る)。
    ///
    /// 返すのは、写せなかった音声ファイル。もとのフォルダに残る。
    fn recover(&mut self, journal: DocumentId, force: bool) -> Result<Option<LeftBehind>, Error> {
        let missing = || Error::NoSuchJournal { journal };
        let recovery = self.recovery.as_mut().map_err(|_| missing())?;
        let file = recovery.pending(journal).ok_or_else(missing)?;
        let recovered = aoto_file::recovery::read(file).map_err(FileError::from)?;
        // 記録が始まったときのファイルの中身が、いまもそこにあるか。まだ保存していなかった文書の記録は、比べる相手がない。
        let matches = match &recovered.origin.path {
            Some(path) => {
                let found = aoto_file::identity_at(path)?;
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
        // まだ保存していなかった文書の音声ファイルは、記録の隣にある。記録より先に、新しい名前のほうへ写す
        // (ないものは写らず、取り戻したあとの `View::assets` に出る)。
        let mut left = Vec::new();
        if origin.path.is_none() {
            left = recovery.hand_over(journal, next, &recovered.session.asset_contents())?;
        }
        // 記録を置けなければ、写したものは誰も指さない。次の起動が隔離する。
        if let Err(problem) = recovery.start(next, &origin, &recovered.session) {
            return Err(Error::NotJournalled { journal, problem });
        }
        // ここから先は失敗しない。
        self.document.recover(journal, recovered, matches);
        recovery.erase(replaced);
        let kept = if left.is_empty() {
            Ok(())
        } else {
            recovery.keep_behind(journal, &left)
        };
        // 残すと書き付けられなければ、前の記録も残す (記録のあるフォルダは、次の起動も片付けない)。
        let done = kept.and_then(|()| recovery.discard(journal).map_err(|error| error.to_string()));
        if let Err(problem) = done {
            recovery.keep_fault(problem);
        }
        let from = recovery.assets_of(journal).map(|folder| folder.path());
        Ok(left_behind(&from.unwrap_or_default(), left))
    }

    /// 前の起動が残した作業 `journal` を捨てる。
    ///
    /// 失敗は 2 種類。消せなかった: 記録は、ディスクにも一覧にも残る。消したが書き出しを確かめられなかった
    /// ([`Error::is_not_durable`]): 記録は、ディスクにも一覧にもない。
    fn discard(&mut self, journal: DocumentId) -> Result<(), Error> {
        let missing = || Error::NoSuchJournal { journal };
        let recovery = self.recovery.as_mut().map_err(|_| missing())?;
        recovery.pending(journal).ok_or_else(missing)?;
        Ok(recovery.discard(journal).map_err(FileError::from)?)
    }

    /// 実行されたが、ディスクへの書き出しを確かめられなかった依頼の結果。状態は変わっているので、通し番号を進める。
    fn applied_but_not_durable(&mut self, error: Error) -> Error {
        if error.is_not_durable() {
            self.sequence = self.sequence.saturating_add(1);
        }
        error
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
    /// ファイルが読めない・書けないとき ([`Error::File`])、音を鳴らす側が音声の依頼を断ったとき ([`Error::Audio`])、
    /// 終える依頼が通ったあとに届いたとき ([`Error::Quitting`])。
    /// その場合、何も変わらず、`publish` も呼ばれない。
    ///
    /// [`Error::is_not_durable`] だけは別: 依頼は実行されていて (ファイルは置き換わった・記録は消えた)、
    /// アプリの状態はディスクに合わせてあり、通し番号も進んでいる。
    pub fn execute(&mut self, request: &Request) -> Result<View, Error> {
        if self.quitting && request.class() != RequestClass::Read {
            return Err(Error::Quitting);
        }
        let mut audio = None;
        let mut work = AssetWork::default();
        let mut depth = Depth::Quick;
        let mut ask = |sound: &mut dyn Sound, ask, document: &Document| {
            sound
                .audio(ask, document)
                .map(|report| audio = Some(report))
        };
        match request {
            Request::Show => {}
            Request::AssetVerify => depth = Depth::Full,
            Request::AssetUnused => work.report = Some(self.unused(false)?),
            Request::AssetPurge { expected } => {
                self.document.expect(*expected)?;
                work.report = Some(self.unused(true)?);
            }
            Request::AssetRestore { folder, expected } => {
                self.document.expect(*expected)?;
                work.report = Some(self.restore(folder.as_deref())?);
            }
            Request::AssetCollect { folder, expected } => {
                work.left_behind = self.collect(folder, *expected)?;
            }
            Request::AssetImport { path, expected } => self.import(path, *expected)?,
            Request::AssetLocate {
                asset,
                path,
                replace,
                expected,
            } => self.locate(*asset, path, *replace, *expected)?,
            Request::AudioStatus => ask(&mut *self.sound, AudioAsk::Status, &self.document)?,
            Request::AudioDevices => ask(&mut *self.sound, AudioAsk::Devices, &self.document)?,
            Request::Meters => ask(&mut *self.sound, AudioAsk::Meters, &self.document)?,
            Request::AudioSet { change, expected } => {
                without_precondition(expected)?;
                ask(&mut *self.sound, AudioAsk::Set(change), &self.document)?;
            }
            Request::AudioRestart { expected } => {
                without_precondition(expected)?;
                ask(&mut *self.sound, AudioAsk::Restart, &self.document)?;
            }
            Request::Dispatch {
                command,
                expected,
                gesture,
            } => {
                self.document.expect(*expected)?;
                let launches = self.sound.launches(&self.document);
                self.document.dispatch(
                    command,
                    expected.revision,
                    gesture.as_deref(),
                    &launches,
                )?;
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
                let launches = self.sound.launches(&self.document);
                self.document.transact(
                    commands,
                    expected.revision,
                    gesture.as_deref(),
                    &launches,
                )?;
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
                let acknowledged = overwrite
                    .as_ref()
                    .map(|identity| Identity::from_parts(identity.bytes, &identity.sha256))
                    .transpose()?;
                match self.save(path.as_deref(), acknowledged) {
                    Ok(left) => work.left_behind = left,
                    Err(error) => return Err(self.applied_but_not_durable(error)),
                }
            }
            Request::Recover {
                journal,
                force,
                expected,
            } => {
                self.document.expect(*expected)?;
                work.left_behind = self.recover(*journal, *force)?;
            }
            Request::RecoveryDiscard { journal, expected } => {
                self.document.expect(*expected)?;
                if let Err(error) = self.discard(*journal) {
                    return Err(self.applied_but_not_durable(error));
                }
            }
            // 終えてよいかを決めるだけ。プロセスを終えるのは、通ったのを見たアプリ本体 (窓を持つ側)。
            Request::Quit { discard, expected } => {
                self.document.expect(*expected)?;
                if self.document.dirty() && !*discard {
                    return Err(Error::UnsavedChanges);
                }
                // 通った依頼は、作業の終わり: 保存してあるか、捨てると決めた。記録を残すと、次の起動が、
                // 捨てたはずの作業を「前の起動が残した作業」として並べる。
                self.forget_journal(self.document.id());
                self.quitting = true;
            }
        }
        // ここへ来るのは、依頼が通ったときだけ。
        self.hold_assets();
        if request.class() != RequestClass::Read {
            self.sequence = self.sequence.saturating_add(1);
        }
        if reaches_the_sound(request) {
            self.sound.publish(&self.document);
        }
        Ok(View {
            audio,
            left_behind: work.left_behind,
            asset_report: work.report,
            ..self.view_with(depth)
        })
    }
}

/// いま使われている音声ファイルすべてと、プロジェクトが使っているもの。プロジェクトファイルの中身は、`aoto-file` が足す。
///
/// 記録は、ディスクにあるもの (いまの起動のものも) を、そのつど読み直す: メモリにあるものより、多くを指していることがある
/// (書けなかった編集のあとの、古い記録)。どれか 1 つでも読めなければ、何が使われているか分からないので断る。
fn references(
    document: &Document,
    recovery: &Result<Recovery, String>,
) -> Result<References, Error> {
    let refuse = |reason: String| Error::from(FileError::from(AssetError::not_purged(reason)));
    let recovery = recovery.as_ref().map_err(|problem| {
        refuse(format!(
            "the folder for unsaved work cannot be used ({problem}), so what unsaved work uses is unknown"
        ))
    })?;
    if let Protection::Degraded { reason } | Protection::Off { reason } = recovery.protection() {
        return Err(refuse(format!(
            "unsaved work is not being journalled ({reason}), so what it uses is not certain. \
             Make an edit or save, then try again"
        )));
    }
    let mut keep = recovery.assets_on_disk().map_err(refuse)?;
    keep.extend(document.session().asset_contents());
    Ok(References {
        keep,
        needed: aoto_file::used_now(document.session()),
    })
}

fn asset_file(UnusedFile { name, bytes }: UnusedFile) -> AssetFile {
    AssetFile { file: name, bytes }
}

fn left_asset(LeftFile { name, reason }: LeftFile) -> LeftAsset {
    LeftAsset { file: name, reason }
}

fn left_behind(from: &Path, left: Vec<LeftFile>) -> Option<LeftBehind> {
    (!left.is_empty()).then(|| LeftBehind {
        from: from.to_string_lossy().into_owned(),
        files: left.into_iter().map(left_asset).collect(),
    })
}

fn report(unused: Unused) -> AssetReport {
    let files = |files: Vec<UnusedFile>| files.into_iter().map(asset_file).collect();
    let batch = |batch: Quarantined| QuarantinedAssets {
        folder: batch.folder,
        at: batch.at,
        why: batch.why,
        files: files(batch.files),
        problem: batch.problem,
    };
    AssetReport {
        unused: files(unused.files),
        moved_to: unused.moved_to,
        restored: Vec::new(),
        removed: files(unused.removed),
        left: unused.left.into_iter().map(left_asset).collect(),
        quarantine: unused.quarantine.into_iter().map(batch).collect(),
    }
}

/// 守りの状態の見張り。前に知らせたものから変わったときだけ、知らせるものを返す (同じ状態を、時間ごとに知らせない)。
#[derive(Debug)]
pub struct ProtectionWatch {
    told: Protection,
}

impl ProtectionWatch {
    /// 画面も CLI も、書き留めていると思っているところから始まる。
    pub const START: Self = Self {
        told: Protection::Protected,
    };

    /// 書き留めた編集をディスクへ書き出し ([`App::flush`])、守りの状態が変わっていれば、それを返す。
    /// アプリ本体が時間を決めて呼び、返ったものを画面に知らせる。
    ///
    /// この書き出しで変わったのなら、前に知らせたものと同じでも知らせる: そのあいだの依頼の答え ([`View::protection`]) が、
    /// 画面に別の状態を見せている。
    pub fn flush(&mut self, app: &mut App) -> Option<ProtectionChange> {
        let shown = app.protection();
        app.flush();
        let protection = app.protection();
        if protection == shown && protection == self.told {
            return None;
        }
        self.told = protection.clone();
        Some(ProtectionChange {
            document: app.document.id(),
            sequence: app.sequence,
            protection,
        })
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
        // 音声の依頼は、文書を変えない: 流れを開き直したときは、音を鳴らす側が、受け取った文書を自分で鳴らす。
        // 終える依頼は、文書を変えない (鳴っているものは、プロセスが終わるときに止まる)。
        Request::Show
        | Request::AssetVerify
        | Request::AssetUnused
        | Request::AssetPurge { .. }
        | Request::AssetRestore { .. }
        | Request::AssetCollect { .. }
        | Request::Save { .. }
        | Request::Quit { .. }
        | Request::RecoveryDiscard { .. }
        | Request::AudioStatus
        | Request::AudioDevices
        | Request::Meters
        | Request::AudioSet { .. }
        | Request::AudioRestart { .. } => false,
        // 編集・Undo・Redo はプロジェクトを、再生のコマンドは再生の状態を変える。
        // バッチは、中のコマンドがいくつあっても 1 つの依頼なので、渡すのも 1 度。
        // 新規と開く、取り戻すは、別のプロジェクトに替わり、再生が止まり、世代が進む。
        Request::Dispatch { .. }
        | Request::Batch { .. }
        | Request::AssetImport { .. }
        | Request::AssetLocate { .. }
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
        self.answer(request).map(|view| project_view(&view))
    }

    /// [`ProjectFile::execute`] と同じ。音声ファイルの状態も入った、アプリと同じ形の答えを返す
    /// (通し番号と復旧の項目は、ファイルには意味がない)。
    ///
    /// # Errors
    ///
    /// [`ProjectFile::execute`] と同じ。
    pub fn answer(&self, request: &Request) -> Result<View, Error> {
        let path = self.path();
        let run = |session: Session| -> Result<(Session, View), Error> {
            let mut app = App::opening(
                Document::on_file(self, session),
                NO_RECOVERY_FOLDER,
                Publish(|_: &Document| {}),
            );
            let view = app.execute(request)?;
            Ok((app.document.into_session(), view))
        };
        // 音声の依頼は、読むだけのものも、起動中のアプリが要る。プロジェクトファイルを読む前に断る
        // (ファイルが壊れていても、答えは同じ)。
        if matches!(
            request,
            Request::AudioStatus | Request::AudioDevices | Request::Meters
        ) {
            return Err(Error::Audio(AudioRefusal::needs_app()));
        }
        // どれが使われていないかは、起動中のアプリの、保存していない作業を見ないと決まらない。
        if matches!(request, Request::AssetUnused) {
            return Err(Error::DocumentNeedsApp);
        }
        match request.class() {
            RequestClass::Read => Ok(run(aoto_file::load_or_default(path)?)?.1),
            RequestClass::Command(CommandClass::Edit) => aoto_file::edit(path, |session| {
                let (edited, view) = run(std::mem::take(session))?;
                *session = edited;
                Ok(view)
            }),
            RequestClass::Command(CommandClass::Runtime) => Err(Error::PlaybackNeedsApp),
            RequestClass::Document => Err(Error::DocumentNeedsApp),
            RequestClass::Settings => Err(Error::Audio(AudioRefusal::needs_app())),
        }
    }
}

/// 音声の依頼に、文書の前提が付いていないことを確かめる。付いていたら、断る: 音声の設定は文書の外にあるので、
/// 前提にできない。読み飛ばすと、頼んだ側は「見ていた文書のときだけ」のつもりで、いつでも実行される。
fn without_precondition(expected: &aoto_ipc::Expected) -> Result<(), Error> {
    if *expected == aoto_ipc::Expected::NOTHING {
        Ok(())
    } else {
        Err(Error::Audio(AudioRefusal::precondition()))
    }
}

/// 表示のうち、プロジェクトと revision、再生の状態。
fn project_view(view: &View) -> ProjectView {
    ProjectView {
        revision: view.revision,
        project: view.project.clone(),
        runtime: view.runtime.clone(),
        parameters: aoto_core::Catalog,
        mix_parameters: aoto_core::MixCatalog,
    }
}

/// [`App::execute`] の結果を、CLI に返す応答にする。
#[must_use]
pub fn response(result: &Result<View, Error>) -> Response {
    match result {
        Ok(view) => Response::ok(Answer {
            view: project_view(view),
            path: view.path.as_deref().map(std::path::PathBuf::from),
            document: view.document,
            sequence: view.sequence,
            playhead: view.playhead.clone(),
            recovery: view.recovery.clone(),
            recovery_bytes: view.recovery_bytes,
            protection: view.protection.clone(),
            recovered: view.recovered.clone(),
            audio: view.audio.clone().map(Box::new),
            files: Box::new(AssetAnswer::from(view)),
        }),
        Err(error) => Response::Error(failure(error)),
    }
}

/// 通らなかった理由を、CLI にも画面にも同じ種類で伝える形にする。
fn failure(error: &Error) -> Failure {
    let message = error.to_string();
    if let Error::Audio(refusal) = error {
        Failure::Audio {
            reason: refusal.reason,
            message,
        }
    } else if error.is_stale() {
        Failure::Stale { message }
    } else if error.is_conflict() {
        Failure::Conflict {
            message,
            found: error.found(),
        }
    } else if error.is_not_durable() {
        Failure::NotDurable { message }
    } else if error.is_locked() {
        Failure::Locked { message }
    } else if matches!(error, Error::UnsavedChanges) {
        Failure::Unsaved { message }
    } else if matches!(error, Error::Quitting) {
        Failure::Quitting { message }
    } else {
        Failure::Rejected { message }
    }
}

/// [`App::execute`] が通らなかった理由を、画面に返す断りにする。種類は、CLI への応答 ([`response`]) と同じ。
#[must_use]
pub fn refusal(error: &Error) -> Refusal {
    Refusal::from(&failure(error))
}
