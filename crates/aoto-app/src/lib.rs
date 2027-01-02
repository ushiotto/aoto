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
//!   (消さない決まり。[`aoto_file::save()`])。ほかのファイルは、書きかけを置く名前にもとからあったものも含めて、変わらない。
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
//! app.document().session().project().launch.quantize = aoto_core::LaunchQuantize::None;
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
//! view.project.launch.quantize = aoto_core::LaunchQuantize::None;
//! view.dirty = true;
//! assert_eq!(app.document().session().project(), &aoto_core::Project::demo());
//! assert!(!app.document().dirty());
//! ```

mod ahead;
mod answering;
mod answers;
mod app;
mod bounce_lines;
mod bounce_marks;
mod bounces;
mod document;
mod drive;
mod error;
mod exports;
mod imports;
mod in_time;
mod jobs;
mod keeping;
mod keys;
mod knobs;
mod lane;
mod later;
mod level;
mod lines;
mod midi_export;
mod midi_files;
mod midi_tempos;
mod moving;
mod note_recording;
mod noting;
mod on_file;
mod order;
mod overdub;
mod overdub_seen;
pub mod performance;
mod placing;
mod plays;
mod preset_racks;
mod presets;
mod protection;
mod purging;
mod reads;
mod reasons;
mod recording;
mod recovery;
mod samples;
mod saves;
mod searches;
mod several;
mod slices;
mod song_pace;
mod song_recording;
mod sound_side;
mod sounds;
mod speaker;
mod stems;
mod streaming;
pub mod surface;
mod table_cuts;
mod tempos;
mod withheld;
mod writing;

use std::path::PathBuf;

pub use ahead::{Ahead, Fetched, Look};
pub use answering::STUCK_AFTER;
use aoto_file::recovery::Entry;
pub use aoto_file::sounds::Listener;
pub use aoto_file::{Disk, KeyHome, LibraryHome, SoundHome};
use aoto_ipc::{
    AssetReport, BounceReport, ExportReport, Imported, JobId, KeyReport, LeftBehind, MidiListing,
    MidiPlaced, MidiWritten, PresetReport, ResultOf, SliceReport, SoundReport, TableCutReport,
    TakeList,
};

pub use answers::{answer, refusal, response};
/// 書き出す WAV の形式。
pub use aoto_audiofile::Format as WavFormat;
/// 書き出した音の要約。
pub use aoto_engine::Stats as RenderStats;
pub use bounces::BounceError;
pub use document::{file_document, Document, ProjectFile};
pub use error::Error;
pub use exports::{
    Exported, Exporter, Exporting, RenderError, Rendered, Rendering, Span, EXPORT_RATES,
};
pub use in_time::IN_TIME_BYTES;
use jobs::Jobs;
pub use jobs::{Finished, Stopped, Work, Worker, COMMIT_WAIT};
use lane::Lane;
pub use later::{Looking, Sight};
pub use level::Leveling;
pub use midi_export::MidiExportError;
pub use midi_files::MidiFileError;
pub use moving::MovingFeed;
pub use on_file::execute_on_file;
pub use order::Order;
pub use placing::Copied;
pub use plays::{Beside, HearError, Play, Pulse, Vigil};
pub use presets::Misfit;
pub use protection::ProtectionWatch;
pub use reads::{Read, ReadDone, Reader};
use recording::Recordings;
pub use recording::{Recorded, Scribe, Scribing};
use recovery::Recovery;
pub use recovery::{Journalist, Writing, Written, DRAFT_EVERY, PENDING_LIMIT_BYTES, SYNC_EVERY};
use samples::Library;
pub use samples::{gather, Gathered, Load, Loaded, SampleLoader, SAMPLE_BUDGET_BYTES};
pub use saves::{Store, Stored, Storer};
pub use searches::{Search, Searched, Searcher, WAITING as MAX_SEARCHES};
pub use several::SeveralError;
pub use slices::SliceError;
pub use song_recording::{Drafted, Drafting};
pub use sound_side::{Acknowledged, AudioAsk, InputEnd, MidiAsk, Sound};
use sounds::Scans;
pub use sounds::{Scan, Scanned, Scanner};
pub use streaming::{Brought, Errand, Reading, SoundFiles, Trouble, MOST_STUCK};
pub use table_cuts::TableCutError;
pub use withheld::{Shielded, Withheld};
pub use writing::{JOINED_MS, LATE_MS, LET_GO_HELD_MS, LET_GO_MS, REMEMBERED_MS};

#[cfg(doc)]
use aoto_ipc::{Request, View};

