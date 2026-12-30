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

mod answering;
mod bounce_lines;
mod bounces;
mod document;
mod exports;
mod imports;
mod jobs;
mod knobs;
mod lane;
mod level;
mod midi_export;
mod midi_files;
pub mod performance;
mod plays;
mod preset_racks;
mod presets;
mod reads;
mod recording;
mod recovery;
mod samples;
mod searches;
mod several;
mod slices;
mod song_recording;
mod sounds;
mod stems;
pub mod surface;
mod writing;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

pub use answering::STUCK_AFTER;
use aoto_core::{
    asset_file_name, whole_beats, AssetRef, BandSwitch, ClipContent, ClipId, ClipRef, Command,
    CommandClass, CommandError, FrameSpan, Instrument, LaunchReport, MappedTo, MidiMessage, PadId,
    PadRef, Position, ProjectView, SceneId, SceneRef, Session, TakeEnd, Track, TrackId, TrackRef,
};
use aoto_engine::marks::PlayedMark;
use aoto_file::assets::{self, Located, Ready};
use aoto_file::library::{LibraryError, PresetName};
use aoto_file::recovery::{Entry, Recovered};
pub use aoto_file::sounds::Listener;
use aoto_file::sounds::{SoundError, Token};
use aoto_file::takes::{About, Hold, TakeError, Takes, TAKE_VERSION};
use aoto_file::{
    AssetCheck, AssetError, AssetFolder, Depth, FileError, Files, Held, Identity, LeftFile,
    Progress, Quarantined, References, Target, Unused, UnusedFile,
};
pub use aoto_file::{Disk, LibraryHome, SoundHome};
use aoto_ipc::{
    Answer, AssetAnswer, AssetDepth, AssetFile, AssetReport, AssetState, AssetStatus, AudioChange,
    AudioRefusal, AudioReport, BounceOrder, BounceReport, DocumentId, ExportReport, Failure,
    FileIdentity, Heard, ImportTarget, Imported, Job, JobId, JobKind, JobState, KeptReason,
    LeftAsset, LeftBehind, MidiInputs, MidiListing, MidiPlaced, MidiWritten, OutlinePart, Playhead,
    PlayheadChange, PresetDone, PresetReport, PreviewChange, Protection, ProtectionChange,
    QuarantinedAssets, RecordingChange, Reduction, Refusal, Request, RequestClass, Response,
    ResultOf, SampleOutline, SampleStatus, SeveralOrder, SliceOrder, SliceReport, SlotRef,
    SoundReport, SoundSeen, TakeList, View,
};
use aoto_recording::{Husk, Reel};
use bounces::Bouncing;
use several::Landings;
use slices::Slicing;

/// 書き出す WAV の形式。
pub use aoto_audiofile::Format as WavFormat;
/// 書き出した音の要約。
pub use aoto_engine::Stats as RenderStats;
pub use bounces::BounceError;
pub use document::{file_document, Document, ProjectFile};
pub use exports::{
    Exported, Exporter, Exporting, RenderError, Rendered, Rendering, Span, EXPORT_RATES,
};
use imports::Landing;
use jobs::{AssetsOf, Commit, Jobs, Line, Plan, Prepared, Running};
pub use jobs::{Finished, Stopped, Work, Worker, COMMIT_WAIT};
use lane::Lane;
pub use level::Leveling;
pub use midi_export::MidiExportError;
pub use midi_files::MidiFileError;
use midi_files::MidiWant;
pub use plays::{HearError, Play, Pulse, Vigil};
pub use presets::Misfit;
use presets::{Act, Part, Spot};
pub use reads::{Read, ReadDone, Reader};
use recording::{Aim, Life, Recordings, Taping};
pub use recording::{Recorded, Scribe, Scribing};
use recovery::Recovery;
pub use recovery::{DRAFT_EVERY, PENDING_LIMIT_BYTES, SYNC_EVERY};
use samples::Library;
pub use samples::{gather, Gathered, Load, Loaded, SampleLoader, SAMPLE_BUDGET_BYTES};
pub use searches::{Search, Searched, Searcher, WAITING as MAX_SEARCHES};
pub use several::SeveralError;
pub use slices::SliceError;
pub use song_recording::{Drafted, Drafting};
use sounds::{Going, Look, Scans, Seek};
pub use sounds::{Scan, Scanned, Scanner};
use writing::Touching;
pub use writing::{JOINED_MS, LATE_MS, LET_GO_HELD_MS, LET_GO_MS, REMEMBERED_MS};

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
    #[error("new / open / save / recover / recovery-discard / record-start / record-stop / take-status / take-list / take-recover / take-discard / asset-unused / asset-purge / asset-restore / sample-outline / job-status / job-cancel / quit act on the running app, not on a project file")]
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
    /// 別の仕事が進んでいるので、始めなかった。何も変えていない。
    #[error(
        "aoto is already working on the audio files (job {job}), and does one such job at a time. Nothing was started. \
         Wait for it, or cancel it (`aoto --live job-cancel`)"
    )]
    JobRunning { job: JobId },
    /// 仕事をやめた。参照も書きかけも残っていない。
    #[error("the job was stopped before it changed anything: {why}")]
    Cancelled { why: Stopped },
    /// 進んでいる仕事も、覚えている仕事もない。
    #[error("there is no such job (`aoto --live show` prints the running ones as \"job\", \"scan\", \"read\" and \"export\", and the last three are only cancelled by their id; only the last few finished ones are remembered)")]
    NoSuchJob,
    /// 波形の絵を頼まれたが、その音を読み込んでいない。
    #[error("the sound of asset id:{0} is not loaded, so there is no outline of it: only a sound that a sampler or an audio clip uses is loaded (`aoto --live show` prints its state under \"samples\")")]
    NoOutline(aoto_core::AssetId),
    /// 波形の絵を頼まれた範囲が、空か、音の外にある。
    #[error("there is nothing to draw from frame {start} to {end}: the sound has {frames} frames, and the end must be after the start")]
    NoSuchPart { start: u64, end: u64, frames: usize },
    #[error("an outline has 1 to {most} points, not {points}", most = aoto_ipc::MAX_OUTLINE_POINTS)]
    OutlinePoints { points: u16 },
    /// 仕事を始められなかった・仕事が途中で壊れた (aoto の誤り)。何も変えていない。
    #[error("the job could not be started ({0}). Nothing was changed. Restart the app")]
    NoWorker(String),
    #[error("the job stopped because of a bug in aoto. Nothing was changed")]
    JobBroke,
    /// 録音を頼まれたトラックが、録音待ちではない。
    #[error("track {track} is not armed: arm it first (`track-set-arm {track} true`), so that a recording never lands on a track by accident")]
    NotArmed { track: TrackRef },
    #[error("a recording is already under way (take {take}): stop it first (`aoto --live record-stop`). Nothing was changed")]
    AlreadyRecording { take: String },
    #[error("a performance is being recorded into the song: stop it first (`aoto --live song-record-stop`). Nothing was changed")]
    AlreadyRecordingTheSong,
    /// 曲が、パンチの範囲をもう過ぎていて、戻らない。
    #[error("the song has passed the punch range and does not come back to it: nothing would be recorded. Move the song before its end (`aoto --live transport-seek`), or turn punch off (`aoto --live punch-set-enabled false`). Nothing was changed")]
    PunchIsOver,
    #[error("nothing is being recorded")]
    NotRecording,
    /// 終えるよう頼まれた録音は、もう終わっていて、別の録音が進んでいる。
    #[error("take {take} is no longer being recorded. Another recording is under way (take {now}), and it goes on")]
    OtherRecording { take: String, now: String },
    /// 終える・捨てるよう頼まれた演奏は、もう終わっていて、別の演奏を録っている。
    #[error("performance {turn} is no longer being recorded. Another one is under way (performance {now}), and it goes on")]
    OtherPerformance { turn: u32, now: u32 },
    /// 書く先がないので、録音できない・テイクを扱えない。
    #[error("takes are kept in the folder for unsaved work, and it cannot be used ({0})")]
    NoTakes(String),
    #[error(transparent)]
    Take(#[from] TakeError),
    /// そのテイクは、いま書いている・入れている途中。
    #[error("take {take} is still being recorded or put into the project. Nothing was changed")]
    TakeInUse { take: String },
    /// 結果を尋ねられた録音を、知らない。
    #[error("aoto does not know a recording named {take}: it was discarded, or many were made after it, or the app was started again since. `aoto --live take-list` shows what is kept")]
    UnknownTake { take: String },
    #[error("take {take} has no sound in it: it was stopped before anything reached the disk")]
    EmptyTake { take: String },
    /// ライブラリの場所を決められないので、プリセットを扱えない。
    #[error("the library cannot be used: {0}")]
    NoLibrary(String),
    #[error(transparent)]
    Library(LibraryError),
    /// 設定と索引の場所を決められないので、音のフォルダを扱えない。
    #[error("the sound folders cannot be used: {0}")]
    NoSounds(String),
    #[error(transparent)]
    Sounds(SoundError),
    /// 音のフォルダを見る仕事が、もう進んでいる。何も変えていない。
    #[error(
        "aoto is already going through the sound folders (job {job}), and does that once at a time. Nothing was started. \
         Wait for it, or cancel it (`aoto --live job-cancel {job}`). Everything else goes on beside it"
    )]
    ScanRunning { job: JobId },
    /// 見つけた音を読む仕事に、新しい頼みが代わった。音にも、頼み方にも、悪いところはない。
    #[error(
        "a newer request for a sound took the place of this one. Nothing is wrong with the sound"
    )]
    ReadReplaced,
    /// 見つけた音の読み込みが、止まったまま進まない。何も変えていない。
    #[error(
        "the disk does not answer: aoto has been waiting for it to read a sound, and nothing arrives. \
         Until it answers, no sound can be looked at before it is imported (restarting the app helps too). \
         Everything else goes on"
    )]
    NotAnswering,
    /// 音の索引を読むのが、止まったまま進まない。何も変えていない。
    #[error(
        "the disk does not answer: aoto has been waiting for it to read its own list of the sounds, and nothing arrives. \
         Until it answers, no sound can be searched (restarting the app helps too). Everything else goes on"
    )]
    IndexNotAnswering,
    /// トラックの音を、新しいトラックにできなかった。
    #[error(transparent)]
    Bounce(#[from] BounceError),
    /// クリップを切れなかった。
    #[error(transparent)]
    Slice(#[from] SliceError),
    /// いくつもの音声ファイルを、まとめて取り込めなかった。
    #[error(transparent)]
    Several(#[from] SeveralError),
    #[error(transparent)]
    MidiFile(#[from] MidiFileError),
    #[error(transparent)]
    MidiExport(#[from] MidiExportError),
    /// クリップの音の一部を聞けなかった。
    #[error(transparent)]
    Hear(#[from] HearError),
    /// 音を書き出せなかった。
    #[error(transparent)]
    Render(#[from] RenderError),
    /// 書き出しが、もう進んでいる。始めていない。
    #[error(
        "aoto is already writing audio (job {job}), and writes one file at a time. Nothing was started. \
         Wait for it, or cancel it (`aoto --live job-cancel {job}`)"
    )]
    ExportRunning { job: JobId },
    /// 探す頼みが、もうたくさん並んでいる。始めていない。
    #[error(
        "{MAX_SEARCHES} searches for sounds are waiting for their answers already. This one was not started. \
         Wait for one of them, and try again"
    )]
    ManySearches,
    /// やめると言われたが、仕事はもう確定した。やめたことにはしない。
    #[error(
        "job {job} has already made its change and is about to end, so it was not cancelled. \
         `aoto --live job-status {job}` tells how it ended"
    )]
    TooLateToCancel { job: JobId },
    #[error("the preset {name:?} does not fit there: {why}. Nothing was changed")]
    PresetMisfit { name: String, why: Misfit },
    #[error("a preset holds one device or one rack: give --device or --rack, not both")]
    OnePart,
    /// 終わった仕事が通らなかった理由 (尋ねるたびに、同じものを返す)。
    #[error(transparent)]
    Job(Arc<Error>),
    /// 音声の依頼を、音を鳴らす側が断った (知らないデバイス、受け付けないレート、音声デバイスのない実行先)。
    #[error(transparent)]
    Audio(#[from] AudioRefusal),
}

impl Error {
    /// 理由そのもの (仕事の結果として包まれていれば、中のもの)。
    fn cause(&self) -> &Self {
        match self {
            Self::Job(cause) => cause.cause(),
            other => other,
        }
    }

    /// 依頼の前提 (文書か revision) が、いまと違ったのか。
    #[must_use]
    pub fn is_stale(&self) -> bool {
        matches!(
            self.cause(),
            Self::StaleDocument { .. }
                | Self::Command(CommandError::StaleRevision { .. })
                | Self::Sounds(SoundError::Moved)
        )
    }

    /// ディスクのファイルが、信じていた中身と違ったのか (保存の競合、いまのファイルのものではない記録)。
    #[must_use]
    pub fn is_conflict(&self) -> bool {
        match self.cause() {
            Self::File(FileError::Conflict { .. }) | Self::JournalMismatch { .. } => true,
            Self::File(error @ FileError::Displaced(_)) => error.written().is_none(),
            _ => false,
        }
    }

    /// **依頼は実行された**が、ディスクへの書き出しを確かめられなかったのか (保存の置き換えは済んだ・記録は消えた)。
    /// ほかの失敗と違って、状態は変わっている。同じ依頼を送り直すと、2 度実行することになる。
    #[must_use]
    pub fn is_not_durable(&self) -> bool {
        match self.cause() {
            Self::File(FileError::Recovery(error)) => {
                matches!(error, aoto_file::recovery::JournalError::NotDurable { .. })
            }
            Self::File(error) => error.written().is_some(),
            Self::Take(TakeError::Unfinished { .. }) => true,
            Self::Library(error) => error.is_done(),
            Self::MidiExport(error) => error.is_written(),
            _ => false,
        }
    }

    /// 保存の競合で、そのときディスクにあった版の指紋 (確かめたうえで置き換えるときに、依頼に書くもの)。
    #[must_use]
    pub fn found(&self) -> Option<FileIdentity> {
        let found = match self.cause() {
            Self::File(FileError::Conflict { found, .. }) => *found,
            Self::File(FileError::Displaced(displaced)) => displaced.found,
            _ => None,
        };
        found.map(|found| FileIdentity {
            bytes: found.bytes(),
            sha256: found.sha256(),
        })
    }

    /// ほかの aoto がファイルを書き換えている最中で、待つ時間を過ぎたのか。
    #[must_use]
    pub fn is_locked(&self) -> bool {
        matches!(self.cause(), Self::File(FileError::Locked { .. }))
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
    /// マスターの全体の大きさとピークを、ここから測り直す。いつでも通る。
    MeterReset,
    /// 設定を変える。
    Set(&'a AudioChange),
    /// いまの設定で開き直す。
    Restart,
    /// 入力の音を、いまの文書で聞き始める。`turn` は、頼んだ人が見ていた番号で、いまと違えば断る。
    Listen { turn: u32 },
    /// 聞くのをやめる。いつでも通る。
    Quiet,
    /// MIDI の入力のこと。答えの `midi` に、状態を入れる。
    Midi(MidiAsk<'a>),
    /// 試し聞きを止める。いつでも通る。
    Hush,
    /// ドラムのパッドを 1 度鳴らす (鳴るパッドだと、確かめてある)。
    Pad {
        track: TrackId,
        pad: PadId,
        velocity: u8,
    },
    /// 試し聞きの設定を変える。
    Preview(PreviewChange),
}

/// MIDI の依頼 ([`Request`] の `midi_*`) の中身。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MidiAsk<'a> {
    /// いまの状態。
    Status,
    /// 使う入力を選ぶ。
    Set(&'a MidiInputs),
    /// 機器から届いたのと同じ道で、流す (検査は済んでいる)。
    Send(&'a [MidiMessage]),
    /// 次に動いたつまみ・パッドを割り当てる先 (`None` なら、待つのをやめる)。`only` があれば、その番号の待ちのときだけ。
    Learn {
        target: Option<MappedTo>,
        only: Option<u32>,
    },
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

    /// 取り込んでいない音 `play` を、いまの文書のあいだ鳴らし始める (試し聞き)。前の音は止める。`over` なら、0 dBFS を超えても止めない。
    /// **待たない**: 読むのは、別のスレッド。どうなったかは、答えの状態と、そのあとの状態に出る。
    ///
    /// # Errors
    ///
    /// 断るとき。前の音は、鳴ったまま。
    fn play(
        &mut self,
        play: Play,
        over: bool,
        document: &Document,
    ) -> Result<AudioReport, AudioRefusal> {
        let _ = (play, over, document);
        Err(AudioRefusal::needs_app())
    }

    /// 試し聞きが鳴っていれば、止める。待たない。
    fn hush(&mut self) {}

    /// 音声スレッドが最後に書いた再生位置。音声の流れを持たなければ `None` (答えには、命じた位置が載る)。
    /// `document` は、いまの文書 (流れがないあいだは、次に流れを開いたらどこから続くかを、これで決める)。
    /// 数を読むだけ (待たない)。
    fn playhead(&self, document: &Document) -> Option<Heard> {
        let _ = document;
        None
    }

    /// `document` のコンプレッサーとリミッターが、いま下げている量。音声の流れを持たなければ空。数を読むだけ (待たない)。
    fn reductions(&self, document: &Document) -> Vec<Reduction> {
        let _ = document;
        Vec::new()
    }

    /// 入力を開いて、録音を始める。`document` は、頼まれた文書。入力が届き始めたら、エンジンに、いつ始めるかを頼む。
    /// 返すのは、書く側。開けたかどうかは、まだ分からない ([`aoto_recording::Stage::Opening`])。**待たない**。
    ///
    /// # Errors
    ///
    /// 断るとき (出力の流れがない、入力デバイスがない、など)。何も開いていない。
    fn start_recording(&mut self, document: &Document) -> Result<Reel, AudioRefusal> {
        let _ = document;
        Err(AudioRefusal::needs_app())
    }

    /// 録音を、次の境で終えるよう頼む。録音していなければ、何もしない。待たない。
    fn stop_recording(&mut self) {}

    /// 録音は終わった。入力を閉じ、`husk` を、コールバックの側が壊れるまで持っておく。
    fn end_recording(&mut self, husk: Husk) -> InputEnd {
        drop(husk);
        InputEnd::default()
    }

    /// 演奏の印 ([`aoto_engine::marks`]) を頼む。`document` は、いまの文書。待たない。
    ///
    /// # Errors
    ///
    /// 断るとき (出力の流れがない)。何も頼んでいない。
    fn start_performance(&mut self, document: &Document) -> Result<(), AudioRefusal> {
        let _ = document;
        Err(AudioRefusal::needs_app())
    }

    /// 演奏の印を、いま終える。返すのは、まだ読んでいなかった印。もう終わっていたのでなければ、最後は `why` の終わりの印。待たない。
    fn end_performance(&mut self, why: TakeEnd) -> Vec<PlayedMark> {
        let _ = why;
        Vec::new()
    }

    /// 前に読んでから届いた演奏の印。始めたら、終わりの印が、必ず 1 度、最後に出る (流れがなくなっても)。待たない。
    fn performed(&mut self) -> Vec<PlayedMark> {
        Vec::new()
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

/// 録音の入力がどう終わったか ([`Sound::end_recording`])。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct InputEnd {
    /// 入力を使えなかったなら、その理由。`not_playing` は「始まらないまま出力が止まった」で、音が録れていれば当てはまらない。
    pub refusal: Option<AudioRefusal>,
    /// 流れが知らせた、取りこぼしの回数。
    pub xruns: u32,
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
    files: jobs::Disk,
    /// 進んでいる仕事と、最近終わった仕事。
    jobs: Jobs,
    /// 終える依頼 ([`Request::Quit`]) が通ったか。通ったあとは、読むだけの依頼のほかは、どれも断る
    /// (通しても、プロセスと一緒に失われるため)。
    quitting: bool,
    /// 開いている文書の、音声ファイルのフォルダを押さえておくもの (ほかの aoto の片付けを止める)。
    held: Held,
    /// 復旧用の記録のフォルダ (使えなかったときも)。この中には保存しない。
    recovery_area: Option<PathBuf>,
    /// サンプラーが鳴らす音の、置き場と読み込み。
    library: Library,
    /// 進んでいる録音と、終わった録音の結果。
    recordings: Recordings,
    /// 演奏を曲に録っていること。
    performing: song_recording::Performing,
    /// 利用者のライブラリ (プリセット) がどこにあるか。渡されていなければ、使わない理由。
    home: Result<LibraryHome, String>,
    /// 音のフォルダの設定と索引がどこにあるか。渡されていなければ、使わない理由。
    sounds: Result<SoundHome, String>,
    /// 音のフォルダを見る仕事。
    scans: Scans,
    /// 見つけた音を読む仕事。
    reads: Lane<Read>,
    searches: Lane<Search>,
    /// 音の書き出し ([`exports`])。
    exports: Lane<exports::Exporting>,
    /// つまみの動きを、エンベロープに書いているところ。
    writer: writing::Writer,
}

/// 依頼が、音声ファイルについてしたこと ([`View`] に載せる)。
#[derive(Debug, Clone, Default)]
struct AssetWork {
    left_behind: Option<LeftBehind>,
    report: Option<Box<AssetReport>>,
    /// 終わったときの文書・場所・revision。あとから尋ねられた結果 ([`Request::JobStatus`]) は、いまの文書のことではない。
    of: Option<Box<ResultOf>>,
    /// `take-list` の答え。
    takes: Option<Box<TakeList>>,
    /// 取り込んだものと、入れたところ。
    imported: Option<Imported>,
    /// まとめて取り込んだものと、入れたところ (ファイルの順)。
    imported_together: Option<Vec<Imported>>,
    /// プリセットの依頼の答え。
    presets: Option<Box<PresetReport>>,
    /// 音のフォルダの依頼の答え。
    sounds: Option<Box<SoundReport>>,
    /// 書き出しの結果。
    exported: Option<Box<ExportReport>>,
    /// バウンスの結果。
    bounced: Option<Box<BounceReport>>,
    /// 切ったクリップの結果。
    sliced: Option<Box<SliceReport>>,
    /// 読んだ MIDI ファイルと、そこから置いたクリップと、書いたもの。
    midi_listing: Option<Box<MidiListing>>,
    midi_placed: Option<Box<MidiPlaced>>,
    midi_written: Option<Box<MidiWritten>>,
}

/// [`App::execute`] に渡すもの: 依頼、準備の終わった仕事 ([`Finished`])、読み込んだ音 ([`Loaded`])、終わった録音 ([`Recorded`])。どれも、そのまま渡せる。
pub struct Order<'r>(Asked<'r>);

enum Asked<'r> {
    Request(&'r Request),
    /// 依頼と、パッドを押した時刻。
    Pressed(&'r Request, u64),
    Finished(Box<Finished>),
    Scanned(Scanned),
    Read(ReadDone),
    Searched(Searched),
    Exported(Exported),
    Loaded(Loaded),
    Recorded(Box<Recorded>),
}

impl<'r> Order<'r> {
    /// 割り当てたパッドを、時刻 `at` (ホストの時計、ナノ秒) に押した依頼。同じ依頼をそのまま渡すのと、起動の境界の決まり方だけが
    /// 違う (`aoto_engine::launch` の「パッドで押した依頼」)。
    #[must_use]
    pub const fn pressed(request: &'r Request, at: u64) -> Self {
        Self(Asked::Pressed(request, at))
    }
}

impl<'r> From<&'r Request> for Order<'r> {
    fn from(request: &'r Request) -> Self {
        Self(Asked::Request(request))
    }
}

impl From<Scanned> for Order<'_> {
    fn from(scanned: Scanned) -> Self {
        Self(Asked::Scanned(scanned))
    }
}

impl From<Searched> for Order<'_> {
    fn from(searched: Searched) -> Self {
        Self(Asked::Searched(searched))
    }
}

impl From<Exported> for Order<'_> {
    fn from(exported: Exported) -> Self {
        Self(Asked::Exported(exported))
    }
}

impl From<ReadDone> for Order<'_> {
    fn from(done: ReadDone) -> Self {
        Self(Asked::Read(done))
    }
}

impl From<Finished> for Order<'_> {
    fn from(finished: Finished) -> Self {
        Self(Asked::Finished(Box::new(finished)))
    }
}

