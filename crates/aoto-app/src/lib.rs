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
//! - ファイルは読み書きするが、スレッド・ロック・音声デバイス・ウィンドウは持たない。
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
//! document.save(None);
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

use std::path::Path;

use aoto_core::{CommandClass, CommandError, ProjectView, Session};
use aoto_file::FileError;
use aoto_ipc::{
    Answer, AudioChange, AudioRefusal, AudioReport, DocumentId, Failure, Refusal, Request,
    RequestClass, Response, View,
};

pub use document::{file_document, Document, ProjectFile};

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
    /// 新規・開く・保存・終了を、プロジェクトファイルに対して実行しようとした ([`execute_on_file`])。
    #[error("new / open / save / quit act on the running app, not on a project file")]
    DocumentNeedsApp,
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
}

/// 音声の依頼 ([`Request`] の `audio_*`) の中身。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AudioAsk<'a> {
    /// いまの状態。
    Status,
    /// 出力デバイスの一覧。
    Devices,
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
}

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
    #[must_use]
    pub fn new(session: Session, publish: impl FnMut(&Document) + Send + 'static) -> Self {
        Self::with_sound(session, Publish(publish))
    }

    /// [`App::new`] と同じ。`sound` は、音声の依頼も受ける、音を鳴らす側 (アプリ本体の、音声デバイスを持つ側)。
    #[must_use]
    pub fn with_sound(session: Session, sound: impl Sound + 'static) -> Self {
        Self::opening(Document::unsaved(session), sound)
    }

    fn opening(document: Document, sound: impl Sound + 'static) -> Self {
        let mut app = Self {
            document,
            sequence: 0,
            sound: Box::new(sound),
        };
        app.sound.publish(&app.document);
        app
    }

    /// いまの文書 (読むだけ)。
    #[must_use]
    pub fn document(&self) -> &Document {
        &self.document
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
            audio: None,
        }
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
    /// ファイルが読めない・書けないとき ([`Error::File`])、音を鳴らす側が音声の依頼を断ったとき ([`Error::Audio`])。
    /// その場合、何も変わらず、`publish` も呼ばれない。
    pub fn execute(&mut self, request: &Request) -> Result<View, Error> {
        let mut audio = None;
        let mut ask = |sound: &mut dyn Sound, ask, document: &Document| {
            sound
                .audio(ask, document)
                .map(|report| audio = Some(report))
        };
        match request {
            Request::Show => {}
            Request::AudioStatus => ask(&mut *self.sound, AudioAsk::Status, &self.document)?,
            Request::AudioDevices => ask(&mut *self.sound, AudioAsk::Devices, &self.document)?,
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
                self.document
                    .dispatch(command, expected.revision, gesture.as_deref())?;
            }
            Request::Batch {
                commands,
                expected,
                gesture,
            } => {
                self.document.expect(*expected)?;
                self.document
                    .transact(commands, expected.revision, gesture.as_deref())?;
            }
            Request::New { expected } => {
                self.document.expect(*expected)?;
                self.document.reset();
            }
            Request::Open { path, expected } => {
                self.document.expect(*expected)?;
                self.document.open(path)?;
            }
            Request::Save { path, expected } => {
                self.document.expect(*expected)?;
                self.document.save(path.as_deref())?;
            }
            // 終えてよいかを決めるだけ。プロセスを終えるのは、通ったのを見たアプリ本体 (窓を持つ側)。
            Request::Quit { discard, expected } => {
                self.document.expect(*expected)?;
                if self.document.dirty() && !*discard {
                    return Err(Error::UnsavedChanges);
                }
            }
        }
        // ここへ来るのは、依頼が通ったときだけ。
        if request.class() != RequestClass::Read {
            self.sequence = self.sequence.saturating_add(1);
        }
        if reaches_the_sound(request) {
            self.sound.publish(&self.document);
        }
        Ok(View {
            audio,
            ..self.view()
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
        // 読むだけ。保存も、鳴らすものを変えない。
        // 音声の依頼は、文書を変えない: 流れを開き直したときは、音を鳴らす側が、受け取った文書を自分で鳴らす。
        // 終える依頼は、文書を変えない (鳴っているものは、プロセスが終わるときに止まる)。
        Request::Show
        | Request::Save { .. }
        | Request::Quit { .. }
        | Request::AudioStatus
        | Request::AudioDevices
        | Request::AudioSet { .. }
        | Request::AudioRestart { .. } => false,
        // 編集・Undo・Redo はプロジェクトを、再生のコマンドは再生の状態を変える。
        // バッチは、中のコマンドがいくつあっても 1 つの依頼なので、渡すのも 1 度。
        // 新規と開くは、別のプロジェクトに替わり、再生が止まり、世代が進む。
        Request::Dispatch { .. }
        | Request::Batch { .. }
        | Request::New { .. }
        | Request::Open { .. } => true,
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
            let mut app =
                App::opening(Document::on_file(self, session), Publish(|_: &Document| {}));
            app.execute(request)?;
            Ok(app.document.into_session())
        };
        // 音声の依頼は、読むだけのものも、起動中のアプリが要る。プロジェクトファイルを読む前に断る
        // (ファイルが壊れていても、答えは同じ)。
        if matches!(request, Request::AudioStatus | Request::AudioDevices) {
            return Err(Error::Audio(AudioRefusal::needs_app()));
        }
        match request.class() {
            RequestClass::Read => Ok(run(aoto_file::load_or_default(path)?)?.view()),
            RequestClass::Command(CommandClass::Edit) => aoto_file::edit(path, |session| {
                *session = run(std::mem::take(session))?;
                Ok(session.view())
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
            audio: view.audio.clone().map(Box::new),
        }),
        Err(error) => Response::Error(failure(error)),
    }
}

/// 通らなかった理由を、CLI にも画面にも同じ種類で伝える形にする。
fn failure(error: &Error) -> Failure {
    let message = error.to_string();
    match error {
        Error::Audio(refusal) => Failure::Audio {
            reason: refusal.reason,
            message,
        },
        _ if error.is_stale() => Failure::Stale { message },
        Error::UnsavedChanges => Failure::Unsaved { message },
        Error::Command(_)
        | Error::File(_)
        | Error::PlaybackNeedsApp
        | Error::DocumentNeedsApp
        | Error::StaleDocument { .. } => Failure::Rejected { message },
    }
}

/// [`App::execute`] が通らなかった理由を、画面に返す断りにする。種類は、CLI への応答 ([`response`]) と同じ。
#[must_use]
pub fn refusal(error: &Error) -> Refusal {
    Refusal::from(&failure(error))
}