/// 開いている文書と、それを変える 1 つの入口。
pub struct App {
    document: Document,
    /// 状態の通し番号 ([`View::sequence`])。何かを変えうる依頼が通るたびに 1 増える。
    sequence: u64,
    /// 読み込みだけが、続けて進んだあいだ。
    loads: Option<app::LoadRun>,
    /// 音を鳴らす側。鳴らすものが変わりうる依頼が通るたびに、変わったあとの文書を受け取る。音声の依頼も、ここへ渡す。
    sound: speaker::Speaker,
    /// 復旧用の記録。使わないアプリ ([`App::new`]、ファイルモード) と、フォルダを使えなかったアプリでは、使わない理由。
    recovery: Result<Recovery, String>,
    /// プロジェクトファイルの保存が頼むファイルシステム (ふだんは本物のディスク。テストは、失敗を差し込んだものを渡す)。
    files: drive::Drive,
    /// 進んでいる仕事と、最近終わった仕事。
    jobs: Jobs,
    /// 終える依頼 ([`Request::Quit`]) が通ったか。通ったあとは、読むだけの依頼のほかは、どれも断る
    /// (通しても、プロセスと一緒に失われるため)。
    quitting: bool,
    /// 開いている文書の、音声ファイルのフォルダを押さえておくもの (ほかの aoto の片付けを止める)。
    keeping: Option<keeping::Keeping>,
    /// 前の行き先のもの。空にするのは、答え ([`Withheld`]): 行き先を替えた依頼や、仕事の確定の答えが、自分で運び出す。答えのない
    /// ところ (断られたつまみの依頼) で入ったものは、次の答えまで待つ。答えがもう来なければ、[`App`] と一緒に手放される。
    leaving: Vec<keeping::Leaving>,
    /// いま片付けている音。終わるまで、指す編集を断る。
    going: aoto_file::assets::Going,
    /// 復旧用の記録のフォルダ (使えなかったときも)。この中には保存しない。
    recovery_area: Option<PathBuf>,
    /// サンプラーが鳴らす音の、置き場と読み込み。
    library: Library,
    /// いまの依頼が頼んだ、波形の絵。描くのは、答えを取り出すとき ([`later`])。
    picture: Option<later::Picture>,
    /// 取り出されるのを待っている知らせの、音声ファイルの見方と、そのときのプロジェクト。
    waiting_look: Option<(
        std::sync::Weak<later::Look>,
        std::sync::Arc<aoto_core::Project>,
    )>,
    /// 音声ファイルを、何回見たか ([`aoto_ipc::FilesSeen::look`])。
    looks: std::sync::Arc<std::sync::atomic::AtomicU64>,
    /// 進んでいる録音と、終わった録音の結果。
    recordings: Recordings,
    /// 演奏を曲に録っていること。
    performing: song_recording::Performing,
    /// 弾いた音をノートに録っていること。
    notes: note_recording::NoteRecordings,
    /// 利用者のライブラリ (プリセット) がどこにあるか。渡されていなければ、使わない理由。
    home: Result<LibraryHome, String>,
    /// 音のフォルダの設定と索引がどこにあるか。渡されていなければ、使わない理由。
    sounds: Result<SoundHome, String>,
    /// キーの割り当てがどこにあるか。渡されていなければ、使わない理由。
    keys: Result<KeyHome, String>,
    /// 音のフォルダを見る仕事。
    scans: Scans,
    /// 見つけた音を読む仕事。
    reads: Lane<Read>,
    searches: Lane<Search>,
    /// 書いている途中の保存 ([`saves`])。
    saves: saves::Saves,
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
    /// 少しずつ読むクリップの、テンポ。
    clip_tempo: Option<Box<aoto_ipc::ClipTempo>>,
    /// キーの依頼の答え。
    keys: Option<Box<KeyReport>>,
    /// 書き出しの結果。
    exported: Option<Box<ExportReport>>,
    /// バウンスの結果。
    bounced: Option<Box<BounceReport>>,
    /// 切ったクリップの結果。
    sliced: Option<Box<SliceReport>>,
    /// 音から切った表。
    table_cut: Option<Box<TableCutReport>>,
    /// 読んだ MIDI ファイルと、そこから置いたクリップと、書いたもの。
    midi_listing: Option<Box<MidiListing>>,
    midi_placed: Option<Box<MidiPlaced>>,
    midi_written: Option<Box<MidiWritten>>,
}

/// 仕事になる依頼を受けた結果。
enum Begun {
    /// 進める先に渡した。
    Started(JobId),
    /// 長いことをせずに済んだか、進める先がないので、続けて終わらせた。
    Done(Box<AssetWork>),
}