impl From<Loaded> for Order<'_> {
    fn from(loaded: Loaded) -> Self {
        Self(Asked::Loaded(loaded))
    }
}

impl From<Recorded> for Order<'_> {
    fn from(recorded: Recorded) -> Self {
        Self(Asked::Recorded(Box::new(recorded)))
    }
}

/// 仕事になる依頼を受けた結果。
enum Begun {
    /// 進める先に渡した。
    Started(JobId),
    /// 長いことをせずに済んだか、進める先がないので、続けて終わらせた。
    Done(Box<AssetWork>),
}

/// [`App::new`] で作ったアプリが、編集を書き留めない理由。
const NO_RECOVERY_FOLDER: &str = "this aoto was started without a recovery folder";

/// [`App::with_library`] を呼んでいないアプリが、プリセットを扱わない理由。
const NO_LIBRARY: &str = "this aoto was started without one";

/// [`App::with_sounds`] を呼んでいないアプリが、音のフォルダを扱わない理由。
const NO_SOUNDS: &str = "this aoto was started without a place to keep the list of them";

/// 音のフォルダを見た結果だけの、仕事の結果。
fn looked(report: Box<SoundReport>) -> AssetWork {
    AssetWork {
        sounds: Some(report),
        ..AssetWork::default()
    }
}

/// 読み込んだ音 `sound` の、頼まれたところの絵。
fn pictured(
    named: (aoto_core::AssetId, aoto_core::Identity),
    sound: &aoto_pcm::Sample,
    part: Option<OutlinePart>,
) -> Result<SampleOutline, Error> {
    let frames = sound.frames();
    let whole = FrameSpan {
        start: 0,
        end: frames as u64,
    };
    let Some(OutlinePart { start, end, points }) = part else {
        let points = sound.outline().to_vec();
        return Ok(SampleOutline::new(named, whole, points, sound.onsets()));
    };
    if !(1..=aoto_ipc::MAX_OUTLINE_POINTS).contains(&points) {
        return Err(Error::OutlinePoints { points });
    }
    let span = FrameSpan { start, end }.within(whole);
    let nothing = || Error::NoSuchPart { start, end, frames };
    let span = span.ok_or_else(nothing)?;
    let at = |frame: u64| usize::try_from(frame).unwrap_or(frames);
    let points = sound.outline_of(&(at(span.start)..at(span.end)), points.into());
    Ok(SampleOutline::new(named, span, points, sound.onsets()))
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
        files: impl Files + Clone + Send + Sync + 'static,
        publish: impl FnMut(&Document) + Send + 'static,
    ) -> Self {
        let mut app = Self::new(session, publish);
        app.recovery = Recovery::open(recovery, Box::new(files.clone()));
        app.recovery_area = Some(recovery.to_owned());
        app.with_files(files)
    }

    /// ファイルの中身を、`files` を通して読み書きする (復旧用の記録は、作ったときのまま)。テストが、止まるディスクを渡すために使う。
    #[must_use]
    pub fn with_files(mut self, files: impl Files + Send + Sync + 'static) -> Self {
        self.files = Arc::new(files);
        self
    }

    fn opening(document: Document, unprotected: &str, sound: impl Sound + 'static) -> Self {
        let mut app = Self {
            document,
            sequence: 0,
            sound: Box::new(sound),
            recovery: Err(unprotected.to_owned()),
            files: Arc::new(Disk),
            jobs: Jobs::new(),
            quitting: false,
            held: Held::default(),
            recovery_area: None,
            library: Library::new(),
            recordings: Recordings::new(),
            performing: song_recording::Performing::default(),
            home: Err(NO_LIBRARY.to_owned()),
            sounds: Err(NO_SOUNDS.to_owned()),
            scans: Scans::default(),
            reads: Lane::new(Line::Reads, JobKind::Outline),
            searches: Lane::new(Line::Searches, JobKind::Sounds),
            exports: Lane::new(Line::Exports, JobKind::Export),
            writer: writing::Writer::default(),
        };
        app.hold_assets();
        app.sound.publish(&app.document);
        app
    }

    /// 長い仕事の準備を `worker` に任せる ([`Worker`])。任せる先のないアプリは、依頼の中で続けて行う。
    #[must_use]
    pub fn with_worker(mut self, worker: impl Worker + 'static) -> Self {
        self.jobs.worker = Some(Box::new(worker));
        self
    }

    /// 利用者のライブラリの場所を教える (決められなかったのなら、その理由)。教えていないアプリは、プリセットの依頼を断る:
    /// テストが、利用者の本物のフォルダに触ることはない。
    #[must_use]
    pub fn with_library(mut self, home: Result<LibraryHome, String>) -> Self {
        self.home = home;
        self
    }

    /// 音のフォルダの設定と索引の場所を教える (決められなかったのなら、その理由)。教えていないアプリは、音のフォルダの依頼を断る。
    #[must_use]
    pub fn with_sounds(mut self, home: Result<SoundHome, String>) -> Self {
        self.sounds = home;
        self
    }

    /// 音のフォルダを見る仕事を `scanner` に任せる ([`Scanner`])。任せる先のないアプリは、依頼の中で続けて行う。
    #[must_use]
    pub fn with_scanner(mut self, scanner: impl Scanner + 'static) -> Self {
        self.scans.scanner = Some(Box::new(scanner));
        self
    }

    /// 録音を書くことを `scribe` に任せる ([`Scribe`])。任せる先のないアプリは、録音の依頼を断る。
    #[must_use]
    pub fn with_scribe(mut self, scribe: impl Scribe + 'static) -> Self {
        self.recordings.scribe = Some(Box::new(scribe));
        self
    }

    /// サンプラーが鳴らす音の読み込みを `loader` に任せる ([`SampleLoader`])。いま要る音は、合わせて `budget` バイトまで
    /// (アプリでは [`SAMPLE_BUDGET_BYTES`])。すぐに、いまの文書の音を読みはじめる。
    /// 任せる先のないアプリは、音を読み込まない (サンプラーのトラックは無音で、[`View::samples`] は空)。
    #[must_use]
    pub fn with_loader(mut self, loader: impl SampleLoader + 'static, budget: u64) -> Self {
        self.library.load_with(loader, budget);
        self.load_samples();
        self
    }

    /// いまの文書に要る音のうち、まだないものの読み込みを進める。どの依頼のあとにも呼ぶ。
    fn load_samples(&mut self) {
        if self.quitting {
            self.library.stop();
            return;
        }
        let (document, recovery) = (&self.document, &self.recovery);
        let folder = || asset_folder(document, recovery).ok();
        (self.library).load_next(&self.files, document.session().project(), folder);
    }

    /// 読み込みが 1 つ終わった。鳴らすものが増えたら、鳴らす側へ渡す。
    fn loaded(&mut self, loaded: Loaded) -> View {
        if self.library.take(loaded) {
            self.sequence = self.sequence.saturating_add(1);
            if self.lend_samples() {
                self.sound.publish(&self.document);
            }
        }
        self.view()
    }

    /// いまの文書が使う音を、文書に持たせる。返すのは、変わったか。
    fn lend_samples(&mut self) -> bool {
        let samples = (self.library).lend(self.document.session().project());
        let changed = samples != *self.document.samples();
        self.document.lend(samples);
        changed
    }

    /// 進んでいる仕事と、その進み具合。
    #[must_use]
    pub fn job(&self) -> Option<Job> {
        self.jobs.running.as_ref().map(Running::shown)
    }

    /// 並んで進んでいる、音のフォルダを見る仕事。
    #[must_use]
    pub fn scan(&self) -> Option<Job> {
        self.scans.running.as_ref().map(Going::shown)
    }

    /// いまの録音と、最後に終わった録音の結果。[`App::view`] に入っているものと同じ。
    #[must_use]
    pub fn recording(&self) -> RecordingChange {
        RecordingChange {
            document: self.document.id(),
            sequence: self.sequence,
            recording: self.recordings.shown(),
            take: self.recordings.newest().cloned().map(Box::new),
        }
    }

    /// 名指したパッドを、強さ `velocity` で鳴らす頼み ([`Request::PadPlay`])。鳴らないと分かっているものは、黙らせずに断る。
    fn pad_to_hear(
        &self,
        track: TrackRef,
        pad: PadRef,
        velocity: u8,
    ) -> Result<AudioAsk<'static>, Error> {
        aoto_core::check_velocity(velocity)?;
        let project = self.document.session().project();
        let (track, pad) = project.find_pad(track, pad)?;
        let own = project.tracks.iter().find(|own| own.id == track);
        if own.map(Track::instrument) != Some(Instrument::Drums) {
            let why = "its track plays another instrument (set instrument to drums to hear it)";
            return Err(AudioRefusal::silent_pad(why).into());
        }
        if pad.settings.pad_mute == BandSwitch::Enabled {
            let why = "it is muted (turn off its pad_mute to hear it)";
            return Err(AudioRefusal::silent_pad(why).into());
        }
        let Some(sample) = pad.sample else {
            let why = "it has no sound (choose one with pad-set-sample)";
            return Err(AudioRefusal::silent_pad(why).into());
        };
        // 読み込まないアプリ (テスト) では、空。
        let states = self.library.states(project, self.document.samples());
        let state = states.iter().find(|own| own.asset == sample);
        if state.is_some_and(|own| own.state != SampleStatus::Ready) {
            let why = "its sound is not loaded (see \"samples\" of show for the reason)";
            return Err(AudioRefusal::silent_pad(why).into());
        }
        Ok(AudioAsk::Pad {
            track,
            pad: pad.id,
            velocity,
        })
    }

    /// クリップの音の、フレーム `start` から `end` の手前までを読む仕事 ([`Request::ClipHear`])。
    fn part_to_hear(
        &self,
        track: TrackRef,
        scene: SceneRef,
        (start, end): (u64, u64),
    ) -> Result<Play, Error> {
        let project = self.document.session().project();
        let (_, clip) = project.clip(track, ClipRef::from(scene))?;
        let ClipContent::Audio(audio) = &clip.content else {
            return Err(HearError::Notes.into());
        };
        let source = &project.asset(audio.asset.into())?.source;
        let frames = source.frames;
        if start >= end || start >= frames {
            return Err(HearError::Nothing { start, end, frames }.into());
        }
        let folder = self.asset_folder()?.path();
        let path = folder.join(asset_file_name(&source.content));
        Ok(Play::new(&self.files, &path, None).only(start..end))
    }

    /// 録音しているか、録り終えたものを入れている途中か。アプリ本体が、終える前に待つのに使う。
    #[must_use]
    pub fn is_recording(&self) -> bool {
        self.recordings.live().is_some()
    }

    /// 終える。どの道から終わるときも、ここを通る。編集の記録を書き出し (消さない)、このあとは何も始めない: 録っていたら、そこまで、
    /// 進んでいる仕事はやめ、入れるのを待っているテイクは置き場に残す。変える依頼は断る ([`Error::Quitting`])。
    /// 待たない (録音も仕事も、終わりはいつもどおり届く)。何度呼んでもよい。終えられなかったら [`App::resume`]。
    pub fn leave(&mut self) {
        self.end_writing();
        let _ = self.stop_performance(TakeEnd::Quit);
        self.flush();
        self.quitting = true;
        self.sound.hush();
        self.stop_if_overtaken();
        self.follow_recording();
    }

    fn cut_recording(&mut self) {
        self.recordings.cut(TakeEnd::Quit);
        self.sound.stop_recording();
    }

    /// 進んでいる仕事が、どの依頼のものか。録音の終わりのように、アプリが自分で始めた仕事にもある。
    #[must_use]
    pub fn job_request(&self) -> Option<(JobId, &Request)> {
        let running = self.jobs.running.as_ref()?;
        Some((running.id, &running.request))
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
    ///
    /// サンプラーの音が、前の音の空けるはずの場所を待っていれば ([`aoto_ipc::SampleStatus::Waiting`])、それも進める: 前の音を
    /// 鳴らし終えるのは、依頼のないときにも起こる。
    pub fn flush(&mut self) {
        if let Ok(recovery) = &mut self.recovery {
            recovery.flush();
        }
        if self.library.is_waiting() {
            self.load_samples();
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
            playhead: Playhead {
                writing: self.writing(),
                ..Playhead::of(
                    session.project(),
                    session.runtime(),
                    self.sound.playhead(&self.document),
                )
            },
        }
    }

    /// 画面が描くのに必要なものの写し。
    #[must_use]
    pub fn view(&self) -> View {
        let session = self.document.session();
        let assets = self.asset_states();
        let samples = (self.library).states(session.project(), self.document.samples());
        // 位置とスロットも、書き出しが鳴らす再生の状態も、1 度だけ読んだ同じ報告から作る。セッションは進めない (読むだけ)。
        let heard = self.sound.playhead(&self.document);
        let runtime = heard.as_ref().map_or_else(
            || session.runtime().clone(),
            |heard| session.runtime_as_of(&heard.launches),
        );
        View {
            document: self.document.id(),
            sequence: self.sequence,
            project: session.project().clone().into(),
            revision: session.revision(),
            playhead: Playhead {
                writing: self.writing(),
                ..Playhead::of(session.project(), &runtime, heard)
            },
            reductions: self.sound.reductions(&self.document),
            aftermath: session.aftermath().clone(),
            runtime,
            path: self
                .document
                .path()
                .map(|path| path.to_string_lossy().into_owned()),
            dirty: self.dirty(),
            recovery: self.recovery.as_ref().map_or_else(
                |_| Vec::new(),
                |recovery| recovery.recoverable(self.document.path()),
            ),
            recovery_bytes: self.recovery.as_ref().map_or(0, Recovery::pending_bytes),
            protection: self.protection(),
            recovered: self.document.recovered().cloned(),
            audio: None,
            sample_outline: None,
            clip_detail: None,
            line_detail: None,
            asset_help: self.asset_help(&assets),
            asset_folder: self.shown_asset_folder(&assets),
            assets,
            samples,
            left_behind: None,
            imported: None,
            imported_together: None,
            asset_report: None,
            refused_routes: session.project().refused_routes(),
            refused_keys: session.project().refused_keys(),
            refused_adds: session.project().refused_adds(),
            job: self.job(),
            scan: self.scan(),
            read: self.read(),
            export: self.export(),
            exported: None,
            bounced: None,
            sliced: None,
            midi_listing: None,
            midi_placed: None,
            midi_written: None,
            started: None,
            result_of: None,
            song_recording: self.performing.shown(),
            song_recorded: self.performing.last().cloned().map(Box::new),
            recording: self.recordings.shown(),
            take: self.recordings.newest().cloned().map(Box::new),
            takes: None,
            presets: None,
            sounds: None,
        }
    }

    /// 使っている音声ファイルの状態。いつも、いま見たもの: あるかと長さだけ (中身まで確かめた結果は、[`AssetReport::verified`])。
    fn asset_states(&self) -> Vec<AssetState> {
        let project = &self.document.session().project().assets;
        if project.is_empty() {
            return Vec::new();
        }
        let contents = project.iter().map(|asset| &asset.source.content);
        let quick = match self.asset_folder() {
            Ok(folder) => folder.check(contents, Depth::Quick),
            Err(error) => vec![without_folder(&error); project.len()],
        };
        let states = project.iter().zip(quick);
        states
            .map(|(asset, check)| asset_state(asset, check, AssetDepth::Length))
            .collect()
    }

    /// 中身まで確かめた結果 `checked` を、いまの文書の音声ファイルの順で。確かめているあいだに足されたものは、入らない。
    fn verified(&self, checked: &BTreeMap<Identity, AssetCheck>) -> AssetWork {
        let assets = &self.document.session().project().assets;
        let states = assets.iter().filter_map(|asset| {
            let check = checked.get(&asset.source.content)?;
            Some(asset_state(asset, *check, AssetDepth::Content))
        });
        AssetWork {
            report: Some(Box::new(AssetReport {
                verified: Some(states.collect()),
                ..AssetReport::default()
            })),
            ..AssetWork::default()
        }
    }

    /// いま終わった仕事の結果が、どの文書の、どの状態のものか。
    fn result_of(&self) -> ResultOf {
        let path = self.document.path();
        ResultOf {
            document: self.document.id(),
            path: path.map(|path| path.to_string_lossy().into_owned()),
            revision: self.document.session().revision(),
        }
    }

    /// いまの文書の音声ファイルのフォルダ: 保存してあれば、その隣。まだなら、復旧用の記録の隣。
    fn asset_folder(&self) -> Result<AssetFolder, Error> {
        asset_folder(&self.document, &self.recovery)
    }

    /// いまの文書の音声ファイルのフォルダを押さえる。もう押さえてあれば、何もしない。
    fn hold_assets(&mut self) {
        match self.asset_folder() {
            Ok(folder) => self.held.follow(&folder),
            Err(_) => self.held.release(),
        }
    }

    /// 音声ファイルを使っているときの、そのフォルダ。
    fn shown_asset_folder(&self, states: &[AssetState]) -> Option<String> {
        let folder = self.asset_folder().ok().filter(|_| !states.is_empty())?;
        Some(folder.path().to_string_lossy().into_owned())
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
    fn edit(&mut self, command: Command) -> Result<(), Error> {
        self.edit_with(Entry::Dispatch {
            command,
            gesture: None,
        })
    }

    /// 編集 `commands` を、1 つのまとまりとして実行して、記録に書き留める (Undo の 1 段)。
    fn edit_together(&mut self, commands: Vec<Command>) -> Result<(), Error> {
        self.edit_with(Entry::Batch {
            commands,
            gesture: None,
        })
    }

    fn edit_with(&mut self, entry: Entry) -> Result<(), Error> {
        self.change(aoto_ipc::Expected::NOTHING, entry, None)
            .map(|_| ())
    }

    /// `entry` を実行して、編集なら書き留める。返すのは、その前の履歴の位置。`pressed` は、パッドで押した時刻。
    ///
    /// 触っているつまみのうち、これが終わらせるものは、先に書く。これが断られたら、それも、なかったことにする。
    fn change(
        &mut self,
        expected: aoto_ipc::Expected,
        entry: Entry,
        pressed: Option<u64>,
    ) -> Result<Position, Error> {
        self.document.expect(expected)?;
        let (commands, gesture) = match &entry {
            Entry::Dispatch { command, gesture } => (std::slice::from_ref(command), gesture),
            Entry::Batch { commands, gesture } => (commands.as_slice(), gesture),
            // 依頼ではないので、手を終わらせない。
            Entry::Draw { .. } | Entry::Perform { .. } | Entry::Draft { .. } => (&[][..], &None),
        };
        let edits = commands.iter().all(|own| own.class() == CommandClass::Edit);
        let held = self.hold_for(commands, gesture.as_deref());
        let since = self.document.session().position();
        let done = self.expect_edits(expected, commands).and_then(|()| {
            let launches = self.sound.launches(&self.document);
            match (&entry, pressed) {
                (Entry::Dispatch { command, .. }, Some(at)) => {
                    self.document.press(command, at, &launches)?;
                }
                (Entry::Dispatch { command, gesture }, None) => {
                    (self.document).dispatch(command, gesture.as_deref(), &launches)?;
                }
                (Entry::Batch { commands, gesture }, _) => {
                    (self.document).transact(commands, gesture.as_deref(), &launches)?;
                }
                (Entry::Draw { lines }, _) => self.document.draw(lines, &launches)?,
                // 編集ではない。
                (Entry::Draft { .. }, _) => {}
                (Entry::Perform { performed, lines }, _) => {
                    self.document.perform(performed, lines, &launches)?;
                }
            }
            Ok(())
        });
        if let Err(error) = done {
            self.give_back(held);
            return Err(error);
        }
        if commands.contains(&Command::TransportStop) {
            self.sound.hush();
        }
        let mut entries = self.keep(held);
        entries.extend(edits.then_some(entry));
        self.journal(&entries);
        Ok(since)
    }

    /// 仕事を始められるか: 前提がいまと合っていて、ほかの仕事が進んでいないか。
    fn may_begin(&self, expected: aoto_ipc::Expected) -> Result<(), Error> {
        self.document.expect(expected)?;
        match &self.jobs.running {
            Some(running) => Err(Error::JobRunning { job: running.id }),
            None => Ok(()),
        }
    }

    /// 仕事を始める。進める先があれば渡し、なければ、ここで準備して確定する。
    /// 呼ぶのは、[`App::may_begin`] で確かめたあと。
    fn begin(&mut self, request: &Request, commit: Commit, plan: Plan) -> Result<Begun, Error> {
        let id = self.jobs.name();
        let progress = Arc::new(Progress::default());
        let work = Work {
            id,
            files: Arc::clone(&self.files),
            progress: Arc::clone(&progress),
            plan,
        };
        let running = Running {
            id,
            request: request.clone(),
            commit,
            progress,
            document: self.document.id(),
            path: self.document.path().map(Path::to_owned),
            stopped: None,
        };
        if let Some(worker) = &mut self.jobs.worker {
            worker.start(work).map_err(Error::NoWorker)?;
            self.jobs.named(id);
            self.jobs.running = Some(running);
            return Ok(Begun::Started(id));
        }
        self.jobs.named(id);
        let finished = work.run();
        self.commit(running, finished)
            .map(|work| Begun::Done(Box::new(work)))
    }

    /// 音声ファイルの取り込みを始める。参照を足せないと分かっているときは、写さない。
    fn import(
        &mut self,
        request: &Request,
        path: &Path,
        into: Option<&ImportTarget>,
        seen: Option<&SoundSeen>,
    ) -> Result<Begun, Error> {
        let project = self.document.session().project();
        project.check_room_for_asset()?;
        let landing = Landing::of(project, into, path)?;
        let folder = self.asset_folder()?;
        let plan = Plan::Import {
            folder,
            path: path.to_owned(),
            seen: seen.map(|seen| Token::from(seen.0.as_str())),
            hits: landing.wants_hits(),
        };
        self.begin(request, Commit::Import { landing }, plan)
    }

    /// いくつもの音声ファイルを、まとめて取り込む仕事を始める。
    fn import_several(&mut self, request: &Request, order: &SeveralOrder) -> Result<Begun, Error> {
        let landings = Landings::of(self.document.session().project(), order)?;
        let plan = Plan::Several {
            folder: self.asset_folder()?,
            files: order.files.clone(),
        };
        self.begin(request, Commit::Several(landings), plan)
    }

    /// MIDI ファイルを読む仕事を始める。
    fn read_midi(
        &mut self,
        request: &Request,
        path: &Path,
        commit: Commit,
        want: MidiWant,
    ) -> Result<Begun, Error> {
        let (path, meter) = (
            path.to_owned(),
            self.document.session().project().transport.time_signature,
        );
        self.begin(request, commit, Plan::Midi { path, want, meter })
    }

    /// トラックの音を書き出して、新しいオーディオトラックにする仕事を始める。足せないと分かっているときは、鳴らさない。
    fn bounce(&mut self, request: &Request, order: &BounceOrder) -> Result<Begun, Error> {
        let rate = order.sample_rate.or_else(|| {
            let report = self.sound.audio(AudioAsk::Status, &self.document).ok()?;
            Some(report.status.stream?.sample_rate)
        });
        let session = self.document.session();
        let bouncing = Bouncing::of(session, order, rate.unwrap_or(bounces::DEFAULT_RATE))?;
        let performance = bouncing.perform(session.project(), |own| self.sounds_of(own))?;
        let plan = Plan::Bounce {
            folder: self.asset_folder()?,
            performance: Box::new(performance),
        };
        self.begin(request, Commit::Bounce(Box::new(bouncing)), plan)
    }

    /// オーディオクリップを切って、ドラムのトラックを足す (`dry_run` なら、切れ目を答えるだけ)。
    fn slice(&mut self, order: &SliceOrder) -> Result<SliceReport, Error> {
        let samples = self.document.samples();
        let hits = |source: &_| samples.get(source).map(|sound| sound.onsets());
        let slicing = Slicing::of(self.document.session(), order, hits)?;
        if order.dry_run {
            return Ok(slicing.report(None));
        }
        self.edit_together(slicing.commands())?;
        Ok(slicing.report(Some(self.document.session().project())))
    }

    /// なくなった・書き換えられた音声ファイルを戻す仕事を始める (`replace` なら、違う中身に替える)。
    fn locate(
        &mut self,
        request: &Request,
        asset: AssetRef,
        path: &Path,
        replace: bool,
    ) -> Result<Begun, Error> {
        let asset = self.document.session().project().asset(asset)?;
        let (asset, wanted) = (asset.id, asset.source.content);
        let folder = self.asset_folder()?;
        let plan = Plan::Locate {
            folder,
            path: path.to_owned(),
            wanted,
            replace,
        };
        self.begin(request, Commit::Locate { asset, wanted }, plan)
    }

    /// 足りない音声ファイルを、見つかったフォルダ `from` から写す仕事を始める。
    fn collect(&mut self, request: &Request, from: &Path) -> Result<Begun, Error> {
        let from = AssetFolder::at(from)?;
        if !from.exists()? {
            let missing = std::io::ErrorKind::NotFound.into();
            return Err(FileError::io_at(&from.path())(missing).into());
        }
        let to = self.asset_folder()?;
        let commit = Commit::Collect { from: from.path() };
        let contents = self.document.session().asset_contents();
        let plan = Plan::Bring { from, to, contents };
        self.begin(request, commit, plan)
    }

    /// 利用者のライブラリを読み書きする仕事を始める。
    fn shelve(
        &mut self,
        request: &Request,
        act: impl FnOnce(&Self) -> Result<Act, Error>,
    ) -> Result<Begun, Error> {
        let home = self.home.clone().map_err(Error::NoLibrary)?;
        let act = act(self)?;
        let begun = self.begin(request, Commit::Library, Plan::Library { home, act });
        begun.map_err(|error| self.applied_but_not_durable(error))
    }

    /// 音のフォルダを見る仕事を、ほかの仕事と並べて始める。進める先がなければ、ここで見る。
    fn look(
        &mut self,
        request: &Request,
        expected: aoto_ipc::Expected,
        look: Look,
    ) -> Result<Begun, Error> {
        self.document.expect(expected)?;
        if let Some(running) = &self.scans.running {
            return Err(Error::ScanRunning { job: running.id });
        }
        let home = self.sounds.clone().map_err(Error::NoSounds)?;
        let id = self.jobs.name();
        let progress = Arc::new(Progress::default());
        let scan = Scan {
            id,
            files: Arc::clone(&self.files),
            progress: Arc::clone(&progress),
            home,
            look,
        };
        let Some(scanner) = &mut self.scans.scanner else {
            self.jobs.named(id);
            return Ok(Begun::Done(Box::new(looked(scan.run().outcome?))));
        };
        scanner.start(scan).map_err(Error::NoWorker)?;
        self.jobs.named(id);
        self.scans.running = Some(Going {
            id,
            request: request.clone(),
            progress,
            stopped: None,
        });
        Ok(Begun::Started(id))
    }

    /// 音のフォルダを見る仕事が終わった。設定と索引はもう書けているので、結果を覚えて答えるだけ。文書は、頼まれたときと違ってよい。
    fn scanned(&mut self, scanned: Scanned) -> Result<View, Error> {
        let Scanned { id, outcome } = scanned;
        let going = self.scans.running.take_if(|going| going.id == id);
        let going = going.ok_or(Error::NoSuchJob)?;
        let name = (id, JobKind::Scan, Arc::clone(&going.progress));
        // やめると言うのが間に合わなかったなら、済んだと答える。
        let outcome = outcome.map_err(|error| match going.stopped {
            Some(why) => Error::Cancelled { why },
            None => error,
        });
        self.sounds_done(Line::Scans, &going.request, name, outcome)
    }

    /// 文書に関わらない、音のフォルダの仕事が終わった。結果を覚えて答える。
    fn sounds_done(
        &mut self,
        line: Line,
        request: &Request,
        name: (JobId, JobKind, Arc<Progress>),
        outcome: Result<Box<SoundReport>, Error>,
    ) -> Result<View, Error> {
        self.beside_done(line, request, name, outcome.map(looked))
    }

    /// ほかの仕事と並んで進む、文書を変えない仕事が終わった。結果を覚えて答える。
    fn beside_done(
        &mut self,
        line: Line,
        request: &Request,
        name: (JobId, JobKind, Arc<Progress>),
        outcome: Result<AssetWork, Error>,
    ) -> Result<View, Error> {
        match outcome {
            Ok(work) => {
                let work = AssetWork {
                    of: Some(Box::new(self.result_of())),
                    ..work
                };
                self.jobs.remember(line, name, Ok(work.clone()));
                Ok(self.passed(request, None, &work))
            }
            Err(error) => {
                let error = Arc::new(error);
                self.jobs.remember(line, name, Err(Arc::clone(&error)));
                Err(Error::Job(error))
            }
        }
    }

    /// 並んで進む、読む仕事と探す仕事を見回る。アプリ本体が、時間を決めて呼ぶ。`now` は、起動してからの時間 (戻らない時計)。
    ///
    /// 止まったままのスレッドを待っている頼みは、ここで終わる。返すのは、前に呼んでから、スレッドが返る前に答えた頼みと、その答え:
    /// 始めた側に伝える。
    pub fn tend_lanes(&mut self, now: Duration) -> Vec<(JobId, Error)> {
        let mut ended = self.reads.tend(&mut self.jobs, now, Error::NotAnswering);
        ended.extend((self.searches).tend(&mut self.jobs, now, Error::IndexNotAnswering));
        // 書き出しは、止まったとみなさない: 音を作るあいだも、何 GB も書き出し切るあいだも、ディスクは長く答えない。
        ended.extend(self.exports.told());
        ended
    }

    /// 見回りのあいだに答えた頼みと、その答えを、いま取り出す。スレッドも、次の見回りも待たない (終えるとき)。
    pub fn answered_lanes(&mut self) -> Vec<(JobId, Error)> {
        let mut ended = self.reads.told();
        ended.extend(self.searches.told());
        ended.extend(self.exports.told());
        ended
    }

    /// プリセットを当てる仕事を始める。
    fn load_preset(&mut self, request: &Request, name: &str, spot: Spot) -> Result<Begun, Error> {
        let home = self.home.clone().map_err(Error::NoLibrary)?;
        let name = name.to_owned();
        let commit = Commit::Preset {
            name: name.clone(),
            spot,
        };
        let folder = self.assets_of();
        self.begin(request, commit, Plan::Preset { home, name, folder })
    }

    /// いまの文書の音声ファイルのフォルダがどこか ([`App::asset_folder`] と同じところ)。ディスクは見ない。
    fn assets_of(&self) -> AssetsOf {
        assets_of(&self.document, &self.recovery)
    }

    /// 読んだプリセットを、編集として当てる。音は、もう置いてある: 当てられなければ、手放して取り下げる。
    fn apply_preset(
        &mut self,
        name: String,
        spot: &Spot,
        ready: presets::PresetReady,
    ) -> Result<PresetReport, Error> {
        let presets::PresetReady {
            preset,
            sounds,
            folder,
        } = ready;
        let (sources, placed) = sounds.unzip();
        if let Some(placed) = &placed {
            placed.is_in(&self.asset_folder()?)?;
        }
        let project = self.document.session().project();
        if spot.overwrites_an_edit(project, &preset) {
            let why = Stopped::ChainChanged;
            return Err(Error::Cancelled { why });
        }
        let refused = |why| Error::PresetMisfit {
            name: name.clone(),
            why,
        };
        let edits = presets::edits(
            project,
            spot,
            &preset,
            sources.as_deref().unwrap_or_default(),
        )
        .map_err(refused)?;
        let envelopes = presets::envelopes(project);
        let mut pulls = presets::pulls(project);
        if !edits.is_empty() {
            let added = preset.lfos().iter().map(|lfo| lfo.targets.len());
            pulls += added.sum::<usize>();
        }
        // もう同じ設定なら、Undo の段を増やさない。
        if !edits.is_empty() {
            self.edit_together(edits).map_err(|error| match error {
                Error::Command(error) => refused(Misfit::Refused(presets::plainly(error))),
                other => other,
            })?;
        }
        if let Some(placed) = placed {
            placed.keep();
        }
        // 当てる編集は、エンベロープを足さない。減った分が、抜いたデバイスのもの。
        let project = self.document.session().project();
        let removed = envelopes.saturating_sub(presets::envelopes(project));
        let pulls = pulls.saturating_sub(presets::pulls(project));
        Ok(PresetReport {
            folder,
            done: Some(PresetDone::Loaded {
                name,
                key_left_out: presets::key_left_out(&preset),
                envelopes_removed: u32::try_from(removed).unwrap_or(u32::MAX),
                lfo_targets_removed: u32::try_from(pulls).unwrap_or(u32::MAX),
            }),
            ..PresetReport::default()
        })
    }

    /// 使っている音声ファイルの中身を、すべて確かめる仕事を始める。
    fn verify(&mut self, request: &Request) -> Result<Begun, Error> {
        let contents = aoto_file::used_now(self.document.session());
        match self.asset_folder() {
            Ok(folder) if !contents.is_empty() => {
                let plan = Plan::Verify { folder, contents };
                self.begin(request, Commit::Verify, plan)
            }
            // 読むものがない。
            Ok(_) => Ok(Begun::Done(Box::new(self.verified(&BTreeMap::new())))),
            Err(error) => {
                let state = without_folder(&error);
                let checked = contents.into_iter().map(|content| (content, state));
                Ok(Begun::Done(Box::new(self.verified(&checked.collect()))))
            }
        }
    }

    /// いま使われている音声ファイルすべてと、プロジェクトが使っているもの (保存してあるファイルが指すものも)。
    fn references(&self) -> Result<References, Error> {
        let references = references(&self.document, &self.recovery)?;
        Ok(match self.document.path() {
            Some(path) => aoto_file::references_of(path, references)?,
            None => references,
        })
    }

    /// 使われていない音声ファイルを確かめる仕事を始める。`purge` なら、確定で隔離する。
    fn unused(&mut self, request: &Request, purge: bool) -> Result<Begun, Error> {
        let folder = self.asset_folder()?;
        let references = self.references()?;
        let commit = if purge {
            assets::may_purge(&folder, &mut self.held, &references)?;
            Commit::Purge
        } else {
            Commit::Unused
        };
        let plan = Plan::Survey {
            folder,
            keep: references.keep,
            purging: purge,
        };
        self.begin(request, commit, plan)
    }

    /// 隔離した音声ファイルを、もとの場所に戻す仕事を始める。
    fn restore(&mut self, request: &Request, batch: Option<&str>) -> Result<Begun, Error> {
        let folder = self.asset_folder()?;
        let plan = Plan::Restore {
            folder,
            batch: batch.map(str::to_owned),
        };
        self.begin(request, Commit::Restore, plan)
    }

    /// 保存する。別の場所への保存で、持っていく音声ファイルがあるか、保存先にもう何かあれば、仕事にする:
    /// 写すのも、保存先を読んで比べるのも、長くかかりうる。
    fn save(
        &mut self,
        request: &Request,
        path: Option<&Path>,
        acknowledged: Option<Identity>,
    ) -> Result<Begun, Error> {
        let elsewhere = path.filter(|path| self.document.path() != Some(path));
        if let Some(target) = elsewhere {
            aoto_file::save::check_destination(target, self.recovery_area.as_deref())?;
            let contents = self.document.session().asset_contents();
            // 比べるだけなら、ほかの仕事が進んでいるときは、ここで比べる (読むのは、プロジェクトファイルの上限まで)。
            let long = !contents.is_empty()
                || (self.jobs.running.is_none() && aoto_file::is_taken(target));
            // いまのフォルダを開けなくても、保存は止めない (持っていけなかったものは、`View::assets` に出る)。
            if let (true, Ok(from)) = (long, self.asset_folder()) {
                self.may_begin(aoto_ipc::Expected::NOTHING)?;
                let plan = Plan::SaveAs {
                    path: target.to_owned(),
                    belief: self.document.belief(target, acknowledged),
                    writing: self.document.check_target(target)?,
                    from,
                    to: AssetFolder::of_project(target)?,
                    contents,
                };
                let path = target.to_owned();
                return self.begin(request, Commit::Save { path }, plan);
            }
        }
        let left_behind = self.write(path, acknowledged, None)?;
        Ok(Begun::Done(Box::new(AssetWork {
            left_behind,
            ..AssetWork::default()
        })))
    }

    /// 準備の終わった仕事 `running` を確定する。短い: 音声の中身は、読みも書きもしない。
    ///
    /// やめた仕事なら、準備したものを手放すだけ (書きかけが消える)。
    #[expect(clippy::too_many_lines, reason = "仕事の種類ごとに分けるまで (#392)")]
    fn commit(&mut self, running: Running, finished: Finished) -> Result<AssetWork, Error> {
        // ライブラリと音のフォルダの仕事と、MIDI ファイルを書く仕事は、準備の中で済む。やめると言うのが間に合わなかったなら、済んだと答える。
        let done = matches!(
            running.commit,
            Commit::Library | Commit::Sounds | Commit::MidiExport
        ) && (finished.outcome.as_ref()).map_or_else(Error::is_not_durable, |_| true);
        if let Some(why) = running.stopped.filter(|_| !done) {
            return Err(Error::Cancelled { why });
        }
        let prepared = finished.outcome?;
        // 仕事の押さえを手放す前に、いまの文書のものとして押さえる: 参照を足すまでのあいだに、片付けられないように。
        self.hold_assets();
        let mut work = AssetWork::default();
        match (running.commit, prepared) {
            (Commit::Take { take, slot }, Prepared::Take(found)) => {
                let jobs::TakeReady {
                    source,
                    ready,
                    turn,
                    hold,
                } = *found;
                let session = self.document.session();
                session.check_room_for_edit(2)?;
                let project = session.project();
                project.check_room_for_asset()?;
                let added = project.assets.len() + 1;
                ready.commit(&self.asset_folder()?)?;
                let (track, scene) = (TrackRef::from(slot.0), SceneRef::from(slot.1));
                let mut edits = vec![
                    Command::AssetAdd {
                        source: Box::new(source),
                    },
                    Command::ClipSetAudio {
                        track,
                        scene,
                        asset: added.into(),
                        name: None,
                    },
                ];
                if let Some(turn) = turn {
                    edits.push(Command::ClipSetRegion {
                        track,
                        scene: scene.into(),
                        start: turn.start,
                        end: turn.start.saturating_add(turn.frames),
                    });
                    edits.push(Command::ClipSetLength {
                        track,
                        scene: scene.into(),
                        beats: whole_beats(turn.beats),
                    });
                }
                self.edit_together(edits)?;
                self.took(&take, hold, slot);
            }
            (Commit::Library, Prepared::Library(report)) => work.presets = Some(report),
            (Commit::Sounds, Prepared::Sounds(report)) => work.sounds = Some(report),
            (Commit::Preset { name, spot }, Prepared::Preset(ready)) => {
                let report = self.apply_preset(name, &spot, *ready)?;
                work.presets = Some(Box::new(report));
            }
            (Commit::MidiRead, Prepared::MidiListing(listing)) => work.midi_listing = Some(listing),
            (Commit::MidiExport, Prepared::MidiWritten(own)) => work.midi_written = Some(own),
            (Commit::MidiImport(track, scene), Prepared::MidiClip(clip)) => {
                self.edit_together(clip.commands((track, scene)))?;
                work.midi_placed = Some(Box::new(clip.placed((track, scene))));
            }
            (Commit::ListTakes, Prepared::Takes(listing)) => {
                work.takes = Some(Box::new(self.recordings.listed(listing)));
            }
            (Commit::Import { landing }, Prepared::Import(source, hits, ready)) => {
                // 断るなら、ファイルを置く前に。行き先がいまもあることは、`stop_if_overtaken` が見ている。
                let session = self.document.session();
                session.check_room_for_edit(landing.new_ids())?;
                let commands = landing.clone().commands(session, source, &hits)?;
                ready.commit(&self.asset_folder()?)?;
                self.edit_together(commands)?;
                work.imported = landing.landed(self.document.session().project());
            }
            (Commit::Several(landings), Prepared::Several(sources, ready)) => {
                // 断るなら、ファイルを置く前に。
                let session = self.document.session();
                session.check_room_for_edit(landings.new_ids())?;
                let commands = landings.commands(session.project(), sources)?;
                ready.commit(&self.asset_folder()?)?;
                self.edit_together(commands)?;
                let project = self.document.session().project();
                work.imported_together = Some(landings.landed(project));
            }
            (Commit::Bounce(bouncing), Prepared::Bounce(source, ready, heard)) => {
                // 断るなら、ファイルを置く前に。
                let session = self.document.session();
                bouncing.rehearse(session, &source, &heard.rests)?;
                let commands = bouncing.commands(session.project(), &source, &heard.rests);
                ready.commit(&self.asset_folder()?)?;
                self.edit_together(commands)?;
                let report = bouncing.report(self.document.session().project(), &heard);
                work.bounced = report.map(Box::new);
            }
            (Commit::Locate { asset, wanted }, Prepared::Locate(located, ready)) => {
                // 準備のあいだの編集で、なくなった・別の中身に替わったアセットには、何もしない。
                let now = self.document.session().project().asset(asset.into())?;
                if now.source.content != wanted {
                    return Err(Error::Cancelled {
                        why: Stopped::Retargeted,
                    });
                }
                ready.commit(&self.asset_folder()?)?;
                if let Located::Replacement(source) = located {
                    self.edit(Command::AssetReplace {
                        asset: asset.into(),
                        source: Box::new(source),
                    })?;
                }
            }
            (Commit::Collect { from }, Prepared::Bring(ready)) => {
                let left = ready.commit(&self.asset_folder()?)?;
                work.left_behind = left_behind(&from, left);
            }
            (Commit::Verify, Prepared::Verify(checked)) => work = self.verified(&checked),
            (Commit::Unused, Prepared::Survey(survey)) => {
                let folder = self.asset_folder()?;
                let references = self.references()?;
                work.report = Some(Box::new(report(survey.list(&folder, &references.keep)?)));
            }
            (Commit::Purge, Prepared::Survey(survey)) => {
                let folder = self.asset_folder()?;
                let (document, recovery) = (&self.document, &self.recovery);
                let references = || references(document, recovery);
                let held = &mut self.held;
                let done = match document.path() {
                    Some(path) => {
                        aoto_file::purge_assets(survey, COMMIT_WAIT, path, held, references)?
                    }
                    None => survey.purge(&folder, held, references)?,
                };
                work.report = Some(Box::new(report(done)));
            }
            (Commit::Restore, Prepared::Restore(found)) => {
                let (restored, left) = found.commit(&self.asset_folder()?)?;
                work.report = Some(Box::new(AssetReport {
                    restored: restored.into_iter().map(asset_file).collect(),
                    left: left.into_iter().map(left_asset).collect(),
                    ..AssetReport::default()
                }));
            }
            (Commit::Save { path }, Prepared::SaveAs(target, ready)) => {
                work.left_behind = self.write(Some(&path), None, Some((target, ready)))?;
            }
            (
                Commit::Recover {
                    journal, recovered, ..
                },
                Prepared::Bring(ready),
            ) => work.left_behind = self.replace_with(journal, *recovered, true, Some(ready))?,
            // `begin` が、対になるものだけを渡す。
            _ => return Err(Error::JobBroke),
        }
        Ok(work)
    }

    /// テイク `take` は、スロット `slot` のクリップになった。
    fn took(&mut self, take: &str, hold: Hold, slot: (TrackId, SceneId)) {
        let Some(clip) = clip_at(self.document.session().project(), slot) else {
            return;
        };
        self.recordings.placed(take, clip);
        // 書き留められなくても、クリップは入っている。テイクは「録り終えた」のままなので、一覧に残り、また入れられる。
        // もう別のところに入ったテイクは、最初の行き先のまま。
        let document = self.document.id().to_string();
        let _ = hold.published(&self.files, &document, clip.get());
    }

    /// テイクの置き場。
    fn takes(&mut self) -> Result<Takes, Error> {
        if let Some(takes) = &self.recordings.takes {
            return Ok(takes.clone());
        }
        let recovery = self.recovery.as_ref();
        let recovery = recovery.map_err(|reason| Error::NoTakes(reason.clone()))?;
        let takes = recovery.takes();
        let takes = takes.map_err(|error| Error::NoTakes(error.to_string()))?;
        Ok(self.recordings.takes.insert(takes).clone())
    }

    /// 録音を始める。
    fn record(&mut self, SlotRef { track, scene }: SlotRef) -> Result<(), Error> {
        if let Some(live) = self.recordings.live() {
            let take = live.take.clone();
            return Err(Error::AlreadyRecording { take });
        }
        if self.performing.is_live() {
            return Err(Error::AlreadyRecordingTheSong);
        }
        let project = self.document.session().project();
        let slot = project.empty_audio_slot(track, scene)?;
        let target = project.tracks.iter().find(|it| it.id == slot.0);
        let target = target.filter(|it| it.strip.armed);
        let track_name = target.ok_or(Error::NotArmed { track })?.name.clone();
        let row = project.scenes.iter().find(|row| row.id == slot.1);
        let scene_name = row.map_or_default(|row| row.name.clone());
        // 録り終えてから「入れられない」とならないように、先に確かめる。
        project.check_room_for_asset()?;
        let takes = self.takes()?;
        if self.recordings.scribe.is_none() {
            return Err(AudioRefusal::needs_app().into());
        }
        let aim = Aim {
            document: self.document.id(),
            track: slot.0,
            scene: slot.1,
        };
        let path = self.document.path().map(Path::to_owned);
        // ここから先で断っても、入力は閉じる。
        let reel = self.sound.start_recording(&self.document)?;
        let about = |sample_rate, channels, started_ms| About {
            version: TAKE_VERSION,
            document: aim.document.to_string(),
            path,
            track: aim.track.get(),
            track_name,
            scene: aim.scene.get(),
            scene_name,
            sample_rate,
            channels,
            started_ms,
        };
        let disk = Arc::clone(&self.files);
        let (taping, scribing) = self.recordings.thread(reel, (takes, disk), aim, about);
        let refused = match &mut self.recordings.scribe {
            Some(scribe) => scribe.start(scribing).err(),
            None => Some(Box::new(scribing)),
        };
        if let Some(scribing) = refused {
            taping.line.cut(TakeEnd::WriteFailed);
            let _ = self.sound.end_recording(scribing.finish().husk);
            return Err(Error::NoWorker("the recorder is gone".to_owned()));
        }
        self.sound.hush();
        self.recordings.life = Life::Taping(taping);
        Ok(())
    }

    /// 録音を終えるよう頼む。もう頼んであっても、同じ。`wanted` があれば、そのテイクの録音のときだけ。
    fn stop_recording(&mut self, wanted: Option<&str>) -> Result<(), Error> {
        let Life::Taping(taping) = &self.recordings.life else {
            return Err(Error::NotRecording);
        };
        if let Some(wanted) = wanted.filter(|wanted| *wanted != taping.take) {
            return Err(Error::OtherRecording {
                take: wanted.to_owned(),
                now: taping.take.clone(),
            });
        }
        self.recordings.cut_before_it_begins(TakeEnd::Asked);
        self.sound.stop_recording();
        Ok(())
    }

    /// 録音が終わった。録れたものがあれば、クリップにするところへ進む (始めるのは [`App::follow_recording`])。
    fn recorded(&mut self, recorded: Recorded) -> View {
        let input = self.sound.end_recording(recorded.husk);
        if let Life::Taping(taping) = &self.recordings.life {
            if taping.take == recorded.take {
                let taping = taping.clone();
                (self.recordings).ended(taping, recorded.outcome, input);
                self.sequence = self.sequence.saturating_add(1);
            }
        }
        self.view()
    }

    /// 進んでいる録音を、いまの文書に合わせる。どの依頼のあとにも呼ぶ。返すのは、録り終えたものの行き先が決まったか。
    fn follow_recording(&mut self) -> bool {
        let now = self.document.id();
        let (taping, job) = match &self.recordings.life {
            Life::Idle => return false,
            Life::Taping(taping) => {
                if self.quitting {
                    self.cut_recording();
                } else if taping.aim.document != now {
                    // 録っていたら、エンジンが、文書の替わったフレームで終える。
                    (self.recordings).cut_before_it_begins(TakeEnd::DocumentReplaced);
                }
                return false;
            }
            Life::Publishing(publishing) => (publishing.taping.clone(), publishing.job),
        };
        let (take, aim) = (taping.take.clone(), taping.aim);
        if let Some(job) = job {
            // 仕事がなくなっていれば、終わっている ([`App::finish`] が、行き先を決めた)。
            if (self.jobs.running.as_ref()).is_some_and(|running| running.id == job) {
                return false;
            }
        }
        let why = if self.quitting {
            Some("the app is quitting".to_owned())
        } else if aim.document != now {
            Some("another project was opened".to_owned())
        } else if self.jobs.running.is_some() {
            // ほかの仕事が終わったら、また来る。
            return false;
        } else {
            let slot = SlotRef {
                track: aim.track.into(),
                scene: aim.scene.into(),
            };
            match self.put(&take, slot) {
                Ok(Begun::Started(id)) => {
                    if let Life::Publishing(publishing) = &mut self.recordings.life {
                        publishing.job = Some(id);
                    }
                    return false;
                }
                // [`App::took`] が、行き先を決めた。
                Ok(Begun::Done(_)) => None,
                Err(error) => Some(error.to_string()),
            }
        };
        self.sequence = self.sequence.saturating_add(1);
        if let Some(why) = why {
            self.keep_take(&taping, false, why);
        } else {
            self.hold_assets();
            self.lend_samples();
            self.sound.publish(&self.document);
        }
        true
    }

    /// テイク `take` を、`slot` のクリップにする仕事を始める。録り終えたものも、あとから取り戻すものも、ここを通る。
    fn put(&mut self, take: &str, slot: SlotRef) -> Result<Begun, Error> {
        let project = self.document.session().project();
        let aim = project.empty_audio_slot(slot.track, slot.scene)?;
        project.check_room_for_asset()?;
        let folder = self.asset_folder()?;
        let takes = self.takes()?;
        let take = take.to_owned();
        let request = Request::TakeRecover {
            take: take.clone(),
            slot,
            expected: aoto_ipc::Expected::NOTHING,
        };
        let commit = Commit::Take {
            take: take.clone(),
            slot: aim,
        };
        let plan = Plan::Take {
            folder,
            takes,
            take,
        };
        self.begin(&request, commit, plan)
    }

    /// テイクを捨てる。
    fn discard_take(&mut self, take: &str) -> Result<(), Error> {
        let running = self.jobs.running.as_ref();
        let moving = running.is_some_and(
            |running| matches!(&running.commit, Commit::Take { take: it, .. } if it == take),
        );
        if moving || self.recordings.is_live(take) {
            return Err(Error::TakeInUse {
                take: take.to_owned(),
            });
        }
        let done = self.takes()?.discard(&self.files, take);
        let done = done.map_err(Error::from);
        // 捨てたあとの片づけが終わらなかっただけなら、テイクはもうない。
        if done.as_ref().err().is_none_or(Error::is_not_durable) {
            self.recordings.forget(take);
        }
        done
    }

    /// 仕事の準備が終わった。確定して、結果を覚える。
    fn finish(&mut self, finished: Finished) -> Result<View, Error> {
        let running = self
            .jobs
            .running
            .take_if(|running| running.id == finished.id);
        // 知らない仕事の準備は、手放す (書きかけが消える)。
        let running = running.ok_or(Error::NoSuchJob)?;
        let (request, name) = (running.request.clone(), running.name());
        match self.commit(running, finished) {
            Ok(work) => {
                let work = AssetWork {
                    of: Some(Box::new(self.result_of())),
                    ..work
                };
                self.jobs.remember(Line::Jobs, name, Ok(work.clone()));
                Ok(self.passed(&request, None, &work))
            }
            Err(error) => {
                self.unplaced(name.0, &error);
                let error = Arc::new(self.applied_but_not_durable(error));
                self.jobs
                    .remember(Line::Jobs, name, Err(Arc::clone(&error)));
                Err(Error::Job(error))
            }
        }
    }

    /// 仕事 `job` が通らなかった。録り終えたテイクを入れる仕事だったなら、テイクは置き場に残る。行き先が決まったので、通し番号を
    /// 進める (同じ番号のままだと、見ている側には、録音がまだ進んでいるところと区別が付かない)。
    fn unplaced(&mut self, job: JobId, error: &Error) {
        let Life::Publishing(publishing) = &mut self.recordings.life else {
            return;
        };
        if publishing.job != Some(job) {
            return;
        }
        if let Error::Cancelled {
            why: Stopped::Moved,
        } = error
        {
            // 別の場所に保存しただけ。文書も、スロットも、そのまま: 新しい場所に向けて、やり直す。
            publishing.job = None;
            return;
        }
        let taping = publishing.taping.clone();
        let asked = matches!(
            error,
            Error::Cancelled {
                why: Stopped::Asked
            }
        );
        self.keep_take(&taping, asked, error.to_string());
        self.sequence = self.sequence.saturating_add(1);
    }

    /// 録り終えた `taping` を、クリップにせず、置き場に残す。種類は、いまの文書とスロットを見て決める: どの道で分かっても、
    /// 同じことは同じ種類になる。`cancelled` は、やめるよう頼まれたか。
    fn keep_take(&mut self, taping: &Taping, cancelled: bool, why: String) {
        let Aim {
            document,
            track,
            scene,
        } = taping.aim;
        let project = self.document.session().project();
        let same = document == self.document.id();
        let slot = project.empty_audio_slot(track.into(), scene.into());
        let reason = match slot.err() {
            _ if self.quitting => KeptReason::Quitting,
            _ if !same => KeptReason::OtherDocument,
            Some(CommandError::SlotTaken { .. }) => KeptReason::SlotTaken,
            Some(CommandError::NoSuchTrack(_)) => KeptReason::TrackGone,
            Some(CommandError::NoSuchScene(_)) => KeptReason::SceneGone,
            _ if cancelled => KeptReason::Cancelled,
            _ => KeptReason::Failed,
        };
        let [mut track_name, mut scene_name] = taping.names.clone();
        if same {
            // 録っているあいだに名前を変えたなら、いまの名前で言う。
            let found = project.tracks.iter().find(|it| it.id == track);
            track_name = found.map_or(track_name, |it| it.name.clone());
            let found = project.scenes.iter().find(|it| it.id == scene);
            scene_name = found.map_or(scene_name, |it| it.name.clone());
        }
        (self.recordings).kept(&taping.take, reason, [track_name, scene_name], why);
    }

    /// 進んでいる仕事が、頼まれたときの文書と場所のものでなくなっていたら、やめる。どの依頼のあとにも呼ぶ。
    fn stop_if_overtaken(&mut self) {
        if self.quitting {
            let quitting = || Error::Cancelled {
                why: Stopped::Quitting,
            };
            self.reads.end_all(&mut self.jobs, quitting());
            self.searches.end_all(&mut self.jobs, quitting());
            self.exports.end_all(&mut self.jobs, quitting());
        }
        let (document, quitting) = (&self.document, self.quitting);
        // 音のフォルダを見る仕事は、文書とは関わりなく進む。やめるのは、アプリを終えるときだけ。
        if let Some(going) = self.scans.running.as_mut().filter(|_| quitting) {
            going.stop(Stopped::Quitting);
        }
        let Some(running) = &mut self.jobs.running else {
            return;
        };
        let project = document.session().project();
        let edited = match &running.commit {
            Commit::Recover { replacing, .. } => {
                (document.session().revision() != *replacing).then_some(Stopped::Edited)
            }
            Commit::Import { landing } => landing.overtaken(project),
            Commit::Several(landings) => landings.overtaken(project),
            Commit::Bounce(bouncing) => bouncing.overtaken(project),
            Commit::Take {
                slot: (track, scene),
                ..
            } => {
                let empty = project.empty_audio_slot((*track).into(), (*scene).into());
                empty.is_err().then_some(Stopped::SlotLost)
            }
            Commit::MidiImport(track, scene) => {
                let empty = project.empty_note_slot((*track).into(), (*scene).into());
                empty.is_err().then_some(Stopped::SlotLost)
            }
            Commit::Preset { spot, .. } => spot.overtaken(project),
            _ => None,
        };
        let why = if quitting {
            Stopped::Quitting
        } else if matches!(
            running.commit,
            Commit::ListTakes | Commit::Library | Commit::Sounds | Commit::MidiExport
        ) {
            // 文書のことではない (MIDI ファイルには、頼まれたときのものを書く)。
            return;
        } else if document.id() != running.document {
            Stopped::Replaced
        } else if document.path() != running.path.as_deref() {
            Stopped::Moved
        } else if let Some(why) = edited {
            why
        } else {
            return;
        };
        running.stop(why);
    }

    /// ファイルに書く。`ready` は、保存先を比べた結果 (`acknowledged` は、もう使ってある) と、保存先に写し終えた音声ファイル。まだどこにも保存していなかった文書なら、
    /// 写せなかった音声ファイルを、もとの場所に残す。
    fn write(
        &mut self,
        path: Option<&Path>,
        acknowledged: Option<Identity>,
        ready: Option<(Target, Ready<jobs::Disk>)>,
    ) -> Result<Option<LeftBehind>, Error> {
        let shown = self.asset_folder().ok();
        let shown = shown.map_or_else(PathBuf::new, |folder| folder.path());
        let unsaved = self.document.path().is_none();
        let mut left = Vec::new();
        // 触っているつまみも、ここまでを書いて、保存する。保存が断られたら、触っているままにする。
        let held = self.hold_all();
        let saved = (self.document).save(&*self.files, path, acknowledged, ready, &mut left);
        let saved = saved.map_err(Error::from);
        if saved.as_ref().is_err_and(|error| !error.is_not_durable()) {
            self.give_back(held);
            return saved.map(|()| None);
        }
        // 書いた線は、もうファイルにあるか、始め直す記録に入る。
        drop(self.keep(held));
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

    /// 通った編集を、復旧用の記録に書き留める。
    fn journal(&mut self, entries: &[Entry]) {
        if let Some(recovery) = self.recovery.as_mut().ok().filter(|_| !entries.is_empty()) {
            let document = &self.document;
            // 保存したままの文書に、何も変えない編集が通った。取り戻すものがないので、記録を始めない。
            if recovery.is_idle() && !document.dirty() {
                return;
            }
            recovery.note(
                document.id(),
                &document.origin(),
                document.session(),
                entries,
            );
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
            recovery.restart(document.id(), &document.origin(), document.session());
        }
    }

    /// 前の起動が残した作業 `journal` を取り戻して、いまの文書にする。
    ///
    /// 順に進む: 記録を読む → いまのファイルと比べる → 取り戻した文書の記録を置く (ここまでの失敗は、何も変えない:
    /// 置いたあとでフォルダを書き出せなかったら、置いたものを消す) → 文書を替える → 前の文書の記録と、取り戻した記録を消す。
    /// 最後の後始末が失敗しても、取り戻したことは変わらない (消せなかった記録は、ディスクにも一覧にも残る。
    /// 守りが弱まったことは [`View::protection`] に出る)。
    ///
    /// 写す音声ファイルがあれば、文書を替える前に、写す仕事を始める。
    fn recover(
        &mut self,
        request: &Request,
        journal: DocumentId,
        force: bool,
    ) -> Result<Begun, Error> {
        let missing = || Error::NoSuchJournal { journal };
        let recovery = self.recovery.as_ref().map_err(|_| missing())?;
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
        // まだ保存していなかった文書の音声ファイルは、記録の隣にある。新しい名前のほうへ写す
        // (ないものは写らず、取り戻したあとの `View::assets` に出る)。
        let contents = recovered.session.asset_contents();
        if recovered.origin.path.is_none() && !contents.is_empty() {
            let from = recovery.assets_of(journal)?;
            let to = recovery.assets_of(self.document.next_id())?;
            self.may_begin(aoto_ipc::Expected::NOTHING)?;
            let commit = Commit::Recover {
                journal,
                recovered: Box::new(recovered),
                replacing: self.document.session().revision(),
            };
            let plan = Plan::Bring { from, to, contents };
            return self.begin(request, commit, plan);
        }
        let left_behind = self.replace_with(journal, recovered, matches, None)?;
        Ok(Begun::Done(Box::new(AssetWork {
            left_behind,
            ..AssetWork::default()
        })))
    }

    /// 取り戻した作業を、いまの文書にする。`ready` は、新しい文書のフォルダに写し終えた音声ファイル。
    /// 返すのは、写せなかったもの。もとのフォルダに残る。
    fn replace_with(
        &mut self,
        journal: DocumentId,
        recovered: Recovered,
        matches: bool,
        ready: Option<Ready<jobs::Disk>>,
    ) -> Result<Option<LeftBehind>, Error> {
        let missing = || Error::NoSuchJournal { journal };
        let recovery = self.recovery.as_mut().map_err(|_| missing())?;
        recovery.pending(journal).ok_or_else(missing)?;
        // 取り戻した文書の記録を先に置く。置けなければ、何も変えない (前の起動の記録は、そのまま残る)。
        // 音声ファイルは、記録より先に。
        let (replaced, next) = (self.document.id(), self.document.next_id());
        let mut origin = recovered.origin.clone();
        origin.saved = origin.saved.filter(|_| matches);
        let left = match ready {
            Some(ready) => ready.commit(&recovery.assets_of(next)?)?,
            None => Vec::new(),
        };
        // 記録を置けなければ、写したものは誰も指さない。次の起動が隔離する。
        if let Err(problem) = recovery.start(next, &origin, &recovered.session) {
            return Err(Error::NotJournalled { journal, problem });
        }
        // ここから先は失敗しない。
        self.document.recover(journal, recovered, matches);
        self.writer.drop_passes();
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
    ///
    /// 渡すのは、依頼 (`&Request`) か、準備の終わった仕事 ([`Finished`])。仕事になる依頼は、進める先
    /// ([`App::with_worker`]) があれば、始めたところで答える ([`View::started`]。まだ何も変わっておらず、通し番号も
    /// 進まない)。[`Finished`] を渡すと確定し、そのときに、依頼が通ったのと同じことが起きる。
    pub fn execute<'r>(&mut self, order: impl Into<Order<'r>>) -> Result<View, Error> {
        let asked = order.into().0;
        let named = match &asked {
            Asked::Request(Request::TakeStatus { take }) => Some(take.clone()),
            _ => None,
        };
        let done = match asked {
            Asked::Request(request) => self.request(request, None),
            Asked::Pressed(request, at) => self.request(request, Some(at)),
            Asked::Finished(finished) => self.finish(*finished),
            Asked::Scanned(scanned) => self.scanned(scanned),
            Asked::Searched(searched) => self.searched(searched),
            Asked::Read(done) => self.read_done(done),
            Asked::Exported(done) => self.exported(done),
            Asked::Loaded(loaded) => Ok(self.loaded(loaded)),
            Asked::Recorded(recorded) => Ok(self.recorded(*recorded)),
        };
        let dropped = self.drop_lost_performance();
        self.stop_if_overtaken();
        let settled = self.follow_recording();
        self.load_samples();
        // 名前で尋ねられたら、その録音の結果だけを答える。まだ終わっていなければ、何も載せない。
        let take = match &named {
            Some(take) => self.recordings.result(take),
            None => self.recordings.newest(),
        };
        let take = take.cloned();
        done.map(|view| View {
            // 録り終えたものの行き先が決まったら、この答えにも出す。
            song_recording: self.performing.shown(),
            song_recorded: self.performing.last().cloned().map(Box::new),
            recording: self.recordings.shown(),
            take: take.map(Box::new),
            ..if settled || dropped {
                self.after(view)
            } else {
                view
            }
        })
        .map(|view| View {
            // やめたことは、やめさせた依頼の答えにも出る。
            job: view
                .job
                .map(|job| self.job().filter(|now| now.id == job.id).unwrap_or(job)),
            scan: view
                .scan
                .map(|scan| self.scan().filter(|now| now.id == scan.id).unwrap_or(scan)),
            read: view
                .read
                .filter(|read| read.state == JobState::Done || self.read().is_some()),
            export: view
                .export
                .filter(|job| job.state == JobState::Done || self.export().is_some()),
            ..view
        })
    }

    /// 答え `view` を、そのあとで変わった文書に合わせる。依頼そのものの結果は、そのまま。
    fn after(&self, view: View) -> View {
        View {
            audio: view.audio,
            left_behind: view.left_behind,
            imported: view.imported,
            imported_together: view.imported_together,
            asset_report: view.asset_report,
            result_of: view.result_of,
            started: view.started,
            job: view.job,
            sample_outline: view.sample_outline,
            clip_detail: view.clip_detail,
            line_detail: view.line_detail,
            takes: view.takes,
            presets: view.presets,
            sounds: view.sounds,
            scan: view.scan,
            read: view.read,
            export: view.export,
            exported: view.exported,
            bounced: view.bounced,
            sliced: view.sliced,
            midi_listing: view.midi_listing,
            midi_placed: view.midi_placed,
            midi_written: view.midi_written,
            ..self.view()
        }
    }

    #[expect(clippy::too_many_lines, reason = "組ごとのファイルに分けるまで (#392)")]
    fn request(&mut self, request: &Request, pressed: Option<u64>) -> Result<View, Error> {
        if self.quitting && request.class() != RequestClass::Read {
            return Err(Error::Quitting);
        }
        if request.class() != RequestClass::Read {
            self.listen_to_performance();
        }
        let heard = self.before_request(request);
        let mut audio = None;
        let mut begun = Begun::Done(Box::default());
        let mut ask = |sound: &mut dyn Sound, ask, document: &Document| {
            sound
                .audio(ask, document)
                .map(|report| audio = Some(report))
        };
        match request {
            Request::Show => {}
            Request::JobStatus { job } => {
                let running = [
                    self.job(),
                    self.scan(),
                    self.read(),
                    self.export(),
                    self.searches.find(*job),
                ];
                if running.iter().flatten().all(|running| running.id != *job) {
                    let (job, work) = self.jobs.result(*job).ok_or(Error::NoSuchJob)??;
                    let view = self.passed(request, None, &work);
                    let job = Some(job);
                    return Ok(match job.as_ref().map(|job| job.kind) {
                        Some(JobKind::Scan) => View { scan: job, ..view },
                        Some(JobKind::Outline) => View { read: job, ..view },
                        Some(JobKind::Export) => View {
                            export: job,
                            ..view
                        },
                        _ => View { job, ..view },
                    });
                }
                if let Some(search) = self.searches.find(*job) {
                    let job = Some(search);
                    return Ok(View {
                        job,
                        ..self.passed(request, None, &AssetWork::default())
                    });
                }
            }
            Request::JobCancel { job } => {
                let (jobs, reads, searches) = (&mut self.jobs, &mut self.reads, &mut self.searches);
                let exports = &mut self.exports;
                if reads.cancel(jobs, *job)?
                    || searches.cancel(jobs, *job)?
                    || exports.cancel(jobs, *job)?
                {
                    return Ok(self.passed(request, None, &AssetWork::default()));
                }
                let running = self.jobs.running.as_mut();
                let running = running.filter(|running| job.is_none_or(|job| job == running.id));
                // 名前がなければ、並んで進んでいるほうは、やめない: 何をやめるのか、頼んだ人が知らないかもしれない。
                let scan = self.scans.running.as_mut();
                let scan = scan.filter(|going| *job == Some(going.id));
                let (job, stopping) = match (running, scan) {
                    (Some(running), _) => (running.id, running.stop(Stopped::Asked)),
                    (None, Some(going)) => (going.id, going.stop(Stopped::Asked)),
                    (None, None) => return Err(Error::NoSuchJob),
                };
                if !stopping {
                    return Err(Error::TooLateToCancel { job });
                }
            }
            Request::AssetVerify => {
                self.may_begin(aoto_ipc::Expected::NOTHING)?;
                begun = self.verify(request)?;
            }
            Request::SampleOutline { asset, part } => {
                let project = self.document.session().project();
                let asset = project.asset(*asset)?;
                // 読み込んだ音は中身で引く。同じ中身の別のファイルが鳴っていても、使っていないファイルの絵は返さない。
                let used = project
                    .tracks
                    .iter()
                    .any(|track| track.sounds().any(|id| id == asset.id));
                let sound = self.document.samples().get(&asset.source).filter(|_| used);
                let sound = sound.ok_or(Error::NoOutline(asset.id))?;
                let named = (asset.id, asset.source.content);
                let outline = pictured(named, sound, *part)?;
                return Ok(View {
                    sample_outline: Some(Box::new(outline)),
                    ..self.passed(request, None, &AssetWork::default())
                });
            }
            Request::ClipDetail { track, scene } => {
                let (_, clip) = self.document.session().project().clip(*track, *scene)?;
                let detail = Box::new(clip.clone());
                return Ok(View {
                    clip_detail: Some(detail),
                    ..self.passed(request, None, &AssetWork::default())
                });
            }
            Request::LineDetail { track, target } => {
                let project = self.document.session().project();
                let (track, line) = project.song_line(*track, *target)?;
                let detail = Box::new(aoto_ipc::LineDetail {
                    track,
                    line: line.clone(),
                });
                return Ok(View {
                    line_detail: Some(detail),
                    ..self.passed(request, None, &AssetWork::default())
                });
            }
            Request::AssetUnused => {
                self.may_begin(aoto_ipc::Expected::NOTHING)?;
                begun = self.unused(request, false)?;
            }
            Request::AssetPurge { expected } => {
                self.may_begin(*expected)?;
                begun = self.unused(request, true)?;
            }
            Request::AssetRestore { folder, expected } => {
                self.may_begin(*expected)?;
                begun = self.restore(request, folder.as_deref())?;
            }
            Request::AssetCollect { folder, expected } => {
                self.may_begin(*expected)?;
                begun = self.collect(request, folder)?;
            }
            Request::AssetImport {
                path,
                into,
                seen,
                expected,
            } => {
                self.may_begin(*expected)?;
                begun = self.import(request, path, into.as_ref(), seen.as_ref())?;
            }
            Request::AssetsImport { order, expected } => {
                self.may_begin(*expected)?;
                begun = self.import_several(request, order)?;
            }
            Request::Bounce { order, expected } => {
                self.may_begin(*expected)?;
                begun = self.bounce(request, order)?;
            }
            Request::ClipSlice { order, expected } => {
                self.document.expect(*expected)?;
                let report = self.slice(order)?;
                begun = Begun::Done(Box::new(AssetWork {
                    sliced: Some(Box::new(report)),
                    ..AssetWork::default()
                }));
            }
            Request::AssetLocate {
                asset,
                path,
                replace,
                expected,
            } => {
                self.may_begin(*expected)?;
                begun = self.locate(request, *asset, path, *replace)?;
            }
            Request::AudioStatus => ask(&mut *self.sound, AudioAsk::Status, &self.document)?,
            Request::AudioDevices => ask(&mut *self.sound, AudioAsk::Devices, &self.document)?,
            Request::Meters => ask(&mut *self.sound, AudioAsk::Meters, &self.document)?,
            Request::MeterReset => {
                ask(&mut *self.sound, AudioAsk::MeterReset, &self.document)?;
            }
            Request::MidiStatus => {
                let status = AudioAsk::Midi(MidiAsk::Status);
                ask(&mut *self.sound, status, &self.document)?;
            }
            Request::MidiSet { inputs, expected } => {
                without_precondition(expected)?;
                let set = AudioAsk::Midi(MidiAsk::Set(inputs));
                ask(&mut *self.sound, set, &self.document)?;
            }
            Request::MidiSend { bytes, expected } => {
                without_precondition(expected)?;
                let messages = aoto_ipc::midi_messages(bytes)?;
                let send = AudioAsk::Midi(MidiAsk::Send(&messages));
                ask(&mut *self.sound, send, &self.document)?;
            }
            Request::MidiLearn {
                target,
                only,
                expected,
            } => {
                self.document.expect(*expected)?;
                let project = self.document.session().project();
                let target = target
                    .map(|target| project.map_target(target))
                    .transpose()?;
                let learn = AudioAsk::Midi(MidiAsk::Learn {
                    target,
                    only: *only,
                });
                ask(&mut *self.sound, learn, &self.document)?;
            }
            Request::AudioSet { change, expected } => {
                without_precondition(expected)?;
                ask(&mut *self.sound, AudioAsk::Set(change), &self.document)?;
            }
            Request::AudioRestart { expected } => {
                without_precondition(expected)?;
                ask(&mut *self.sound, AudioAsk::Restart, &self.document)?;
            }
            Request::MonitorListen {
                listening,
                turn,
                expected,
            } => {
                self.document.expect(*expected)?;
                let listen = match (listening, expected.document, turn) {
                    (false, _, _) => AudioAsk::Quiet,
                    (true, Some(_), Some(turn)) => AudioAsk::Listen { turn: *turn },
                    (true, _, _) => return Err(AudioRefusal::stale_listen(None).into()),
                };
                ask(&mut *self.sound, listen, &self.document)?;
            }
            Request::SoundPlay { path, seen, over } => {
                if self.is_recording() {
                    return Err(AudioRefusal::recording().into());
                }
                let play = Play::new(&self.files, path, seen.as_ref());
                audio = Some(self.sound.play(play, *over, &self.document)?);
            }
            Request::ClipHear {
                track,
                scene,
                start,
                end,
                over,
                expected,
            } => {
                self.document.expect(*expected)?;
                if self.is_recording() {
                    return Err(AudioRefusal::recording().into());
                }
                let play = self.part_to_hear(*track, *scene, (*start, *end))?;
                audio = Some(self.sound.play(play, *over, &self.document)?);
            }
            Request::PadPlay {
                track,
                pad,
                velocity,
                expected,
            } => {
                self.document.expect(*expected)?;
                let hit = self.pad_to_hear(*track, *pad, *velocity)?;
                ask(&mut *self.sound, hit, &self.document)?;
            }
            Request::SoundStop => ask(&mut *self.sound, AudioAsk::Hush, &self.document)?,
            Request::SoundPlaySet { change } => {
                ask(&mut *self.sound, AudioAsk::Preview(*change), &self.document)?;
            }
            Request::Dispatch {
                command,
                expected,
                gesture,
            } => {
                let entry = Entry::Dispatch {
                    command: command.clone(),
                    gesture: gesture.clone(),
                };
                let since = self.change(*expected, entry, pressed)?;
                let touching = Touching::now(gesture.as_deref(), std::slice::from_ref(command));
                self.turn_knobs(touching, since);
                self.after_touching(touching, since, heard.as_ref());
            }
            Request::Batch {
                commands,
                expected,
                gesture,
            } => {
                let entry = Entry::Batch {
                    commands: commands.clone(),
                    gesture: gesture.clone(),
                };
                let since = self.change(*expected, entry, None)?;
                let touching = Touching::now(gesture.as_deref(), commands);
                self.turn_knobs(touching, since);
                self.after_touching(touching, since, heard.as_ref());
            }
            Request::Touch {
                gesture,
                grip,
                commands,
                moves,
                expected,
            } => {
                self.document.expect(*expected)?;
                self.check_moves(commands, moves)?;
                let since = if commands.is_empty() {
                    self.document.session().position()
                } else {
                    let entry = Entry::Batch {
                        commands: commands.clone(),
                        gesture: Some(gesture.clone()),
                    };
                    self.change(*expected, entry, None)?
                };
                let touching = Touching {
                    gesture: Some(gesture),
                    grip: *grip,
                    moves,
                    commands,
                };
                self.turn_knobs(touching, since);
                self.after_touching(touching, since, heard.as_ref());
            }
            Request::New { expected } => {
                self.document.expect(*expected)?;
                let replaced = self.document.id();
                self.document.reset();
                self.writer.drop_passes();
                self.forget_journal(replaced);
            }
            Request::Open { path, expected } => {
                self.document.expect(*expected)?;
                let replaced = self.document.id();
                self.document.open(path)?;
                self.writer.drop_passes();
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
                match self.save(request, path.as_deref(), acknowledged) {
                    Ok(done) => begun = done,
                    Err(error) => return Err(self.applied_but_not_durable(error)),
                }
            }
            Request::Recover {
                journal,
                force,
                expected,
            } => {
                self.document.expect(*expected)?;
                begun = self.recover(request, *journal, *force)?;
            }
            Request::RecoveryDiscard { journal, expected } => {
                self.document.expect(*expected)?;
                if let Err(error) = self.discard(*journal) {
                    return Err(self.applied_but_not_durable(error));
                }
            }
            Request::RecordStart { slot, expected } => {
                self.document.expect(*expected)?;
                self.record(*slot)?;
            }
            Request::RecordStop { take, expected } => {
                self.document.expect(*expected)?;
                self.stop_recording(take.as_deref())?;
            }
            Request::SongRecordStart { expected } => {
                self.document.expect(*expected)?;
                self.start_performance()?;
            }
            Request::SongRecordStop { turn, expected } => {
                self.document.expect(*expected)?;
                self.performing.check(*turn)?;
                self.stop_performance(TakeEnd::Asked)?;
            }
            Request::SongRecordCancel { turn, expected } => {
                self.document.expect(*expected)?;
                self.performing.check(*turn)?;
                self.cancel_performance()?;
            }
            Request::TakeStatus { take } => {
                if !self.recordings.is_live(take) && self.recordings.result(take).is_none() {
                    return Err(Error::UnknownTake { take: take.clone() });
                }
            }
            Request::MidiRead { path } => {
                self.may_begin(aoto_ipc::Expected::NOTHING)?;
                begun = self.read_midi(request, path, Commit::MidiRead, MidiWant::Listing)?;
            }
            Request::MidiExport { order } => {
                self.may_begin(aoto_ipc::Expected::NOTHING)?;
                begun = self.write_midi(request, &order.out, &order.what)?;
            }
            Request::MidiImport { order, expected } => {
                self.may_begin(*expected)?;
                let project = self.document.session().project();
                let (track, scene) = project.empty_note_slot(order.track, order.scene)?;
                let commit = Commit::MidiImport(track, scene);
                let want = MidiWant::Clip(order.from, order.channel);
                begun = self.read_midi(request, &order.path, commit, want)?;
            }
            Request::TakeList => {
                self.may_begin(aoto_ipc::Expected::NOTHING)?;
                let takes = self.takes()?;
                begun = self.begin(request, Commit::ListTakes, Plan::ListTakes { takes })?;
            }
            Request::TakeRecover {
                take,
                slot,
                expected,
            } => {
                self.may_begin(*expected)?;
                if self.recordings.is_live(take) {
                    return Err(Error::TakeInUse { take: take.clone() });
                }
                begun = self.put(take, *slot)?;
            }
            Request::TakeDiscard { take, expected } => {
                self.document.expect(*expected)?;
                if let Err(error) = self.discard_take(take) {
                    return Err(self.applied_but_not_durable(error));
                }
            }
            Request::PresetList => {
                self.may_begin(aoto_ipc::Expected::NOTHING)?;
                begun = self.shelve(request, |_| Ok(Act::List))?;
            }
            Request::PresetSave {
                name,
                track,
                device,
                rack,
                overwrite,
                expected,
            } => {
                self.may_begin(*expected)?;
                let part = match (*device, *rack) {
                    (None, None) => Part::Chain,
                    (Some(device), None) => Part::Device(device),
                    (None, Some(rack)) => Part::Rack(rack),
                    (Some(_), Some(_)) => return Err(Error::OnePart),
                };
                let act = |app: &Self| {
                    let project = app.document.session().project();
                    let (preset, left_out) = presets::snapshot(project, *track, part)?;
                    Ok(Act::Save {
                        name: PresetName::new(name)?,
                        overwrite: overwrite.as_ref().map(|seen| seen.0.as_str().into()),
                        from: (!preset.sounds().is_empty()).then(|| app.assets_of()),
                        preset: Box::new(preset),
                        left_out,
                    })
                };
                begun = self.shelve(request, act)?;
            }
            Request::PresetLoad {
                name,
                track,
                position,
                replaces,
                replaces_rack,
                chain,
                expected,
            } => {
                self.may_begin(*expected)?;
                let project = self.document.session().project();
                let spot = Spot::find(
                    project,
                    *track,
                    *position,
                    (*replaces, *replaces_rack),
                    *chain,
                )?;
                begun = self.load_preset(request, name, spot)?;
            }
            Request::PresetRename {
                from,
                seen,
                to,
                expected,
            } => {
                self.may_begin(*expected)?;
                let act = |_: &Self| {
                    let (from, to) = (PresetName::new(from)?, PresetName::new(to)?);
                    let seen = seen.0.as_str().into();
                    Ok(Act::Rename { from, seen, to })
                };
                begun = self.shelve(request, act)?;
            }
            Request::PresetDelete {
                name,
                seen,
                expected,
            } => {
                self.may_begin(*expected)?;
                let act = |_: &Self| {
                    let name = PresetName::new(name)?;
                    let seen = seen.0.as_str().into();
                    Ok(Act::Delete { name, seen })
                };
                begun = self.shelve(request, act)?;
            }
            Request::LibrarySet { folder, expected } => {
                self.may_begin(*expected)?;
                begun = self.shelve(request, |_| Ok(Act::Choose(folder.clone())))?;
            }
            Request::SoundFolders => {
                begun = self.search(request, Seek::Folders)?;
            }
            Request::SoundSearch {
                query,
                limit,
                after,
            } => {
                let query = sounds::query(query, *limit, after.as_ref());
                begun = self.search(request, Seek::Sounds(query))?;
            }
            Request::SoundOutline { path, seen } => {
                begun = self.outline(request, path, seen)?;
            }
            Request::Export { order } => {
                begun = self.start_export(request, order)?;
            }
            Request::SoundFolderRemove { path, expected } => {
                self.may_begin(*expected)?;
                let home = self.sounds.clone().map_err(Error::NoSounds)?;
                let path = path.clone();
                begun = self.begin(request, Commit::Sounds, Plan::Sounds { home, path })?;
            }
            Request::SoundFolderAdd { path, expected } => {
                begun = self.look(request, *expected, Look::Add(path.clone()))?;
            }
            Request::SoundScan { expected } => {
                begun = self.look(request, *expected, Look::Scan)?;
            }
            // 終えてよいかを決めるだけ。プロセスを終えるのは、通ったのを見たアプリ本体 (窓を持つ側)。
            Request::Quit { discard, expected } => {
                self.document.expect(*expected)?;
                if self.dirty() && !*discard {
                    return Err(Error::UnsavedChanges);
                }
                self.writer.drop_passes();
                // 通った依頼は、作業の終わり: 保存してあるか、捨てると決めた。記録を残すと、次の起動が、
                // 捨てたはずの作業を「前の起動が残した作業」として並べる。
                self.forget_journal(self.document.id());
                self.quitting = true;
                // 答えを書き終えて本当に終わるまでのあいだにも、何も鳴り始めない。
                self.sound.hush();
            }
        }
        // ここへ来るのは、依頼が通ったときだけ。
        Ok(match begun {
            Begun::Done(work) => self.passed(request, audio, &work),
            // 始めただけ。何も変わっていない。
            Begun::Started(job) => View {
                started: Some(job),
                ..self.view()
            },
        })
    }

    /// 依頼が通った (仕事なら、確定した) あとにすることと、その答え。
    fn passed(&mut self, request: &Request, audio: Option<AudioReport>, work: &AssetWork) -> View {
        self.hold_assets();
        if !matches!(request.class(), RequestClass::Read | RequestClass::Check) {
            self.sequence = self.sequence.saturating_add(1);
        }
        if may_mend_samples(request) {
            self.library.retry();
        }
        self.lend_samples();
        if reaches_the_sound(request) {
            self.sound.publish(&self.document);
        }
        View {
            audio,
            left_behind: work.left_behind.clone(),
            imported: work.imported,
            imported_together: work.imported_together.clone(),
            asset_report: work.report.clone(),
            result_of: work.of.clone(),
            takes: work.takes.clone(),
            presets: work.presets.clone(),
            sounds: work.sounds.clone(),
            exported: work.exported.clone(),
            bounced: work.bounced.clone(),
            sliced: work.sliced.clone(),
            midi_listing: work.midi_listing.clone(),
            midi_placed: work.midi_placed.clone(),
            midi_written: work.midi_written.clone(),
            ..self.view()
        }
    }
}

fn asset_state(asset: &aoto_core::Asset, check: AssetCheck, checked: AssetDepth) -> AssetState {
    AssetState {
        asset: asset.id,
        file: asset.file_name(),
        checked,
        state: match check {
            AssetCheck::Ok => AssetStatus::Ok,
            AssetCheck::Missing => AssetStatus::Missing,
            AssetCheck::Changed => AssetStatus::Changed,
            AssetCheck::Unreadable => AssetStatus::Unreadable,
        },
    }
}

/// フォルダを開けないときの、どの音声ファイルの状態でもあるもの。
fn without_folder(error: &Error) -> AssetCheck {
    match error {
        Error::File(FileError::Asset(AssetError::NoFolder)) => AssetCheck::Missing,
        _ => AssetCheck::Unreadable,
    }
}

/// スロットにあるクリップ。
fn clip_at(project: &aoto_core::Project, (track, scene): (TrackId, SceneId)) -> Option<ClipId> {
    let row = project.scenes.iter().position(|row| row.id == scene)?;
    let track = project.tracks.iter().find(|it| it.id == track)?;
    Some(track.clips.get(row)?.as_ref()?.id)
}

/// [`App::asset_folder`]。
fn asset_folder(
    document: &Document,
    recovery: &Result<Recovery, String>,
) -> Result<AssetFolder, Error> {
    assets_of(document, recovery).find()
}

/// [`App::assets_of`]。
fn assets_of(document: &Document, recovery: &Result<Recovery, String>) -> AssetsOf {
    match (document.path(), recovery) {
        (Some(path), _) => AssetsOf::Project(path.to_owned()),
        (None, Ok(recovery)) => AssetsOf::Unsaved(recovery.path().to_owned(), document.id()),
        (None, Err(_)) => AssetsOf::Nowhere,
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
        verified: None,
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
        // 切れ目を尋ねるだけ。
        Request::ClipSlice { order, .. } if order.dry_run => false,
        // 読むだけ。保存も、前の起動の記録を捨てるのも、鳴らすものを変えない。
        // 音声の依頼は、文書を変えない: 流れを開き直したときは、音を鳴らす側が、受け取った文書を自分で鳴らす。
        // 終える依頼は、文書を変えない (鳴っているものは、プロセスが終わるときに止まる)。
        // 仕事になる依頼は、確定したときに、その依頼として渡す。
        Request::Show
        | Request::JobStatus { .. }
        | Request::JobCancel { .. }
        | Request::AssetVerify
        | Request::AssetUnused
        | Request::SampleOutline { .. }
        | Request::ClipDetail { .. }
        | Request::LineDetail { .. }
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
        | Request::AudioRestart { .. }
        | Request::MidiStatus
        | Request::MidiSet { .. }
        | Request::MidiSend { .. }
        | Request::MidiLearn { .. }
        | Request::PadPlay { .. }
        | Request::ClipHear { .. }
        | Request::MonitorListen { .. }
        | Request::SoundPlay { .. }
        | Request::SoundStop | Request::MeterReset
        | Request::SoundPlaySet { .. }
        | Request::RecordStart { .. }
        | Request::RecordStop { .. }
        // 並べたときは、自分で渡す。
        | Request::SongRecordStart { .. }
        | Request::SongRecordStop { .. }
        | Request::SongRecordCancel { .. }
        | Request::TakeStatus { .. }
        | Request::TakeList
        | Request::MidiRead { .. }
        | Request::MidiExport { .. }
        | Request::TakeDiscard { .. }
        | Request::PresetList
        | Request::PresetSave { .. }
        | Request::PresetRename { .. }
        | Request::PresetDelete { .. }
        | Request::LibrarySet { .. }
        | Request::SoundFolders
        | Request::SoundFolderAdd { .. }
        | Request::SoundFolderRemove { .. }
        | Request::SoundScan { .. }
        | Request::SoundSearch { .. }
        | Request::SoundOutline { .. }
        | Request::Export { .. } => false,
        // 編集・Undo・Redo はプロジェクトを、再生のコマンドは再生の状態を変える。
        // バッチは、中のコマンドがいくつあっても 1 つの依頼なので、渡すのも 1 度。
        // 新規と開く、取り戻すは、別のプロジェクトに替わり、再生が止まり、世代が進む。
        Request::Dispatch { .. }
        | Request::Batch { .. }
        | Request::Touch { .. }
        | Request::AssetImport { .. }
        | Request::AssetsImport { .. }
        | Request::MidiImport { .. }
        | Request::Bounce { .. }
        | Request::ClipSlice { .. }
        | Request::AssetLocate { .. }
        | Request::TakeRecover { .. }
        | Request::PresetLoad { .. }
        | Request::New { .. }
        | Request::Open { .. }
        | Request::Recover { .. } => true,
    }
}

/// 通った依頼が、読めなかった音を読めるようにしたかもしれないか。ファイルの長さが変わらない直し方は、見ただけでは分からない
/// ので、ここで読み直す (`asset-verify` は、直したと言うための依頼にもなる)。
fn may_mend_samples(request: &Request) -> bool {
    matches!(
        request,
        Request::AssetVerify
            | Request::AssetImport { .. }
            | Request::AssetsImport { .. }
            | Request::Bounce { .. }
            | Request::AssetLocate { .. }
            | Request::AssetCollect { .. }
            | Request::AssetRestore { .. }
            | Request::PresetLoad { .. }
            | Request::New { .. }
            | Request::Open { .. }
            | Request::Recover { .. }
    )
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
            )
            .with_library(self.library())
            .with_sounds(self.sounds());
            let view = app.execute(request)?;
            Ok((app.document.into_session(), view))
        };
        // 音声の依頼は、読むだけのものも、起動中のアプリが要る。プロジェクトファイルを読む前に断る
        // (ファイルが壊れていても、答えは同じ)。
        if matches!(
            request,
            Request::AudioStatus | Request::AudioDevices | Request::Meters | Request::MidiStatus
        ) {
            return Err(Error::Audio(AudioRefusal::needs_app()));
        }
        // どれが使われていないかは、起動中のアプリの、保存していない作業を見ないと決まらない。
        // 読み込んだ音を持つのも、起動中のアプリだけ。
        if matches!(
            request,
            Request::AssetUnused
                | Request::SampleOutline { .. }
                | Request::JobStatus { .. }
                | Request::TakeStatus { .. }
                | Request::TakeList
        ) {
            return Err(Error::DocumentNeedsApp);
        }
        match request.class() {
            // ライブラリの依頼は、プロジェクトを読むだけ。
            RequestClass::Read | RequestClass::Check | RequestClass::Library => {
                Ok(run(aoto_file::load_or_default(path)?)?.1)
            }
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
        project: aoto_core::Project::clone(&view.project),
        runtime: view.runtime.clone(),
        parameters: aoto_core::Catalog,
        mix_parameters: aoto_core::MixCatalog,
        clip_parameters: aoto_core::ClipCatalog,
    }
}

/// [`App::execute`] の結果を、CLI に返す応答にする。
#[must_use]
pub fn response(result: &Result<View, Error>) -> Response {
    answer(result.as_ref())
}

/// [`response`] と同じ。表示を別の形で持っているもの (アプリ本体) が使う。
#[must_use]
pub fn answer(result: Result<&View, &Error>) -> Response {
    match result {
        Ok(view) => Response::ok(Answer {
            view: project_view(view),
            path: view.path.as_deref().map(std::path::PathBuf::from),
            dirty: view.dirty,
            document: view.document,
            sequence: view.sequence,
            playhead: view.playhead.clone(),
            reductions: view.reductions.clone(),
            aftermath: view.aftermath.clone(),
            recovery: view.recovery.clone(),
            recovery_bytes: view.recovery_bytes,
            protection: view.protection.clone(),
            recovered: view.recovered.clone(),
            audio: view.audio.clone().map(Box::new),
            job: view.job.clone().map(Box::new),
            started: view.started,
            files: Box::new(AssetAnswer::from(view)),
        }),
        Err(error) => Response::Error(failure(error)),
    }
}

/// 通らなかった理由を、CLI にも画面にも同じ種類で伝える形にする。
fn failure(error: &Error) -> Failure {
    let message = error.to_string();
    let error = error.cause();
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
    } else if matches!(
        error,
        Error::JobRunning { .. }
            | Error::ScanRunning { .. }
            | Error::ManySearches
            | Error::ExportRunning { .. }
    ) {
        Failure::JobRunning { message }
    } else if matches!(error, Error::Cancelled { .. }) {
        Failure::Cancelled { message }
    } else if matches!(error, Error::ReadReplaced) {
        Failure::Replaced { message }
    } else if matches!(error, Error::NotAnswering | Error::IndexNotAnswering) {
        Failure::NotAnswering { message }
    } else if let Error::File(FileError::Asset(AssetError::SoundGone { .. })) = error {
        Failure::SoundGone { message }
    } else if let Error::File(FileError::Asset(AssetError::SoundChanged { .. })) = error {
        Failure::SoundChanged { message }
    } else if let Error::File(FileError::Asset(AssetError::SoundNotDownloaded { .. })) = error {
        Failure::SoundNotDownloaded { message }
    } else if let Error::Slice(SliceError::OneHit | SliceError::NoHitsInFile) = error {
        Failure::NothingToSlice { message }
    } else if let Error::Slice(SliceError::TooManyInFile { .. }) = error {
        Failure::TooManySlices { message }
    } else if matches!(error, Error::NoSuchJob) {
        Failure::NoSuchJob { message }
    } else if matches!(error, Error::NotArmed { .. }) {
        Failure::NotArmed { message }
    } else if matches!(
        error,
        Error::AlreadyRecording { .. } | Error::AlreadyRecordingTheSong
    ) {
        Failure::AlreadyRecording { message }
    } else if matches!(
        error,
        Error::NotRecording | Error::OtherRecording { .. } | Error::OtherPerformance { .. }
    ) {
        Failure::NotRecording { message }
    } else if matches!(
        error,
        Error::TakeInUse { .. } | Error::Take(TakeError::Busy { .. })
    ) {
        Failure::TakeInUse { message }
    } else if matches!(
        error,
        Error::UnknownTake { .. } | Error::Take(TakeError::NoSuchTake { .. })
    ) {
        Failure::NoSuchTake { message }
    } else {
        Failure::Rejected { message }
    }
}

/// [`App::execute`] が通らなかった理由を、画面に返す断りにする。種類は、CLI への応答 ([`response`]) と同じ。
#[must_use]
pub fn refusal(error: &Error) -> Refusal {
    Refusal::from(&failure(error))
}
