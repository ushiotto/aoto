//! 起動中のアプリと CLI をつなぐ Unix ドメインソケット。1 行 1 JSON で話す。
//!
//! 1 つの接続は、こう進む。
//!
//! 1. **版を交わす。** クライアントの最初の 1 行は [`Greeting::Hello`] (`{"hello":{"protocol":6}}`)。
//!    サーバーは、自分の版 ([`PROTOCOL_VERSION`]) と同じなら、同じ形の 1 行に、この待ち受けの名前
//!    ([`Hello::instance`]) を添えて答え、違えば
//!    [`Failure::ProtocolMismatch`] を返して閉じる。最初の 1 行が版でなければ (版を交わさない古いクライアント)、
//!    それも同じ断りになる。ここまで、依頼は 1 つも読まれない。
//! 2. **依頼。** 1 行に [`Envelope`] (`{"id":"…","request":{…}}`) を 1 つ。応答は [`Response`] が 1 行。
//!    何かを変える依頼には `id` が要る。サーバーは答え終えた `id` と応答を覚えていて、同じ `id` がもう 1 度来たら、
//!    実行せずに前の応答を返す。
//!
//! # 送り直しは、決して実行されない
//!
//! 実行されるのは、最初に送った 1 通だけ。応答を受け取る前に接続が切れたら、クライアント ([`call`]) は同じ `id` に
//! 送り直しの印 ([`Envelope::retry`]) を付けて、もう 1 度だけ尋ねる。サーバーは、印の付いた依頼を実行しない:
//! 覚えていれば前の応答を返し、覚えていなければ [`Failure::OutcomeUnknown`] と答える。つなぎ直した相手が別の待ち受け
//! (起動し直したアプリ、同じ場所の別のアプリ) なら、クライアントは送り直しを送らずに、同じ「結果は分からない」を返す。
//! 最初の 1 通がどうなったか分からないときは、当てずっぽうで決めずに、分からないと言う。
//!
//! サーバーが使う資源には、すべて上限がある ([`Limits`])。
//!
//! - 1 行の長さ: 上限を超えた分は読まずに [`Failure::LineTooLong`] を返して閉じる。
//! - 同時に開いている接続の数: 超えた接続には [`Failure::Busy`] を返して閉じる。
//! - 受け取りかけの行に使うメモリの合計: 足りなくなった接続には [`Failure::Busy`] を返して閉じる。
//! - 1 つの接続の寿命: リクエストの数と、1 行がそろうまで・応答を書き終えるまでの時間に上限がある。
//! - 覚えておく `id` の数と、応答のバイト数。
//!
//! 接続ごとに読み書きのスレッドを持つので、黙っている接続がほかの接続を待たせることはない。
//! 依頼を読み解いてハンドラーを呼ぶのは 1 本のスレッドだけで、リクエストは届いた順に 1 つずつ渡る。

mod audio;
mod bounce;
mod elsewhere;
mod export;
mod identity;
mod job;
mod meters;
mod midi;
mod midi_file;
mod opened;
mod playhead;
mod presets;
mod preview;
mod recorded;
mod recording;
mod server;
mod several;
mod slice;
mod song_recording;
mod sounds;
#[cfg(feature = "proptest")]
pub mod strategies;
mod summary;
mod touch;
mod version;

use std::io::{self, Read, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use aoto_core::{
    Aftermath, AssetId, AssetRef, ChainPlace, Clip, ClipRef, Command, CommandClass, DeviceRef,
    EnvelopeTargetRef, FrameSpan, HostRef, Identity, MapTargetRef, PadId, PadRef, ProjectView,
    RackRef, RefusedAdd, RefusedKeys, RefusedRoutes, Revision, Runtime, SceneId, SceneRef, TrackId,
    TrackRef,
};
use serde::{Deserialize, Serialize};

pub use audio::{
    AudioChange, AudioDevice, AudioEvent, AudioEventKind, AudioFailure, AudioOutcome, AudioRefusal,
    AudioRefusalReason, AudioReport, AudioRetry, AudioSettings, AudioState, AudioStatus,
    AudioStream, AudioWarning, BufferChoice, BufferRange, ChannelPair, DeviceChoice, InputChange,
    InputChannels, InputDevice, InputSettings, MonitorState, Monitoring, NotAPair, NotAnInput,
    RateChoice,
};
pub use bounce::{BounceOrder, BounceReport, BounceWhat};
pub use elsewhere::{elsewhere, Elsewhere};
pub use export::{
    ExportClip, ExportFormat, ExportOrder, ExportReport, ExportTail, ExportWhat, StemReport,
    StemSilence, StemsReport,
};
pub use identity::{
    DocumentId, InstanceId, InvalidDocumentId, InvalidInstanceId, InvalidRequestId, RequestId,
};
pub use job::{InvalidJobId, Job, JobChange, JobEnd, JobId, JobKind, JobState};
pub use meters::{LiveLoudness, Meter, Meters, Reduction, TrackMeter};
pub use midi::{
    midi_messages, MidiInputs, MidiPort, MidiPortState, MidiStatus, MAX_MIDI_SEND_BYTES,
};
pub use midi_file::{
    MidiExportOrder, MidiExtra, MidiFit, MidiListing, MidiOrder, MidiPlaced, MidiTrack, MidiWhat,
    MidiWritten,
};
pub use opened::{Changes, Numbered, Numbers, Opened, Windowed};
pub use playhead::{Heard, Playhead, PlayheadChange};
pub use presets::{
    LeftSound, PresetDone, PresetEntry, PresetHost, PresetKind, PresetMisfit, PresetReport,
    PresetSeen, PresetState, SoundDepth, SoundUse,
};
pub use preview::{
    Preview, PreviewChange, PreviewMeter, PreviewSettings, PreviewSound, PreviewState,
};
pub use recording::{
    KeptReason, RecordState, Recording, RecordingChange, StoredTake, StoredTakeState, TakeFate,
    TakeList, TakeResult, UnreadableTake,
};
pub use server::{serve, serve_with, Reply, Server};
pub use several::{SeveralOrder, Spread, MAX_FILES_AT_ONCE};
pub use slice::{SliceBy, SliceCut, SliceOrder, SliceReport};
pub use song_recording::{
    beats as song_beats, KnobLeftOut, KnobLeftOutReason, PerformanceChange, PerformedNow,
    PerformedSpan, PerformedTrack, PunchedRange, SongRecorded, SongRecording,
};
pub use sounds::{
    SoundCount, SoundCursor, SoundEntry, SoundFolder, SoundFolderState, SoundIndex, SoundLeftOut,
    SoundOutline, SoundPage, SoundProblem, SoundQuery, SoundReport, SoundSeen, SoundShape,
    SoundSkip,
};
pub use summary::{
    AudioSummary, ClipSummary, ContentSummary, EnvelopeSummary, LineDetail, LineSummary,
    MasterSummary, OnScreen, PlacedClipSummary, ProjectSummary, SongSummary, TrackSummary,
    SWUNG_POINTS,
};
pub use touch::{
    HandGrip, HandMove, InvalidHandGrip, WriteRefusal, WriteRefusalReason, Writing, WritingHand,
};
pub use version::{written as protocol_name, PROTOCOL_MADE, PROTOCOL_VERSION};

/// クライアントが、1 度の読み書きを待つ時間。版を交わす 1 行は、全体でこの時間まで。
const CLIENT_TIMEOUT: Duration = Duration::from_secs(5);
/// クライアントが、版を交わす 1 行への答えとして読む長さの上限。これより長い 1 行は、版の答えではない。
const GREETING_BYTES: usize = 4096;

/// スロットの指し方: トラックと、シーン。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(deny_unknown_fields)]
pub struct SlotRef {
    pub track: TrackRef,
    pub scene: SceneRef,
}

/// 取り込んだ音の行き先 ([`Request::AssetImport`])。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum ImportTarget {
    /// オーディオトラックの空のスロット。鳴らすクリップを置く (`clip_set_audio`)。
    Slot { track: TrackRef, scene: SceneRef },
    /// サンプラーの音にする (`track_set_sample`)。トラックの音源はサンプラーに替わり、前の音もこれに替わる。
    Sampler { track: TrackRef },
    /// オーディオトラックを、いちばん後ろに足して、そのシーンに鳴らすクリップを置く。名前は、拡張子を除いたファイルの名前。
    NewAudioTrack { scene: SceneRef },
    /// ドラムのパッドの音にする (`pad_set_sample`)。前の音はこれに替わる。
    Pad { track: TrackRef, pad: PadRef },
    /// ノート `note` で鳴るパッドを足す (`pad_add`)。トラックの音源はドラムに替わる。
    NewPad { track: TrackRef, note: u8 },
    /// 切れ目で分けて、ドラムのトラックをいちばん後ろに足し、そのシーンに、もとと同じに鳴らすクリップを置く。オーディオトラックに置いてから
    /// `clip_slice` で切るのと同じ結果で、オーディオトラックは作らない。打音の頭は、写したファイルから見つける。
    Sliced { scene: SceneRef, by: SliceBy },
}

/// [`Request::PadPlay`] の、省いたときの値。
struct PadPlayDefaults;

impl PadPlayDefaults {
    const fn velocity() -> u8 {
        100
    }
}

/// [`Request`] を 1 度だけ書き、依頼のどれにも同じ答え方をするもの (名前、文書の前提) を、そこから作る。
///
/// 文書の前提は、`expected` という名前の項目。前提を断るだけの依頼は、別の名前 (`refused`) にする。
macro_rules! requests {
    ($(
        $(#[$about:meta])*
        $variant:ident $({
            $( $(#[$own:meta])* $field:ident: $type:ty ),* $(,)?
        })?
    ),* $(,)?) => {
        /// アプリに頼めることのすべて。画面も CLI も、これを `aoto_app::App::execute` に渡す。
        ///
        /// 状態を変える操作を足すときは、プロジェクトの中身か再生なら [`Command`] に、
        /// 文書そのもの (どのファイルか、保存) や設定なら、ここに variant を足す。
        /// 足した variant は [`Request::class`] で分類を選ぶまでコンパイルできない。
        #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
        #[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
        #[serde(tag = "op", rename_all = "snake_case")]
        pub enum Request {
            $(
                $(#[$about])*
                $variant $({ $( $(#[$own])* $field: $type, )* })?,
            )*
        }

        impl Request {
            /// すべての依頼の、variant の名前。
            pub const NAMES: &'static [&'static str] = &[$(stringify!($variant)),*];

            /// variant の名前 ([`Request::NAMES`] の 1 つ)。
            #[must_use]
            pub const fn name(&self) -> &'static str {
                match self {
                    $(Self::$variant $({ $($field: _),* })? => stringify!($variant),)*
                }
            }

            /// 文書の前提。付けられない依頼 (読むだけか、文書によらない) なら `None`。
            #[must_use]
            pub const fn expected(&self) -> Option<&Expected> {
                match self {
                    $(Self::$variant $({ $($field),* })? => premise!($($($field = $field)*)?),)*
                }
            }

            /// 文書の前提を書き換える。付けられない依頼なら `None`。
            pub const fn expected_mut(&mut self) -> Option<&mut Expected> {
                match self {
                    $(Self::$variant $({ $($field),* })? => premise!($($($field = $field)*)?),)*
                }
            }
        }
    };
}

/// 項目の並び (`名前 = 変数`) のうち、名前が `expected` のもの。
macro_rules! premise {
    () => { None };
    (expected = $own:ident $($name:ident = $other:ident)*) => {{
        $(let _ = $other;)*
        Some($own)
    }};
    ($name:ident = $other:ident $($rest:tt)*) => {{
        let _ = $other;
        premise!($($rest)*)
    }};
}

requests! {
    /// 現在のプロジェクトを返す (状態は変えない)
    Show,
    /// コマンドを実行し、変更後のプロジェクトを返す。
    /// `expected` (`expected_document` / `expected_revision`) があれば、アプリが開いている文書と、その revision が
    /// それと同じときだけ実行する (違えば何も変えずにエラー。[`Expected`])。
    /// `gesture` は、つまみを動かしているあいだの編集に付ける合言葉。同じ合言葉で続けた、同じものの値の書き換えは、
    /// Undo の履歴で 1 段にまとまる (`aoto_core::Session::dispatch_with`)。編集にだけ付けられる。
    Dispatch {
        command: Command,
        #[serde(flatten)]
        expected: Expected,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        gesture: Option<String>,
    },
    /// 編集コマンドの並びを、1 つのまとまりとして実行する (`aoto_core::Session::transact`)。
    /// すべて通ったときだけ確定し、Undo の履歴は 1 段、revision は 1 だけ進む。1 つでも通らなければ、何も変わらない。
    /// 並べられるのは編集だけ (Undo / Redo と再生のコマンドは入れられない)。
    /// `expected` と `gesture` は `dispatch` と同じ。
    Batch {
        commands: Vec<Command>,
        #[serde(flatten)]
        expected: Expected,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        gesture: Option<String>,
    },
    /// 手でつまみを動かす編集 `commands` (`batch` と同じ) と、その動きのくわしいところ: いつ、どの値だったか (`moves`) と、触っているか
    /// (`grip`)。書くことになっていれば (`envelope_arm`)、その動きを、鳴っているクリップのエンベロープに書く。書くのは放したときで、
    /// 触ってから放すまでの編集 (同じ `gesture`) と合わせて、Undo の 1 段。
    /// 書かないことになっていれば、`batch` と同じ。`commands` が空なら、何も変えずに、放したことだけを伝える。
    /// `moves` が触れていないつまみは、依頼が届いたときに動いたことになる (`dispatch` と `batch` で動かしたつまみも)。
    /// `commands` に入れられるのは、つまみを動かすコマンドだけで、同じつまみは 1 度だけ (違えば、何も変えずに断る)。
    /// 同じ `released` が 2 度届いても、2 度めは何もしない。
    Touch {
        gesture: String,
        grip: HandGrip,
        commands: Vec<Command>,
        moves: Vec<HandMove>,
        #[serde(flatten)]
        expected: Expected,
    },
    /// 空のプロジェクトにする (保存していない変更は捨てる)。
    /// `expected` があれば、捨てることになる文書が、見ていたものと同じときだけ実行する。
    New {
        #[serde(flatten)]
        expected: Expected,
    },
    /// プロジェクトファイルを開く (保存していない変更は捨てる)。再生は止まった状態で開く。
    /// `expected` は `new` と同じ。
    Open {
        path: PathBuf,
        #[serde(flatten)]
        expected: Expected,
    },
    /// プロジェクトファイルに保存する。`path` がなければ、いま開いているファイルに上書きする。
    /// `expected` があれば、保存することになる文書が、見ていたものと同じときだけ実行する。
    ///
    /// 保存先のファイルが、この文書が読んだ (前に保存した) ときの中身と違っていたら、何も書かずに断る
    /// ([`Failure::Conflict`]): ほかの誰かが、そのあいだに保存している。別の場所への保存は、そこにファイルがあれば断る。
    ///
    /// それでも置き換えるなら、**置き換える版の指紋**を `overwrite` に書く (断りの `found` にある。画面も CLI も、
    /// この同じ項目を使う)。ファイルがいまもその中身のときだけ、置き換える: 確かめたあとでまた変わっていたら、また断る。
    /// 「何があっても置き換える」という頼み方はない。
    Save {
        path: Option<PathBuf>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        overwrite: Option<FileIdentity>,
        #[serde(flatten)]
        expected: Expected,
    },
    /// 前の起動が残した、保存していない作業 ([`View::recovery`] の 1 つ) を取り戻す: その記録の状態を、いまの文書にする
    /// (いまの文書の保存していない変更は捨てる。再生は止まる)。取り戻した文書は、保存していない変更がある状態で開く。
    ///
    /// 記録が始まったときのファイルの中身と、いまのファイルの中身が違っていたら、何も変えずに断る
    /// ([`Failure::Conflict`])。`force` を真にすると、それでも取り戻す (そのあとの保存には `overwrite` が要る)。
    ///
    /// 記録の最後の行が欠けていたら (書いている途中で落ちた)、その 1 行を落として取り戻し、落としたことを
    /// [`View::recovered`] に出す。途中の行が壊れている記録は、取り戻さずに断る。
    Recover {
        journal: DocumentId,
        #[serde(default, skip_serializing_if = "is_false")]
        #[cfg_attr(feature = "ts", ts(as = "Option<bool>", optional))]
        force: bool,
        #[serde(flatten)]
        expected: Expected,
    },
    /// 前の起動が残した、保存していない作業 ([`View::recovery`] の 1 つ) を捨てる。いまの文書は変わらない。
    RecoveryDiscard {
        journal: DocumentId,
        #[serde(flatten)]
        expected: Expected,
    },
    /// アプリを終える (窓を閉じる・⌘Q と同じ)。保存していない変更があるときは、`discard` を付けたときだけ終える:
    /// 付けていなければ、何も変えずに断る ([`Failure::Unsaved`])。変更を捨てるのは、いつも、そう書いた依頼だけ。
    /// `expected` があれば、終える (捨てる) ことになる文書が、見ていたものと同じときだけ実行する。
    /// 通ったら、プロセスが終わるまで、読むだけの依頼のほかは、どれも断る ([`Failure::Quitting`])。
    Quit {
        /// 保存していない変更を捨てて終える。JSON で省くと `false` (捨てない)。
        #[serde(default)]
        discard: bool,
        #[serde(flatten)]
        expected: Expected,
    },
    /// 音声ファイル (WAV) を取り込む: 確かめて、プロジェクトの隣のフォルダに写し終えてから、参照を足す (`asset_add`。Undo できる)。
    /// どこで失敗しても、プロジェクトは変わらない。まだ保存していないプロジェクトのファイルは、最初の保存が持っていく。
    ///
    /// `into` があれば、足した音声ファイルをそこに入れる ([`ImportTarget`])。参照と行き先は 1 つの編集で、Undo 1 回で
    /// すべてが戻る。入れられなければ、写す前に断る。写しているあいだに入れられなくなったら (スロットにほかのクリップが入った、
    /// トラックやシーンがなくなった、など)、そこでやめる (何も足さず、入っているものに触らない)。
    ///
    /// `seen` があれば、`path` は `sound_search` で見つけた音で、これはそのしるし ([`SoundEntry::seen`]): いまもそのファイルのときだけ
    /// 取り込む。なくなった・書き換えられたなら、そう言って断る。
    AssetImport {
        path: PathBuf,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        into: Option<ImportTarget>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        seen: Option<SoundSeen>,
        #[serde(flatten)]
        expected: Expected,
    },
    /// いくつもの音声ファイルを、1 つの編集で取り込む ([`Request::AssetImport`] の、まとめて頼む形)。Undo 1 回ですべて戻る。
    ///
    /// 1 つでも取り込めなければ、何も変えずに断り、取り込めないファイルをすべて言う。入れるところが足りないときも断る。
    /// もうあるものは替えない ([`Spread`])。取り込んだものは、ファイルの順に [`View::imported_together`]。
    AssetsImport {
        order: SeveralOrder,
        #[serde(flatten)]
        expected: Expected,
    },
    /// MIDI ファイル (`.mid`) の、ノートのあるトラックを並べる ([`View::midi_listing`])。何も変えない。
    /// ディスクが答えないこともあるので、仕事になる。
    MidiRead { path: PathBuf },
    /// MIDI ファイルのトラック 1 つを、空のスロットに、ノートのクリップとして置く。1 つの編集で、Undo 1 回で戻る。
    /// 入れるのはノートだけ (テンポと拍子も変えない)。落としたものの数は、結果 ([`View::midi_placed`]) にある。
    /// ノートが多すぎれば断る。[`Request::AssetImport`] と同じ仕事で、スロットがなくなったら、そこでやめる。
    MidiImport {
        order: MidiOrder,
        #[serde(flatten)]
        expected: Expected,
    },
    /// クリップの 1 周か曲のノートを、MIDI ファイルに書く。書くのは、頼まれたときのもの: 書いているあいだに編集しても、変わらない。
    /// 文書は変わらない。書かなかったものの数は、結果 ([`View::midi_written`]) にある。
    ///
    /// 隣に書いてから置き換えるので、やめても、失敗しても、前のファイルはそのまま残る。
    MidiExport { order: MidiExportOrder },
    /// なくなった・書き換えられたアセットを、`path` のファイルから戻す。中身が同じファイルだけを受け付ける (参照は変わらない)。
    /// `replace` を真にすると、違う中身でも、それに替える (`asset_replace`。ID は変わらず、Undo できる)。
    AssetLocate {
        asset: AssetRef,
        path: PathBuf,
        #[serde(default, skip_serializing_if = "is_false")]
        #[cfg_attr(feature = "ts", ts(as = "Option<bool>", optional))]
        replace: bool,
        #[serde(flatten)]
        expected: Expected,
    },
    /// アセットの中身をすべて読んで、指紋を確かめる。何も変えない。結果は、この答えの [`View::assets`]
    /// (ほかの依頼の答えは、あるかと長さだけを見る)。
    AssetVerify,
    /// どこからも使われていない音声ファイルを、中身まで読んで確かめて並べる ([`View::asset_report`])。何も変えない。
    /// 使われているのは、いまの文書と履歴、保存してあるファイルと履歴、前の起動が残した作業のどれかが指すもの。
    AssetUnused,
    /// `asset_unused` が並べるファイルを、消さずに隔離する (アセットのフォルダの中の `quarantine-<日付>`)。`asset_restore` で戻せる。
    /// 隔離して 30 日たったものは、どこからも使われていないと確かめ直してから消す。
    /// 何が使われているかを言い切れなければ (ほかの aoto が開いている、読めない記録がある、など)、何も変えずに断る。
    AssetPurge {
        #[serde(flatten)]
        expected: Expected,
    },
    /// 隔離したファイルを、もとの場所に戻す。`folder` があれば、その隔離のフォルダのものだけ。
    AssetRestore {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        folder: Option<String>,
        #[serde(flatten)]
        expected: Expected,
    },
    /// プロジェクトが使う音声ファイルのうち、足りないものを、見つかったアセットのフォルダ `folder` から写す。
    /// 中身が同じものだけを写し、参照は変わらない (プロジェクトファイルの名前だけを変えた・写したときに、前のフォルダを指す)。
    AssetCollect {
        folder: PathBuf,
        #[serde(flatten)]
        expected: Expected,
    },
    /// サンプラーが鳴らしている音の、波形の絵を返す ([`View::sample_outline`])。何も変えない。読み込みのときに 1 度だけ
    /// 作ったものを返すので、長い音でも軽い。まだ読み込めていない・どのサンプラーも使っていない音なら、断る
    /// ([`View::samples`] が `ready` のものだけにある)。
    ///
    /// `part` があれば、その範囲だけを、決めた数の点で描いたもの (拡大した絵)。読み込んだときに作った表から求めるので、これも、
    /// 音の長さによらず軽い。
    SampleOutline {
        asset: AssetRef,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        part: Option<OutlinePart>,
    },
    /// クリップ 1 つの中身の全部 (ノートか音、エンベロープ、起動の設定) を返す ([`View::clip_detail`])。何も変えない。
    /// 画面に渡る表示には、クリップの要約だけが並ぶ ([`ProjectSummary`]) ので、画面は、開いたクリップの中身を、これで読む。
    ClipDetail { track: TrackRef, scene: ClipRef },
    /// 曲の時間の線 ([`aoto_core::Track::lines`]、[`aoto_core::Master::lines`]) 1 つの、点の全部を返す ([`View::line_detail`])。何も変えない。画面に渡る表示には、
    /// 先と点の数だけが並ぶので、画面は、開いた線の点を、これで読む。
    LineDetail {
        track: HostRef,
        target: EnvelopeTargetRef,
    },
    /// 仕事 `job` ([`View::started`]) の結果を返す。何も変えない。進んでいるあいだは、進み具合 ([`View::job`])。
    /// 終わっていれば、仕事を始めた依頼への答えと同じもの: 通ったなら、いまの状態に、その依頼の結果
    /// ([`View::left_behind`]・[`View::asset_report`]・中身まで確かめた [`View::assets`]) が載る。
    /// 通らなかったなら、その断りがそのまま返る (やめたなら [`Failure::Cancelled`])。
    /// 覚えているのは最近のものだけで、知らない名前には [`Failure::NoSuchJob`] と答える。
    JobStatus { job: JobId },
    /// 進んでいる仕事をやめる。`job` があれば、その仕事のときだけ。この依頼が通ったあとは、その仕事がプロジェクトや
    /// 保存先を変えることはない。書きかけは、そのあとすぐに片付く。やめる仕事がなければ、断る ([`Failure::NoSuchJob`])。
    JobCancel {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        job: Option<JobId>,
    },
    /// 音声の状態を返す (いまのデバイス・レート・バッファ・チャンネル数・左右を出している組、動いているか、最近起きたこと)。何も変えない。
    AudioStatus,
    /// 出力デバイスの一覧と、それぞれで選べるレート・バッファを返す。何も変えない。
    AudioDevices,
    /// トラックとマスターの、いま出ている音の大きさを返す ([`Meters`])。何も変えない: 読んでもピークは消えず、
    /// 通し番号も進まず、画面にも知らせない。何度・何人が読んでもよい。
    Meters,
    /// マスターの、全体の大きさとピーク ([`LiveLoudness::integrated_lufs`] と [`LiveLoudness::true_peak_db`]) を、ここから測り直す。
    /// 音も、直近の大きさも、文書も変えない。鳴っていなくても、いつでも通る。
    MeterReset,
    /// 音声の設定 (デバイス・サンプルレート・バッファ・出力チャンネルの組) を変える。書いた項目だけが変わる。
    /// 変えたあとの組み合わせをデバイスが受け付けなければ、何も変えずに断る (動いていた流れは、動いたまま)。
    /// アプリの設定で、プロジェクトにも Undo の履歴にも入らない。
    ///
    /// 文書の外の設定なので、文書の前提は付けられない: 何か書いてあれば (`refused`)、断る
    /// ([`AudioRefusalReason::Precondition`]。読み飛ばさない)。
    AudioSet {
        #[serde(flatten)]
        change: AudioChange,
        #[serde(flatten)]
        #[cfg_attr(feature = "ts", ts(skip))]
        refused: Expected,
    },
    /// 音声の流れを、いまの設定で開き直す。前提は、`audio_set` と同じ (書いてあれば、断る)。
    AudioRestart {
        #[serde(flatten)]
        #[cfg_attr(feature = "ts", ts(skip))]
        refused: Expected,
    },
    /// MIDI の入力の状態を返す (つながっている入力、使っているか、届いたメッセージの数)。何も変えない。
    MidiStatus,
    /// 使う MIDI の入力を選ぶ。アプリの設定で、プロジェクトにも Undo の履歴にも入らない。前提は、`audio_set` と同じ。
    MidiSet {
        inputs: MidiInputs,
        #[serde(flatten)]
        #[cfg_attr(feature = "ts", ts(skip))]
        refused: Expected,
    },
    /// MIDI のバイト列を、入力の機器から届いたのと同じ道で流す (`90 3C 64` を並べた数)。録音の対象にしたトラックが、
    /// **実際に音を出す**。文書も設定も変えない。1 つでも読めないところがあれば、何も流さずに断る。前提は、`audio_set` と同じ。
    MidiSend {
        bytes: Vec<u8>,
        #[serde(flatten)]
        #[cfg_attr(feature = "ts", ts(skip))]
        refused: Expected,
    },
    /// 次に動いたつまみ・パッドを、`target` に割り当てる (`mapping_add` として実行される)。`null` なら、待つのをやめる。
    /// 待っていることは [`MidiStatus::learning`] に出る。文書は、割り当てが足されるときに変わる。`only` があれば、その番号
    /// ([`MidiStatus::learns`]) の待ちが続いているときだけで、違えば何も変えない (待ちはもう終わっている)。
    MidiLearn {
        target: Option<MapTargetRef>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        only: Option<u32>,
        #[serde(flatten)]
        expected: Expected,
    },
    /// 入力の音を、いまの文書で聞き始める (true)・やめる (false)。答えの `audio.status.monitoring` に、どうなったかが出る。
    ///
    /// 聞くのは、`track_set_monitor` で選んであるトラックだけ。**選んであるだけでは、マイクは開かない**: 聞き始めるのは、この依頼だけで、
    /// アプリを終えるか、別の文書を開くと終わる。ファイルにも設定にも残らない (人からもらった曲を開いて、マイクの音が出ることはない)。
    ///
    /// 聞き始めるときは、文書 (`expected_document`) と、見ていた番号 `turn` ([`Monitoring::turn`]) が要る。違っていれば断る
    /// (`stale_listen`): 遅れて届いた・送り直された依頼が、やめたあとや入力を失ったあとに、また聞き始めることはない。やめるときは要らない。
    MonitorListen {
        listening: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        turn: Option<u32>,
        #[serde(flatten)]
        expected: Expected,
    },
    /// 入力の録音を始める ([`View::recording`])。**マイクを開くのは、この依頼と、`monitor_listen` だけ** (macOS は、初めてのとき、使ってよいかを尋ねる)。
    /// 録った音は `slot` にクリップとして入る: 録音待ちにしたオーディオトラックの、空のスロット。
    ///
    /// 曲は動かさない。止まっていれば、動き出したフレームから録る。動いていれば、起動と同じ境界から。パンチが入っていれば、その窓だけ。
    /// 録り終えると、取り込みと同じ仕事になる: アセットとクリップが 1 つの編集で入り、Undo 1 回で両方が戻る (音は置き場に残る)。
    /// そのときスロットが空でなければ・トラックがなければ・別の文書になっていれば、**何も入れず、テイクを置き場に残す** ([`TakeFate::Kept`])。
    RecordStart {
        slot: SlotRef,
        #[serde(flatten)]
        expected: Expected,
    },
    /// 録音を終える。次の起動の境界 (まだ始まっていなければ、すぐ) で終わり、クリップになる。答えたときには、まだ終わっていない。
    /// 録音していなければ、断る。`take` を書けば、終えるのは、そのテイクの録音だけ: それがもう終わっていて、別の録音が進んで
    /// いるなら、断る (遅れて届いた依頼が、頼んだ人の見ていない録音を切らない)。
    RecordStop {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        take: Option<String>,
        #[serde(flatten)]
        expected: Expected,
    },
    /// 演奏を曲に録り始める ([`View::song_recording`])。起動・停止・フォローアクションで替わっていくものを、鳴ったとおりに曲の配置にする。
    ///
    /// 曲は動かさない。止まっていれば、動き出したフレームから録る。動いていれば、いまから。いま起動してあるものは、途中から入る。
    /// 曲を鳴らし続けたトラックには、触らない。入力の録音とは、同時にできない。
    SongRecordStart {
        #[serde(flatten)]
        expected: Expected,
    },
    /// 演奏を録るのを、いま終えて、曲に並べる。1 つの編集で、Undo 1 回で戻る。結果は、この答えの [`View::song_recorded`] にある。
    /// 演奏した範囲にあった配置は切られる。止めていたところは空く。ループしていたら、最後の周が残る。トラックは、起動したもののまま。
    ///
    /// `turn` があれば、終えるのはその演奏だけ ([`SongRecording::turn`]): もう終わって、別の演奏を録っていたら断る。
    ///
    /// 曲を止める・位置を動かす・出力のデバイスがいなくなると、頼まなくても、そこで終わって並ぶ。録り始めてから並ぶまでは、保存していない
    /// 変更がある ([`View::dirty`]): 別の文書にすると、ほかの変更と一緒に捨て、アプリを終えるのは、`discard` を付けなければ断る。
    SongRecordStop {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        turn: Option<u32>,
        #[serde(flatten)]
        expected: Expected,
    },
    /// 録っている演奏を捨てる。曲は変わらない。`turn` は [`Request::SongRecordStop`] と同じ。
    SongRecordCancel {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        turn: Option<u32>,
        #[serde(flatten)]
        expected: Expected,
    },
    /// 録音 `take` のいまを返す。何も変えない。進んでいるあいだは [`View::recording`] に、終わっていれば [`View::take`] に、
    /// **その録音の**結果が載る (あとで別の録音が始まっても、終わっても)。覚えているのは最近のものだけで、知らない名前には
    /// [`Failure::NoSuchTake`] と答える。
    TakeStatus { take: String },
    /// 置き場にあるテイクを並べる ([`View::takes`])。記録をすべて読むので、仕事になる ([`Request::AssetVerify`] と同じ)。
    /// 何も変えない。
    TakeList,
    /// テイクを、空いているオーディオトラックのスロットにクリップとして入れる。仕事になる。録音が終わったときと同じ道で、
    /// 途中で落ちたテイク・スロットが埋まっていたテイク・取り消したテイクも入れられる。
    TakeRecover {
        take: String,
        slot: SlotRef,
        #[serde(flatten)]
        expected: Expected,
    },
    /// テイクを捨てる。**音がディスクから消え、戻せない** (プロジェクトに入ったクリップの音は、別に写してあるので残る)。
    TakeDiscard {
        take: String,
        #[serde(flatten)]
        expected: Expected,
    },
    /// チェーン `track` (マスターも) を、プリセット `name` として利用者のライブラリに保存する。`device` があれば、そのデバイス 1 つだけ。`rack` があれば、
    /// そのラック 1 つだけ: チェーン・デバイス・マクロと、中を動かす LFO。`device` と `rack` は、一緒には書けない。
    /// プロジェクトは変わらない。サンプラーの音も、ライブラリに写す。コンプレッサーの鍵 (ほかのトラック) は入らない
    /// ([`PresetDone::Saved`])。同じ名前があれば断る。
    ///
    /// 置き換えるなら、**置き換えるもののしるし** ([`PresetEntry::seen`]) を `overwrite` に書く。いまもそれがあるときだけ、置き換える。
    /// 「何があっても置き換える」という頼み方はない。読めないものは、置き換えない (しるしもない)。
    PresetSave {
        name: String,
        track: HostRef,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        device: Option<DeviceRef>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        rack: Option<RackRef>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        overwrite: Option<PresetSeen>,
        #[serde(flatten)]
        expected: Expected,
    },
    /// ライブラリのプリセットと、aoto に入っているプリセットを並べる ([`View::presets`])。読めないもの・新しい aoto のものも、
    /// そういうものとして並ぶ。何も変えない。
    PresetList,
    /// プリセット `name` を、チェーン `track` に当てる。Undo 1 回で、ID まで元に戻る。
    ///
    /// - チェーンのプリセットは、チェーンを置き換える。音源のあるものは音源のあるトラックに、ないものは音源のないチェーン
    ///   (オーディオトラック・リターン・グループ・マスター) にだけ当てられる。
    /// - デバイスのプリセットは、`position` に挿す (省くと、そのデバイスを置ける部分の末尾)。`replaces` があれば、そのデバイスと入れ替える
    ///   (ラックの中のものなら、同じチェーンの同じ場所に入る)。`chain` があれば、そのラックのチェーンに挿す (`position` を省くと、末尾)。
    /// - ラックのプリセットは、いつも 1 つのラックとして `position` に入る (省くと、チェーンの末尾)。`replaces_rack` があれば、そのラックと
    ///   入れ替える。デバイスとは入れ替えられず、ほかのラックの中にも入らない。
    /// - 音源は、入れ替えずに設定だけを変える (ID も、割り当ても残る)。ほかのデバイスは新しい ID になり、抜けたデバイスへの
    ///   MIDI の割り当ては、`device_remove` と同じく一緒に外れる。
    PresetLoad {
        name: String,
        track: HostRef,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        position: Option<usize>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        replaces: Option<DeviceRef>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        replaces_rack: Option<RackRef>,
        #[serde(
            default,
            skip_serializing_if = "Option::is_none",
            deserialize_with = "ChainPlace::given"
        )]
        #[cfg_attr(feature = "ts", ts(optional))]
        chain: Option<ChainPlace>,
        #[serde(flatten)]
        expected: Expected,
    },
    /// プリセット `from` の名前を `to` に変える。`to` がもうあれば断る。`seen` は、並べたときのしるし ([`PresetEntry::seen`]):
    /// `from` がもうそれでなければ、断る。
    PresetRename {
        from: String,
        seen: PresetSeen,
        to: String,
        #[serde(flatten)]
        expected: Expected,
    },
    /// プリセットを消す。**戻せない**。名前は、大文字と小文字まで同じでなければ断る。サンプラーの音は、消さずに残す。
    /// `seen` は、並べたときのしるし ([`PresetEntry::seen`]): `name` がもうそれでなければ、断る。
    PresetDelete {
        name: String,
        seen: PresetSeen,
        #[serde(flatten)]
        expected: Expected,
    },
    /// ライブラリのフォルダを選ぶ (`null` なら既定に戻す)。アプリと CLI が同じ設定を読む。前のフォルダの中身は、動かさない。
    LibrarySet {
        folder: Option<PathBuf>,
        #[serde(flatten)]
        expected: Expected,
    },
    /// 音を探すフォルダと、索引の状態を並べる ([`View::sounds`])。フォルダは見ない (最後に調べたときのことを言う)。何も変えない。
    /// [`Request::SoundSearch`] と同じ列で進む。
    SoundFolders,
    /// 音を探すフォルダを足す。フォルダの中は読むだけで、何も変えない。足しただけでは、調べない (`sound_scan`)。
    /// もうあるもの・ほかのフォルダと入れ子になるものは断る。
    SoundFolderAdd {
        path: PathBuf,
        #[serde(flatten)]
        expected: Expected,
    },
    /// 音を探すフォルダから外す。フォルダの中のものには触らない。
    SoundFolderRemove {
        path: PathBuf,
        #[serde(flatten)]
        expected: Expected,
    },
    /// 音のフォルダをすべて調べて、索引を作り直す。前と見た目の同じファイルは、開かない。
    ///
    /// 長くかかりうるので、起動中のアプリでは、ほかの仕事と並んで進む、それ専用の仕事になる ([`View::scan`])。1 度に 1 つ。
    /// やめた・失敗したときは、前の索引が残る。文書にも音声ファイルにも触らないので、文書が替わっても続く。
    SoundScan {
        #[serde(flatten)]
        expected: Expected,
    },
    /// 索引から音を探す ([`SoundReport::page`])。フォルダは見ないので、答えないディスクがあっても止まらない。何も変えない。
    ///
    /// 続きは、前のページの [`SoundPage::next`] を `after` に書いて、同じ探し方で頼む。そのあいだに索引・フォルダ・探し方の
    /// どれかが変わっていたら断る ([`Failure::Stale`])。飛ばしたりくり返したりしたページは、返さない。
    ///
    /// 起動中のアプリでは、ほかのどの仕事とも並んで進む仕事になり、頼まれた順に、どれにも答える。いらなくなったら、名前を書いてやめる
    /// ([`Request::JobCancel`])。並びすぎたら断る ([`Failure::JobRunning`])。
    SoundSearch {
        #[serde(flatten)]
        query: SoundQuery,
        /// 1 ページの数。省くと 100。
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        limit: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        after: Option<SoundCursor>,
    },
    /// 見つけた音の、波形の絵を返す ([`SoundReport::outline`])。プロジェクトの音の [`Request::SampleOutline`] と、同じ作り方。
    /// 取り込まなくてよく、音のファイルは読むだけ。`path` と `seen` は、`sound_search` の答えのもの: いまもそのファイルのときだけ見せる。
    ///
    /// 初めての音は終わりまで読むので、ほかのどの仕事とも並んで進む仕事になる ([`View::read`])。1 度作ったものは、アプリの場所に控える。
    ///
    /// 答えるのは、いつも最後の頼み: 新しいものが来たら、前のものはすぐに [`Failure::Replaced`] で終わる。ディスクが答えなければ、
    /// 待たせずに [`Failure::NotAnswering`] で終わる。
    SoundOutline { path: PathBuf, seen: SoundSeen },
    /// 音を WAV に書き出す。書くのは、頼まれたときのプロジェクトの音: 書いているあいだに編集しても、変わらない。文書は変わらない。
    ///
    /// ほかのどの仕事とも、再生とも並んで進む仕事になる ([`View::export`])。結果は [`View::exported`]。1 度に 1 つで、前のものが
    /// 進んでいれば断る ([`Failure::JobRunning`])。やめるときは、名前を書く ([`Request::JobCancel`])。
    ///
    /// 隣に書いてから置き換えるので、やめても、失敗しても、前のファイルはそのまま残る。
    Export { order: ExportOrder },
    /// トラックの音を、デバイスチェーンを出たところ (ストリップの前) で書き出し、アセットにして、新しいオーディオトラックで鳴らす。
    ///
    /// 新しいトラックは、もとのストリップ・行き先・センドと、それを動かす線と LFO を写す。もとのトラックは、ミュートして残すか、消す
    /// ([`BounceOrder::replace`])。どれも 1 つの編集で、Undo 1 回で戻る (書いたファイルは残る)。
    ///
    /// 音声ファイルの仕事になる ([`View::job`])。鳴らすのは、頼まれたときのプロジェクト。結果は [`View::bounced`]。
    Bounce {
        order: BounceOrder,
        #[serde(flatten)]
        expected: Expected,
    },
    /// オーディオクリップの音を切れ目で分け、ドラムのパッドと、もとと同じに鳴らすノートにする。
    ///
    /// いちばん後ろにドラムのトラックを足し、同じシーンに、同じ長さのクリップを置く。どのパッドも、同じアセットの違う区間を鳴らす
    /// (ファイルは作らない)。もとのクリップは残る。どれも 1 つの編集で、Undo 1 回で戻る。結果は [`View::sliced`]。
    /// [`SliceOrder::dry_run`] なら、切れ目を答えるだけ。
    ClipSlice {
        order: SliceOrder,
        #[serde(flatten)]
        expected: Expected,
    },
    /// ドラムのパッドを、起動中のアプリの出力で 1 度鳴らす。**スピーカーから音が出る**。文書は変わらず、クリップにも、録っているノートにも
    /// 入らない。
    ///
    /// 名指したパッドが、トラックの加工と音量を通って鳴る: 録音の対象でなくても、曲が止まっていてもよく、ノートのデバイスは通らない。ほかの
    /// 打音と同じに、同じパッドとグループの音を止める。`pad_mode` が押さえているあいだだけのパッドは、250 ms で離す。
    ///
    /// 鳴らないパッド (ミュート、音がない、読み込めていない、音源がドラムでない) は [`AudioRefusalReason::PadSilent`]、出力が動いていないとき
    /// は [`AudioRefusalReason::NotPlaying`] で断る。トラックの音量やミュートは、曲を聞くときと同じに効く。
    PadPlay {
        track: TrackRef,
        pad: PadRef,
        /// 強さ (1 から 127)。
        #[serde(default = "PadPlayDefaults::velocity")]
        velocity: u8,
        #[serde(flatten)]
        expected: Expected,
    },
    /// オーディオクリップの音の、フレーム `start` から `end` の手前までを、起動中のアプリの出力で鳴らす (切る前のスライスを聞く)。
    /// **スピーカーから音が出る**。[`Request::SoundPlay`] と同じ試し聞きで、鳴らし方も、断り方も、`over` も、
    /// 止めるのも ([`Request::SoundStop`]) 同じ。鳴るのは、いつも最後の頼みだけ。
    ///
    /// 聞こえるのは、音声ファイルのままの音: もとの高さと速さで、クリップの音量・高さ・ワープも、トラックの加工も通らない。
    /// 音を読み込んでいなくても鳴る (ファイルから、そこだけを読む)。
    ClipHear {
        track: TrackRef,
        scene: SceneRef,
        #[cfg_attr(feature = "ts", ts(type = "number"))]
        start: u64,
        #[cfg_attr(feature = "ts", ts(type = "number"))]
        end: u64,
        #[serde(default)]
        over: bool,
        #[serde(flatten)]
        expected: Expected,
    },
    /// 取り込んでいない音を、起動中のアプリの出力で鳴らす (試し聞き)。**スピーカーから音が出る**。答えは待たせずに返り、どうなったかは
    /// [`AudioStatus::preview`] に出る。音のファイルは読むだけで、文書も、書き出しも、録音も、マスターのメーターも変わらない。
    ///
    /// `seen` は `sound_search` の答えのもの: 書けば、いまもそのファイルのときだけ鳴らす。鳴るのは、いつも最後の頼みだけ。
    /// 大きさ ([`PreviewSettings::level_db`]) を掛けても 0 dBFS を超えるところがあれば、その手前で止める
    /// ([`PreviewState::TooLoud`])。`over` なら、止めずに、そのままの大きさで鳴らす。
    ///
    /// 出力が動いていないとき ([`AudioRefusalReason::NotPlaying`])、録音しているとき ([`AudioRefusalReason::Recording`])、
    /// 前の音のディスクがまだ答えないとき ([`AudioRefusalReason::SoundNotAnswering`]) は断る。
    SoundPlay {
        path: PathBuf,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        seen: Option<SoundSeen>,
        #[serde(default)]
        over: bool,
    },
    /// 試し聞きを止める。鳴っていなくても、いつでも通る。
    SoundStop,
    /// 試し聞きの設定 ([`PreviewSettings`]) を変える。鳴っている音にも、すぐに効く。
    SoundPlaySet {
        #[serde(flatten)]
        change: PreviewChange,
    },
}

/// 依頼が前提にする、文書とその revision。どちらも、見たもの (`show` や前の応答の `document` / `revision`) を
/// そのまま添える。添えたものがいまと違えば、依頼は何も変えずに断られる ([`Failure::Stale`])。
///
/// revision だけでは足りない: 文書 A の revision 0 を見たあとに「新規」が挟まると、別の文書 B も revision 0 から始まる。
/// 文書も添えれば、見ていない文書に編集を当てることも、見ていない文書を「新規」「開く」で捨てることもない。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Expected {
    /// この文書のときだけ。JSON では `expected_document`。
    #[serde(
        default,
        rename = "expected_document",
        skip_serializing_if = "Option::is_none"
    )]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub document: Option<DocumentId>,
    /// プロジェクトがこの revision のときだけ。JSON では `expected_revision`。
    #[serde(
        default,
        rename = "expected_revision",
        skip_serializing_if = "Option::is_none"
    )]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub revision: Option<Revision>,
}

impl Expected {
    /// 前提なし。
    pub const NOTHING: Self = Self {
        document: None,
        revision: None,
    };

    /// revision だけを前提にする。
    #[must_use]
    pub fn revision(revision: Revision) -> Self {
        Self {
            document: None,
            revision: Some(revision),
        }
    }

    /// 文書と revision の両方を前提にする (見た表示の `document` と `revision`)。
    #[must_use]
    pub fn seen(document: DocumentId, revision: Revision) -> Self {
        Self {
            document: Some(document),
            revision: Some(revision),
        }
    }
}

/// [`Request`] が何を変えるか。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RequestClass {
    /// 読むだけ。何も変えない。
    Read,
    /// プロジェクトも再生も変えないが、長くかかる。起動中のアプリでは仕事になる
    /// (1 つしか動かないので、読むだけの依頼と違って `id` が要り、知らないうちに 2 度は始まらない)。
    ///
    /// 繰り返してよいという意味ではない: 音の書き出し ([`Request::Export`]) もここに入り、書き出す先のファイルを置き換える。
    Check,
    /// プロジェクト (編集) か再生の状態を変える [`Command`]。
    Command(CommandClass),
    /// 文書そのものの操作 (新規・開く・保存、前の起動の作業を取り戻す・捨てる) と、アプリを終えること。
    /// プロジェクトファイルに対しては実行できず、起動中のアプリが要る。
    Document,
    /// アプリの設定 (音声デバイス、MIDI の入力) と、弾いた音 (`midi_send`)。プロジェクトにも Undo の履歴にも入らず、プロジェクトの revision を進めない。
    /// プロジェクトファイルに対しては実行できず、起動中のアプリが要る。
    Settings,
    /// 利用者のライブラリ (プロジェクトの外) だけを変える。プロジェクトの revision を進めず、アプリがなくても実行できる。
    Library,
}

impl Request {
    /// 音声の設定を変える依頼 (前提なし)。
    #[must_use]
    pub const fn audio_set(change: AudioChange) -> Self {
        Self::AudioSet {
            change,
            refused: Expected::NOTHING,
        }
    }

    /// 音声の流れを開き直す依頼 (前提なし)。
    #[must_use]
    pub const fn audio_restart() -> Self {
        Self::AudioRestart {
            refused: Expected::NOTHING,
        }
    }

    /// 使う MIDI の入力を選ぶ依頼 (前提なし)。
    #[must_use]
    pub const fn midi_set(inputs: MidiInputs) -> Self {
        Self::MidiSet {
            inputs,
            refused: Expected::NOTHING,
        }
    }

    /// MIDI のバイト列を流す依頼 (前提なし)。
    #[must_use]
    pub const fn midi_send(bytes: Vec<u8>) -> Self {
        Self::MidiSend {
            bytes,
            refused: Expected::NOTHING,
        }
    }

    /// 次に動いたつまみ・パッドを割り当てる依頼 (前提なし)。
    #[must_use]
    pub const fn midi_learn(target: Option<MapTargetRef>) -> Self {
        Self::MidiLearn {
            target,
            only: None,
            expected: Expected::NOTHING,
        }
    }

    /// 前提のないコマンドの依頼。
    #[must_use]
    pub const fn dispatch(command: Command) -> Self {
        Self::Dispatch {
            command,
            expected: Expected::NOTHING,
            gesture: None,
        }
    }

    /// この依頼の分類。
    #[must_use]
    #[deny(
        clippy::wildcard_enum_match_arm,
        clippy::match_wildcard_for_single_variants,
        reason = "variant を足したら、ここで分類を選ぶ (「それ以外」の腕を書かない)"
    )]
    pub fn class(&self) -> RequestClass {
        match self {
            // 音声の状態と一覧も、読むだけ (起動中のアプリが要る)。
            Self::ClipSlice { order, .. } if order.dry_run => RequestClass::Read,
            Self::Show
            | Self::JobStatus { .. }
            | Self::SampleOutline { .. }
            | Self::ClipDetail { .. }
            | Self::LineDetail { .. }
            | Self::AudioStatus
            | Self::AudioDevices
            | Self::Meters
            | Self::TakeStatus { .. }
            | Self::MidiStatus => RequestClass::Read,
            Self::AssetVerify
            | Self::MidiRead { .. }
            | Self::MidiExport { .. }
            | Self::AssetUnused
            | Self::TakeList
            | Self::PresetList
            | Self::SoundFolders
            | Self::SoundSearch { .. }
            | Self::SoundOutline { .. }
            | Self::Export { .. } => RequestClass::Check,
            Self::PresetSave { .. }
            | Self::PresetRename { .. }
            | Self::PresetDelete { .. }
            | Self::LibrarySet { .. }
            | Self::SoundFolderAdd { .. }
            | Self::SoundFolderRemove { .. }
            | Self::SoundScan { .. } => RequestClass::Library,
            Self::AudioSet { .. }
            | Self::AudioRestart { .. }
            | Self::MidiSet { .. }
            | Self::MidiSend { .. }
            | Self::MidiLearn { .. }
            | Self::PadPlay { .. }
            | Self::ClipHear { .. }
            | Self::MonitorListen { .. }
            | Self::SoundPlay { .. }
            | Self::SoundStop
            | Self::MeterReset
            | Self::SoundPlaySet { .. } => RequestClass::Settings,
            Self::Dispatch { command, .. } => RequestClass::Command(command.class()),
            Self::Touch { commands, .. } if commands.is_empty() => {
                RequestClass::Command(CommandClass::Runtime)
            }
            // バッチに入るのは編集だけ (ほかのコマンドが入っていれば、実行のときに断られる)。
            // 取り込みと、戻す・替えると、プリセットを当てるのは、ファイルを写してから変える編集。
            Self::Batch { .. }
            | Self::Touch { .. }
            | Self::PresetLoad { .. }
            | Self::AssetImport { .. }
            | Self::AssetsImport { .. }
            | Self::MidiImport { .. }
            | Self::Bounce { .. }
            | Self::ClipSlice { .. }
            | Self::AssetLocate { .. }
            | Self::AssetCollect { .. } => RequestClass::Command(CommandClass::Edit),
            Self::New { .. }
            | Self::Open { .. }
            | Self::Save { .. }
            | Self::Recover { .. }
            | Self::RecoveryDiscard { .. }
            | Self::AssetPurge { .. }
            | Self::AssetRestore { .. }
            | Self::JobCancel { .. }
            | Self::RecordStart { .. }
            | Self::RecordStop { .. }
            | Self::SongRecordStart { .. }
            | Self::SongRecordStop { .. }
            | Self::SongRecordCancel { .. }
            | Self::TakeRecover { .. }
            | Self::TakeDiscard { .. }
            | Self::Quit { .. } => RequestClass::Document,
        }
    }
}

/// 接続の最初に交わす 1 行。クライアントが先に [`Greeting::Hello`] を送り、サーバーが同じ形で答える。
/// 版が合わないときのサーバーの答えは [`Greeting::Error`] ([`Failure::ProtocolMismatch`])。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, rename = "WireGreeting"))]
#[serde(rename_all = "snake_case")]
pub enum Greeting {
    Hello(Hello),
    Error(Failure),
}

/// 自分が話す版。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, rename = "WireHello"))]
pub struct Hello {
    /// [`PROTOCOL_VERSION`]。
    pub protocol: u32,
    /// [`PROTOCOL_MADE`]。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(type = "number", optional))]
    pub made: Option<u64>,
    /// この待ち受けの名前。サーバーだけが名乗る (待ち受けを始めるたびに変わる)。覚えている `id` は、同じ名前のあいだだけ通じる。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub instance: Option<InstanceId>,
}

impl Hello {
    /// このビルドの名乗り。`instance` は、サーバーだけが持つ。
    #[must_use]
    pub const fn ours(instance: Option<InstanceId>) -> Self {
        Self {
            protocol: PROTOCOL_VERSION,
            made: PROTOCOL_MADE,
            instance,
        }
    }
}

/// 依頼 1 つを包む封筒。依頼そのもの ([`Request`]) の外側に、送り直しを見分けるための `id` を持つ。
///
/// 何かを変える依頼 ([`Request::class`] が [`RequestClass::Read`] でないもの) には `id` が要る
/// (なければ、実行せずに [`Failure::BadRequest`])。読むだけの依頼には要らない。
///
/// 封筒に書けるのは、ここにある項目だけ。知らない項目 (封筒の階層に書いてしまった `expected_revision` など) があれば、
/// 黙って無視せずに、実行せずに断る。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, rename = "WireEnvelope"))]
#[serde(deny_unknown_fields)]
pub struct Envelope {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub id: Option<RequestId>,
    /// 送り直しの印。応答を受け取り損ねた依頼を、同じ `id` でもう 1 度尋ねるときに `true` にする。
    /// サーバーは、印の付いた依頼を決して実行しない: 覚えていれば前の応答を返し、覚えていなければ
    /// [`Failure::OutcomeUnknown`] と答える。
    #[serde(default, skip_serializing_if = "is_false")]
    #[cfg_attr(feature = "ts", ts(as = "Option<bool>", optional))]
    pub retry: bool,
    pub request: Request,
}

#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde の skip_serializing_if が渡すのは参照"
)]
fn is_false(flag: &bool) -> bool {
    !*flag
}

#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde の skip_serializing_if が渡すのは参照"
)]
fn is_zero(count: &u64) -> bool {
    *count == 0
}

impl Envelope {
    /// `request` を包む。何かを変える依頼には、新しい `id` を付ける。
    #[must_use]
    pub fn new(request: Request) -> Self {
        let id = (request.class() != RequestClass::Read).then(RequestId::fresh);
        Self {
            id,
            retry: false,
            request,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, rename = "WireResponse"))]
#[serde(rename_all = "snake_case")]
pub enum Response {
    /// (箱に入れてあるのは、断りの応答を大きくしないため。JSON の形には関わらない。)
    Ok(Box<Answer>),
    Error(Failure),
}

impl Response {
    /// 通ったリクエストへの応答。
    #[must_use]
    pub fn ok(answer: Answer) -> Self {
        Self::Ok(Box::new(answer))
    }
}

/// 通ったリクエストへの答え。JSON では、[`ProjectView`] の項目と同じ階層に、ほかの項目が並ぶ。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, rename = "WireAnswer"))]
pub struct Answer {
    /// プロジェクトと、その revision、再生の状態。
    #[serde(flatten)]
    pub view: ProjectView,
    /// アプリが開いているファイル。まだ保存していなければ null。
    /// CLI は、書き出し先がこのファイルでないことを確かめるのに使う (`aoto --live render`)。
    #[cfg_attr(feature = "ts", ts(type = "string | null"))]
    pub path: Option<PathBuf>,
    /// 保存していない変更があるか ([`View::dirty`])。
    pub dirty: bool,
    /// どの文書か ([`View::document`])。
    pub document: DocumentId,
    /// アプリの状態の通し番号 ([`View::sequence`])。
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub sequence: u64,
    /// 再生位置 ([`View::playhead`])。
    pub playhead: Playhead,
    /// コンプレッサーとリミッターが、いま下げている量 ([`View::reductions`])。1 つもなければ、項目ごと出ない。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<Reduction>>", optional))]
    pub reductions: Vec<Reduction>,
    /// 文書のいちばん新しい編集が、頼まれたことのほかに起こしたこと (外れたもの、置いてきたもの、もとに残ったもの)。次の編集で消える。
    #[serde(flatten)]
    pub aftermath: Aftermath,
    /// 前の起動が残した、保存していない作業 ([`View::recovery`])。なければ、項目ごと出ない。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<Recoverable>>", optional))]
    pub recovery: Vec<Recoverable>,
    /// 前の起動が残した作業の、記録の大きさの合計 ([`View::recovery_bytes`])。
    #[serde(default, skip_serializing_if = "is_zero")]
    #[cfg_attr(feature = "ts", ts(type = "number", optional))]
    pub recovery_bytes: u64,
    /// 保存していない編集が、いま守られているか ([`View::protection`])。
    pub protection: Protection,
    /// いまの文書が、前の起動の作業を取り戻したものなら、その結果 ([`View::recovered`])。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub recovered: Option<RecoveredWork>,
    /// 音声の依頼 (`audio_*`) への答え。ほかの依頼への答えには無い。
    /// (箱に入れてあるのは、ほかの応答を大きくしないため。JSON の形には関わらない。)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub audio: Option<Box<AudioReport>>,
    /// 進んでいる仕事 ([`View::job`])。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub job: Option<Box<Job>>,
    /// この依頼が始めた仕事 ([`View::started`])。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub started: Option<JobId>,
    /// 音声ファイルのこと。(箱に入れてあるのは、`audio` と同じ理由。)
    #[serde(flatten)]
    pub files: Box<AssetAnswer>,
}

/// 応答と CLI の出力のうち、音声ファイルのこと。
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct AssetAnswer {
    /// 使っている音声ファイルの状態。`project` の `assets` と同じ順: `state` が `ok` / `missing` / `changed` / `unreadable`。
    /// いつも、いま見たもの: あるかと長さだけ (`checked` が `length`)。中身まで読んだ結果 (`asset-verify`) は
    /// `asset_report` の `verified`。なければ、項目ごと出ない。
    #[serde(default, rename = "asset_files", skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<AssetState>>", optional))]
    pub assets: Vec<AssetState>,
    /// 音声ファイルを使っているとき: そのフォルダ。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub asset_folder: Option<String>,
    /// サンプラーが鳴らす音の、読み込みの状態 ([`View::samples`])。プロジェクトファイルに対する実行では、出ない。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<SampleState>>", optional))]
    pub samples: Vec<SampleState>,
    /// `sample-outline` の答え: 波形の絵 ([`SampleOutline`])。ほかの依頼への答えにはない。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub sample_outline: Option<Box<SampleOutline>>,
    /// `clip-detail` の答え: クリップ 1 つの中身。ほかの依頼への答えにはない。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub clip_detail: Option<Box<Clip>>,
    /// `line-detail` の答え: 曲の時間の線 1 つ。ほかの依頼への答えにはない。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub line_detail: Option<Box<LineDetail>>,
    /// 足りないファイルがあるとき: 探したフォルダと、戻し方。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub asset_help: Option<String>,
    /// この依頼 (保存・取り戻す・集める) が、行き先に写せなかった音声ファイル。もとのフォルダに、そのまま残っている。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub left_behind: Option<LeftBehind>,
    /// `asset-import` の結果 ([`View::imported`])。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub imported: Option<Imported>,
    /// `assets-import` の結果 ([`View::imported_together`])。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub imported_together: Option<Vec<Imported>>,
    /// `asset-verify` / `asset-unused` / `asset-purge` / `asset-restore` の結果。ほかの依頼への答えにはない。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub asset_report: Option<Box<AssetReport>>,
    /// 終わった仕事の結果なら、それがどの文書の、どの状態のものか ([`View::result_of`])。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub result_of: Option<Box<ResultOf>>,
    /// 進んでいる録音 ([`View::recording`])。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub recording: Option<Recording>,
    /// 曲に録っている演奏 ([`View::song_recording`])。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub song_recording: Option<SongRecording>,
    /// 最後に曲に録った演奏の結果 ([`View::song_recorded`])。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub song_recorded: Option<Box<SongRecorded>>,
    /// 最後に終わった録音の結果 ([`View::take`])。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub take: Option<Box<TakeResult>>,
    /// `take-list` の答え ([`View::takes`])。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub takes: Option<Box<TakeList>>,
    /// プリセットの依頼の答え ([`View::presets`])。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub presets: Option<Box<PresetReport>>,
    /// 音のフォルダの依頼の答え ([`View::sounds`])。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub sounds: Option<Box<SoundReport>>,
    /// 進んでいる、音のフォルダの仕事 ([`View::scan`])。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub scan: Option<Job>,
    /// 進んでいる、見つけた音を読む仕事 ([`View::read`])。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub read: Option<Job>,
    /// 進んでいる書き出し ([`View::export`])。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub export: Option<Job>,
    /// 終わった書き出しの結果 ([`View::exported`])。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub exported: Option<Box<ExportReport>>,
    /// 終わったバウンスの結果 ([`View::bounced`])。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub bounced: Option<Box<BounceReport>>,
    /// 切ったクリップの結果 ([`View::sliced`])。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub sliced: Option<Box<SliceReport>>,
    /// 読んだ MIDI ファイル ([`View::midi_listing`])。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub midi_listing: Option<Box<MidiListing>>,
    /// MIDI ファイルから置いたクリップ ([`View::midi_placed`])。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub midi_placed: Option<Box<MidiPlaced>>,
    /// 書いた MIDI ファイル ([`View::midi_written`])。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub midi_written: Option<Box<MidiWritten>>,
}

impl Answer {
    /// 終わった仕事の結果を、仕事にならない依頼への答えと同じ形にする。結果といまの文書が違うときだけ、
    /// `result_of` を残す (残りの項目は、結果のころの文書のものではない)。
    #[must_use]
    pub fn of_finished_job(mut self) -> Self {
        // 並んで進んでいるものは、残す。
        self.job.take_if(|job| job.state == JobState::Done);
        for beside in [
            &mut self.files.scan,
            &mut self.files.read,
            &mut self.files.export,
        ] {
            beside.take_if(|job| job.state == JobState::Done);
        }
        let now = ResultOf {
            document: self.document,
            path: self
                .path
                .as_ref()
                .map(|path| path.to_string_lossy().into_owned()),
            revision: self.view.revision,
        };
        self.files.result_of.take_if(|of| **of == now);
        self
    }
}

impl From<&View> for AssetAnswer {
    fn from(view: &View) -> Self {
        Self {
            assets: view.assets.clone(),
            asset_folder: view.asset_folder.clone(),
            samples: view.samples.clone(),
            sample_outline: view.sample_outline.clone(),
            clip_detail: view.clip_detail.clone(),
            line_detail: view.line_detail.clone(),
            asset_help: view.asset_help.clone(),
            left_behind: view.left_behind.clone(),
            imported: view.imported,
            imported_together: view.imported_together.clone(),
            asset_report: view.asset_report.clone(),
            result_of: view.result_of.clone(),
            recording: view.recording.clone(),
            song_recording: view.song_recording.clone(),
            song_recorded: view.song_recorded.clone(),
            take: view.take.clone(),
            takes: view.takes.clone(),
            presets: view.presets.clone(),
            sounds: view.sounds.clone(),
            scan: view.scan.clone(),
            read: view.read.clone(),
            export: view.export.clone(),
            exported: view.exported.clone(),
            bounced: view.bounced.clone(),
            sliced: view.sliced.clone(),
            midi_listing: view.midi_listing.clone(),
            midi_placed: view.midi_placed.clone(),
            midi_written: view.midi_written.clone(),
        }
    }
}

/// CLI が `show` とコマンドの結果として書き出すもの。プロジェクトと revision、再生の状態に、文書の名前が並ぶ。
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Shown {
    #[serde(flatten)]
    pub view: ProjectView,
    /// どの文書か。`--expected-document` に書ける。
    pub document: DocumentId,
    /// (--live) `path` と `dirty`。プロジェクトファイルでは、項目ごと出ない。
    #[serde(flatten)]
    pub open: Option<Open>,
    /// 起動中のアプリの、状態の通し番号 ([`View::sequence`])。プロジェクトファイルにはない。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sequence: Option<u64>,
    /// 再生位置: 拍、小節:拍:tick、動いているか。起動中のアプリでは、音声スレッドが書いた位置と、読んだ時刻 (`at_ms`)。
    /// プロジェクトファイルでは、いつも曲の頭で、止まっている (ファイルは再生の状態を持たない)。
    pub playhead: Playhead,
    /// (--live) コンプレッサーとリミッターが、いま下げている量 (`meters` の `reductions` と同じ)。なければ、項目ごと出ない。
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub reductions: Vec<Reduction>,
    /// 文書のいちばん新しい編集が、頼まれたことのほかに起こしたこと (外れたもの、置いてきたもの、もとに残ったもの)。次の編集で消える。
    #[serde(flatten)]
    pub aftermath: Aftermath,
    /// (--live) 前の起動が残した、保存していない作業。`aoto --live recover <journal>` で取り戻し、
    /// `aoto --live recovery-discard <journal>` で捨てる。なければ、項目ごと出ない。
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub recovery: Vec<Recoverable>,
    /// (--live) 前の起動が残した作業の、記録の大きさの合計 (バイト)。なければ、項目ごと出ない。
    #[serde(skip_serializing_if = "is_zero")]
    pub recovery_bytes: u64,
    /// (--live) 保存していない編集が、いま復旧用の記録に書き留められているか:
    /// `{"state":"protected"}`、`{"state":"degraded","reason":…}` (書き留められていない編集がある)、
    /// `{"state":"off","reason":…}` (このアプリは書き留めていない)。プロジェクトファイルにはない。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub protection: Option<Protection>,
    /// (--live) いまの文書が、前の起動の作業を取り戻したものなら、その結果。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub recovered: Option<RecoveredWork>,
    /// (--live) いま進んでいる仕事 (取り込みなど) と、その進み具合。なければ、項目ごと出ない。
    /// `aoto --live job-cancel` でやめる。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub job: Option<Job>,
    /// 音声ファイルのこと。
    #[serde(flatten)]
    pub files: AssetAnswer,
}

impl From<Answer> for Shown {
    /// 起動中のアプリの答えを、CLI が書き出す形に。
    fn from(answer: Answer) -> Self {
        Self {
            view: answer.view,
            document: answer.document,
            open: Some(Open {
                path: answer.path,
                dirty: answer.dirty,
            }),
            sequence: Some(answer.sequence),
            playhead: answer.playhead,
            reductions: answer.reductions,
            aftermath: answer.aftermath,
            recovery: answer.recovery,
            recovery_bytes: answer.recovery_bytes,
            protection: Some(answer.protection),
            recovered: answer.recovered,
            job: answer.job.map(|job| *job),
            files: *answer.files,
        }
    }
}

/// アプリが、文書をどのファイルとして開いているか。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Open {
    /// 開いているファイル。まだ保存していなければ null。
    pub path: Option<PathBuf>,
    /// 保存していない変更があるか。
    pub dirty: bool,
}

/// リクエストが通らなかった理由。`kind` で見分ける (`{"error":{"kind":"busy"}}`)。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, thiserror::Error)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, rename = "WireFailure"))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Failure {
    /// 1 行が長すぎる。サーバーは残りを読まずに接続を閉じる。
    #[error("the request line is longer than {limit} bytes")]
    LineTooLong { limit: usize },
    /// 行が `Request` の JSON として読めない。接続は続く。
    #[error("bad request: {message}")]
    BadRequest { message: String },
    /// 時間内に 1 行がそろわなかった。サーバーは接続を閉じる。
    #[error("no complete request line arrived in time")]
    Timeout,
    /// 同時に開ける接続の数か、受け取りかけの行に使えるメモリを超えた。サーバーは接続を閉じる。
    #[error("the app is busy with other connections; try again")]
    Busy,
    /// アプリがリクエストを断った (存在しないトラック、読めないファイルなど)。状態は変わっていない。
    #[error("{message}")]
    Rejected { message: String },
    /// 依頼が前提にした文書か revision ([`Expected`]) が、いまと違う。状態は変わっていない。
    #[error("{message}")]
    Stale { message: String },
    /// 保存していない変更があるので、アプリを終えなかった ([`Request::Quit`] に `discard` が付いていない)。
    /// 何も変わっていない。
    #[error("{message}")]
    Unsaved { message: String },
    /// アプリを終えると決めたあとに届いた ([`Request::Quit`] が通って、プロセスが終わるまでのあいだ)。
    /// 読むだけの依頼のほかは、もう 1 度の終了も含めて、どれも断る。何も変わっていない。
    #[error("{message}")]
    Quitting { message: String },
    /// ディスクのファイルが、アプリの信じていた中身と違う (ほかの誰かが、そのあいだに保存した。保存先にもうファイルがある。
    /// 取り戻そうとした記録が、いまのファイルのものではない)。状態もファイルも変わっていない。
    /// それでも進めるなら、`save` は `overwrite` に `found` (そのときディスクにあった版の指紋) を書いて、
    /// `recover` は `force` を付けて送り直す。`found` がないのは、ファイルがなかったときと、記録の競合。
    #[error("{message}")]
    Conflict {
        message: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        found: Option<FileIdentity>,
    },
    /// **依頼は実行された** (ファイルは置き換わった・記録は消えた・テイクは捨てた) が、そのことをディスクに書き出せなかったか、
    /// 片づけが途中で終わった。電源が切れると、元に戻るかもしれない。もう 1 度同じ依頼を送ると 2 度実行することになるので、
    /// 送り直さない (保存なら、もう 1 度保存すれば書き出しをやり直す。テイクを捨てるのは、もう 1 度頼めば片づけが続く)。アプリの状態は、ディスクにいまあるものと合っている。
    #[error("{message}")]
    NotDurable { message: String },
    /// ほかの aoto がそのファイルを書き換えている最中で、待つ時間を過ぎた。状態もファイルも変わっていない。
    #[error("{message}")]
    Locked { message: String },
    /// 別の仕事が進んでいるので、仕事になる依頼を始めなかった (1 度に 1 つ)。何も変わっていない。
    #[error("{message}")]
    JobRunning { message: String },
    /// 仕事をやめた (頼まれた、別のプロジェクトに替わった、別の場所に保存した、アプリを終える)。
    /// 参照も、書きかけも残っていない。
    #[error("{message}")]
    Cancelled { message: String },
    /// 見つけた音を読む仕事 (`sound_outline`) に、あとから来た頼みが代わった。音に悪いところはない。何も変わっていない。
    #[error("{message}")]
    Replaced { message: String },
    /// 見つけた音を読もうとしたが、ディスクが答えない。答えるまで、次の `sound_outline` も、すぐにこう断る。何も変わっていない。
    #[error("{message}")]
    NotAnswering { message: String },
    /// 索引で見つけた音が、もうその場所にない (動かした、消した、ディスクを外した)。何も変わっていない。`sound_scan` で調べ直す。
    #[error("{message}")]
    SoundGone { message: String },
    /// 索引で見つけた音の場所に、いまは別の中身のファイルがある。使っていない。`sound_scan` で調べ直す。
    #[error("{message}")]
    SoundChanged { message: String },
    /// 索引で見つけた音の中身が、この Mac にない (iCloud など)。aoto は取りに行かない。Finder で取ってきてから、調べ直す。
    #[error("{message}")]
    SoundNotDownloaded { message: String },
    /// 取り込みながら切り分ける音 ([`ImportTarget::Sliced`]) に、切るところがない: 打音が 1 つだけか、見つからない。何も変わっていない。
    #[error("{message}")]
    NothingToSlice { message: String },
    /// 取り込みながら切り分けると、ドラムのパッドの数の上限を超える。何も変わっていない。
    #[error("{message}")]
    TooManySlices { message: String },
    /// その名前の仕事を知らない (終わってから時間がたった、アプリが起動し直した)。やめる仕事がないときも。
    #[error("{message}")]
    NoSuchJob { message: String },
    /// 録音を頼まれたトラックが、録音の対象ではない。何も変わっていない。
    #[error("{message}")]
    NotArmed { message: String },
    /// もう録音している。先に終える (`record_stop`)。何も変わっていない。
    #[error("{message}")]
    AlreadyRecording { message: String },
    /// 終える録音がない。何も変わっていない。
    #[error("{message}")]
    NotRecording { message: String },
    /// そのテイクは、いま録っている・プロジェクトに入れている途中。何も変わっていない。
    #[error("{message}")]
    TakeInUse { message: String },
    /// その名前のテイクを知らない (捨てた、ほかのもので埋まって忘れた、アプリが起動し直した)。何も変わっていない。
    #[error("{message}")]
    NoSuchTake { message: String },
    /// 音声の依頼を断った (知らないデバイス、受け付けないレート、など。`reason` が種類)。何も変わっていない。
    #[error("{message}")]
    Audio {
        reason: AudioRefusalReason,
        message: String,
    },
    /// 版が合わない。`client` は、クライアントが名乗った版 (版を交わさずに依頼を送ってきたら null)。
    /// サーバーは、依頼を 1 つも読まずに接続を閉じる。
    /// `server_made` と `client_made` は、それぞれの形が最後に変わった日時 ([`PROTOCOL_MADE`])。分からなければ、項目ごとない。
    #[error("{}", version::mismatch((*.server, *.server_made), .client.map(|own| (own, *.client_made))))]
    ProtocolMismatch {
        server: u32,
        client: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(type = "number", optional))]
        server_made: Option<u64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(type = "number", optional))]
        client_made: Option<u64>,
    },
    /// 同じ `id` の依頼は、もう実行してある。応答そのものは残っていない (覚えておく量の上限
    /// [`Limits::max_recorded_bytes`] を超えたか、そのあとで文書が替わった) ので、分かっていることだけを答える:
    /// 通ったか (`succeeded`)、通らなかったならその種類 (`failure`。[`Failure::kind`])、通ったなら、
    /// そのあとの文書・revision・通し番号。今回は何も実行していない。
    #[error("{}", already_done(*.succeeded, .failure.as_deref(), *.document, *.revision, *.sequence))]
    AlreadyDone {
        succeeded: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        failure: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        document: Option<DocumentId>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        revision: Option<Revision>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(type = "number", optional))]
        sequence: Option<u64>,
    },
    /// 最初に送った依頼がどうなったか、分からない (実行されたかもしれないし、されなかったかもしれない)。
    /// 送り直しは実行されていない。サーバーが答えるのは、送り直しの印 ([`Envelope::retry`]) の付いた `id` を
    /// 覚えていないとき。クライアント ([`call`]) が作るのは、送り直しを尋ねられなかったとき
    /// (つなぎ直せない、別の待ち受けが答えた、混んでいて断られた、など)。`message` は、その理由。
    #[error(
        "the request was sent, but whether it was carried out is unknown: {message}. \
         It was not carried out a second time. Look at the current state (`aoto --live show`) before repeating it"
    )]
    OutcomeUnknown { message: String },
}

/// [`Failure`] の種類だけを取り出したもの。JSON では、`Failure` の `kind` と同じ名前 (`"stale"`)。
///
/// 画面は、これで断りへの反応を選ぶ (`apps/desktop/src/logic/refusal.ts`。文面は読まない)。
/// `Failure` に variant を足すと [`Failure::class`] がコンパイルできなくなるので、ここにも足す。
/// 足すと、生成される TypeScript の型が変わり、画面が反応を選ぶまで `tsc` が通らない。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum FailureKind {
    LineTooLong,
    BadRequest,
    Timeout,
    Busy,
    Rejected,
    Stale,
    Unsaved,
    Quitting,
    Conflict,
    NotDurable,
    Locked,
    JobRunning,
    Cancelled,
    Replaced,
    NotAnswering,
    SoundGone,
    SoundChanged,
    SoundNotDownloaded,
    NothingToSlice,
    TooManySlices,
    NoSuchJob,
    NotArmed,
    AlreadyRecording,
    NotRecording,
    TakeInUse,
    NoSuchTake,
    Audio,
    ProtocolMismatch,
    AlreadyDone,
    OutcomeUnknown,
}

impl FailureKind {
    /// JSON に書かれる名前。
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::LineTooLong => "line_too_long",
            Self::BadRequest => "bad_request",
            Self::Timeout => "timeout",
            Self::Busy => "busy",
            Self::Rejected => "rejected",
            Self::Stale => "stale",
            Self::Unsaved => "unsaved",
            Self::Quitting => "quitting",
            Self::Conflict => "conflict",
            Self::NotDurable => "not_durable",
            Self::Locked => "locked",
            Self::JobRunning => "job_running",
            Self::Cancelled => "cancelled",
            Self::Replaced => "replaced",
            Self::NotAnswering => "not_answering",
            Self::SoundGone => "sound_gone",
            Self::SoundChanged => "sound_changed",
            Self::SoundNotDownloaded => "sound_not_downloaded",
            Self::NothingToSlice => "nothing_to_slice",
            Self::TooManySlices => "too_many_slices",
            Self::NoSuchJob => "no_such_job",
            Self::NotArmed => "not_armed",
            Self::AlreadyRecording => "already_recording",
            Self::NotRecording => "not_recording",
            Self::TakeInUse => "take_in_use",
            Self::NoSuchTake => "no_such_take",
            Self::Audio => "audio",
            Self::ProtocolMismatch => "protocol_mismatch",
            Self::AlreadyDone => "already_done",
            Self::OutcomeUnknown => "outcome_unknown",
        }
    }
}

/// 画面への断り: 種類と、人が読む文。アプリ本体の `execute` コマンドが、失敗として画面に返す。
///
/// CLI への応答 ([`Failure`]) と同じ種類を使うので、画面と CLI は、同じ断りを同じ名前で見分ける。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Refusal {
    pub kind: FailureKind,
    pub message: String,
    /// 保存の競合 ([`Failure::Conflict`]) で、そのときディスクにあった版の指紋。確かめたうえで置き換えるなら、
    /// これを [`Request::Save`] の `overwrite` に書いて送り直す。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub found: Option<FileIdentity>,
}

impl From<&Failure> for Refusal {
    fn from(failure: &Failure) -> Self {
        Self {
            kind: failure.class(),
            message: failure.to_string(),
            found: match failure {
                Failure::Conflict { found, .. } => found.clone(),
                _ => None,
            },
        }
    }
}

impl Failure {
    /// 種類だけ。
    #[must_use]
    pub fn class(&self) -> FailureKind {
        match self {
            Self::LineTooLong { .. } => FailureKind::LineTooLong,
            Self::BadRequest { .. } => FailureKind::BadRequest,
            Self::Timeout => FailureKind::Timeout,
            Self::Busy => FailureKind::Busy,
            Self::Rejected { .. } => FailureKind::Rejected,
            Self::Stale { .. } => FailureKind::Stale,
            Self::Unsaved { .. } => FailureKind::Unsaved,
            Self::Quitting { .. } => FailureKind::Quitting,
            Self::Conflict { .. } => FailureKind::Conflict,
            Self::NotDurable { .. } => FailureKind::NotDurable,
            Self::Locked { .. } => FailureKind::Locked,
            Self::JobRunning { .. } => FailureKind::JobRunning,
            Self::Cancelled { .. } => FailureKind::Cancelled,
            Self::Replaced { .. } => FailureKind::Replaced,
            Self::NotAnswering { .. } => FailureKind::NotAnswering,
            Self::SoundGone { .. } => FailureKind::SoundGone,
            Self::SoundChanged { .. } => FailureKind::SoundChanged,
            Self::SoundNotDownloaded { .. } => FailureKind::SoundNotDownloaded,
            Self::NothingToSlice { .. } => FailureKind::NothingToSlice,
            Self::TooManySlices { .. } => FailureKind::TooManySlices,
            Self::NoSuchJob { .. } => FailureKind::NoSuchJob,
            Self::NotArmed { .. } => FailureKind::NotArmed,
            Self::AlreadyRecording { .. } => FailureKind::AlreadyRecording,
            Self::NotRecording { .. } => FailureKind::NotRecording,
            Self::TakeInUse { .. } => FailureKind::TakeInUse,
            Self::NoSuchTake { .. } => FailureKind::NoSuchTake,
            Self::Audio { .. } => FailureKind::Audio,
            Self::ProtocolMismatch { .. } => FailureKind::ProtocolMismatch,
            Self::AlreadyDone { .. } => FailureKind::AlreadyDone,
            Self::OutcomeUnknown { .. } => FailureKind::OutcomeUnknown,
        }
    }

    /// JSON の `kind` に書かれる名前。
    #[must_use]
    pub fn kind(&self) -> &'static str {
        self.class().name()
    }

    /// 送り直しへの答えとして届いたとき、これが最初の 1 通について何かを言っているか。
    /// 接続そのものへの断り (混んでいる、版が合わない、時間切れ…) は、最初の 1 通が通らなかったことを意味しない。
    fn tells_about_the_first_attempt(&self) -> bool {
        match self {
            Self::Rejected { .. }
            | Self::Stale { .. }
            | Self::Unsaved { .. }
            | Self::Quitting { .. }
            | Self::Conflict { .. }
            | Self::NotDurable { .. }
            | Self::Locked { .. }
            | Self::JobRunning { .. }
            | Self::Cancelled { .. }
            | Self::Replaced { .. }
            | Self::NotAnswering { .. }
            | Self::SoundGone { .. }
            | Self::SoundChanged { .. }
            | Self::SoundNotDownloaded { .. }
            | Self::NothingToSlice { .. }
            | Self::TooManySlices { .. }
            | Self::NoSuchJob { .. }
            | Self::NotArmed { .. }
            | Self::AlreadyRecording { .. }
            | Self::NotRecording { .. }
            | Self::TakeInUse { .. }
            | Self::NoSuchTake { .. }
            | Self::Audio { .. }
            | Self::AlreadyDone { .. }
            | Self::OutcomeUnknown { .. } => true,
            Self::LineTooLong { .. }
            | Self::BadRequest { .. }
            | Self::Timeout
            | Self::Busy
            | Self::ProtocolMismatch { .. } => false,
        }
    }
}

/// [`Failure::AlreadyDone`] の文。分かっていることを、すべて言う。
fn already_done(
    succeeded: bool,
    failure: Option<&str>,
    document: Option<DocumentId>,
    revision: Option<Revision>,
    sequence: Option<u64>,
) -> String {
    use std::fmt::Write as _;
    let mut known = if succeeded {
        "it succeeded".to_owned()
    } else {
        format!(
            "it failed ({}) and changed nothing",
            failure.unwrap_or("the kind of failure is not kept")
        )
    };
    // `String` への書き込みは失敗しない。
    if let Some(document) = document {
        let _ = write!(known, ", document {document}");
    }
    if let Some(revision) = revision {
        let _ = write!(known, ", revision {revision}");
    }
    if let Some(sequence) = sequence {
        let _ = write!(known, ", sequence {sequence}");
    }
    format!(
        "this request was already carried out ({known}), but its response is no longer kept: \
         nothing was done again. Read the current state with show"
    )
}

/// サーバーが 1 つの接続・1 つのリクエストに使う資源の上限。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    /// リクエスト 1 行のバイト数 (改行は数えない)。
    pub max_request_bytes: usize,
    /// 同時に開いておく接続の数。接続ごとのスレッドの数でもある。
    pub max_connections: usize,
    /// 1 つの接続で答えるリクエストの数。答え終えたら閉じる。
    pub max_requests_per_connection: usize,
    /// 接続してから (または前の応答から) 次の 1 行がそろうまでの時間。
    pub request_timeout: Duration,
    /// 応答 1 つを書き終えるまでの時間。
    pub write_timeout: Duration,
    /// 受け取りかけの行のために、接続 1 つがいつでも使えるバイト数。これより短い行は、ほかの接続に関係なく受け取れる。
    pub reserved_bytes_per_connection: usize,
    /// それを超える分として、すべての接続が分け合うバイト数。足りなければ [`Failure::Busy`] で断る。
    /// 受け取りかけの行に使うメモリは、合わせて
    /// `max_connections * reserved_bytes_per_connection + shared_request_bytes` を超えない。
    /// 上限いっぱいの 1 行を受け取るには、`reserved_bytes_per_connection + shared_request_bytes` が
    /// `max_request_bytes + 1` 以上であること。
    pub shared_request_bytes: usize,
    /// 答え終えた依頼の `id` を覚えておく数。枠は 2 列あり、それぞれこの数: 何かを変えた依頼 (通った、読むだけでない依頼) の列と、
    /// 何も変えなかった依頼 (通らなかった依頼、`id` を付けた読むだけの依頼) の列。それぞれ、古いものから忘れる。
    /// 忘れた `id` の送り直し ([`Envelope::retry`]) は実行されず、答えは [`Failure::OutcomeUnknown`]。
    pub max_recorded_requests: usize,
    /// 覚えておく依頼と応答の 1 行の、合計バイト数。超えたら、古いものから捨てる (結果は残り、同じ `id` には
    /// [`Failure::AlreadyDone`] と答える)。
    pub max_recorded_bytes: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            // 4096 ノートのクリップを 1 度に作るバッチ (400 KiB ほど) が 1 行に収まる大きさ。
            max_request_bytes: 1024 * 1024,
            max_connections: 16,
            max_requests_per_connection: 64,
            request_timeout: Duration::from_secs(2),
            write_timeout: Duration::from_secs(2),
            reserved_bytes_per_connection: 64 * 1024,
            // 上限いっぱいの行を、同時に 4 つまで。
            shared_request_bytes: 4 * 1024 * 1024,
            max_recorded_requests: 1024,
            max_recorded_bytes: 4 * 1024 * 1024,
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ServeError {
    #[error("another aoto is already listening on {}", path.display())]
    AlreadyRunning { path: PathBuf },
    #[error("cannot listen on {}: {source}", path.display())]
    Io { path: PathBuf, source: io::Error },
}

/// サーバーのスレッドが panic で終わっていた。
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("the ipc server thread panicked")]
pub struct ServerPanicked;

#[derive(Debug, thiserror::Error)]
pub enum SendError {
    /// アプリが待ち受けていない。
    #[error("cannot connect: {0}")]
    Connect(#[source] io::Error),
    /// 送受信の失敗。時間切れもここ。
    #[error(transparent)]
    Io(#[from] io::Error),
    /// 応答の 1 行がそろう前に、アプリが接続を閉じた (1 バイトも来なかったときも、行の途中で切れたときも)。
    #[error("the app closed the connection before its response was complete")]
    NoResponse,
    #[error("cannot read the response: {0}")]
    BadResponse(#[from] serde_json::Error),
    /// 版を交わす 1 行に、アプリが版で答えなかった (版を交わさない古いアプリ)。依頼は送っていない。
    #[error(
        "the app did not answer the handshake: it is older than this aoto command line \
         (IPC protocol {}). Nothing was sent. Update the app, or use the aoto that came with it",
        version::written(PROTOCOL_VERSION)
    )]
    NoHandshake,
}

/// 版 `version` のアプリが、既定で待ち受けるソケットの名前。版が違えば名前も違う。
/// 版 1 (この数ができる前) の名前は `aoto.sock`。
#[must_use]
pub fn default_socket_name(version: u32) -> String {
    format!("aoto-v{}.sock", version::written(version))
}

/// `AOTO_SOCKET` がないときのソケットの場所 (一時フォルダの [`default_socket_name`])。
#[must_use]
pub fn default_socket_path() -> PathBuf {
    std::env::temp_dir().join(default_socket_name(PROTOCOL_VERSION))
}

/// ソケットの場所。`AOTO_SOCKET` で上書きできる (版は、どの場所でも接続の最初に確かめる)。
#[must_use]
pub fn socket_path() -> PathBuf {
    std::env::var_os("AOTO_SOCKET").map_or_else(default_socket_path, PathBuf::from)
}

/// 依頼を 1 つ実行してもらう。
///
/// 実行されうるのは、最初に送った 1 通だけ。その応答がそろう前に接続が切れたら:
///
/// - 読むだけの依頼は、もう 1 度送る (何も変えないので、何度読んでもよい)。
/// - 何かを変える依頼は、同じ `id` に送り直しの印 ([`Envelope::retry`]) を付けて、もう 1 度だけ尋ねる。
///   アプリは印の付いた依頼を実行しないので、返ってくるのは、最初の 1 通の応答か、「結果は分からない」。
///   つなぎ直した相手が、最初の 1 通を送った待ち受けと同じ名前 ([`Hello::instance`]) を名乗らなければ、送り直しは送らない。
///
/// 最初の 1 通がどうなったか分からないときは、`Ok(Response::Error(Failure::OutcomeUnknown { .. }))` を返す
/// (つなぎ直せない、別の待ち受けだった、混んでいて断られた、アプリがその `id` を覚えていない、のどれでも)。
///
/// 版を交わしている途中で切れたときは、まだ依頼を送っていないので、1 度だけつなぎ直す。
///
/// # Errors
///
/// 依頼を送る前に失敗したとき ([`send`] と同じ)、応答が JSON として読めないとき。
pub fn call(path: &Path, request: &Request) -> Result<Response, SendError> {
    let mut envelope = Envelope::new(request.clone());
    let greeted = match Connection::greet(path, CLIENT_TIMEOUT) {
        Err(SendError::Io(_) | SendError::NoResponse) => Connection::greet(path, CLIENT_TIMEOUT),
        greeted => greeted,
    };
    let mut first = match greeted? {
        Ok(connection) => connection,
        Err(refusal) => return Ok(refusal),
    };
    let lost = match first.exchange(&envelope) {
        Err(lost @ (SendError::Io(_) | SendError::NoResponse)) => lost,
        answered => return answered,
    };
    if envelope.id.is_none() {
        return send(path, &envelope);
    }
    let unknown = |message: String| Ok(Response::Error(Failure::OutcomeUnknown { message }));
    let mut second = match Connection::greet(path, CLIENT_TIMEOUT) {
        Ok(Ok(connection)) => connection,
        Ok(Err(Response::Error(refusal))) => {
            return unknown(format!(
                "the connection broke ({lost}), and the app refused the connection made to ask again ({refusal})"
            ))
        }
        Ok(Err(Response::Ok(_))) => {
            return unknown(format!(
                "the connection broke ({lost}), and what answered afterwards did not answer the handshake"
            ))
        }
        Err(error) => {
            return unknown(format!(
                "the connection broke ({lost}), and the app could not be reached again ({error})"
            ))
        }
    };
    match (first.instance, second.instance) {
        (Some(before), Some(now)) if before == now => {}
        _ => {
            return unknown(format!(
                "the connection broke ({lost}), and the app that answers now is not the one the request was sent to \
                 (it was restarted, or another app listens at the same place), so it was not asked"
            ))
        }
    }
    envelope.retry = true;
    match second.exchange(&envelope) {
        Ok(Response::Error(failure)) if !failure.tells_about_the_first_attempt() => unknown(
            format!("the connection broke ({lost}), and asking again was refused ({failure})"),
        ),
        Ok(response) => Ok(response),
        Err(error) => unknown(format!(
            "the connection broke ({lost}), and asking again failed too ({error})"
        )),
    }
}

/// 接続して版を交わし、封筒を 1 つ送って、応答を待つ。送り直しはしない ([`call`] がする)。
///
/// 版が合わなければ、封筒は送らずに [`Failure::ProtocolMismatch`] を返す。
///
/// # Errors
///
/// アプリが待ち受けていないとき、時間内に応答がないとき、応答の 1 行がそろう前に接続が切れたとき
/// ([`SendError::NoResponse`])、そろった 1 行が読めないとき ([`SendError::BadResponse`])、アプリが版を交わさないとき。
pub fn send(path: &Path, envelope: &Envelope) -> Result<Response, SendError> {
    match Connection::greet(path, CLIENT_TIMEOUT)? {
        Ok(mut connection) => connection.exchange(envelope),
        Err(refusal) => Ok(refusal),
    }
}

/// 版を交わし終えた接続。
struct Connection {
    lines: Lines,
    /// 相手の待ち受けの名前。
    instance: Option<InstanceId>,
}

impl Connection {
    /// 接続して、版を交わす。断られたら (版が合わない、混んでいる)、その断りを `Ok(Err(..))` で返す。
    /// どの場合も、依頼は送っていない。
    /// 版の答えは、全体で `limit` まで待つ。
    fn greet(path: &Path, limit: Duration) -> Result<Result<Self, Response>, SendError> {
        let stream = UnixStream::connect(path).map_err(SendError::Connect)?;
        // 相手がすでに閉じた接続では、待ち時間の設定を OS が断る (macOS)。
        // その接続の読み書きは待たずに戻るので、設定できなくても待ち続けることはない。
        let _ = stream.set_write_timeout(Some(limit));
        let mut lines = Lines::new(stream);
        let hello = Greeting::Hello(Hello::ours(None));
        // 版の答えは短い 1 行。長さと、全体の時間を限る (細かく送られても、待つ時間は延びない)。
        let deadline = Instant::now().checked_add(limit);
        let line = match lines.exchange(&hello, GREETING_BYTES, deadline)? {
            Received::Line(line) => line,
            Received::TooLong => return Err(SendError::NoHandshake),
        };
        match serde_json::from_slice(&line) {
            Ok(Greeting::Hello(hello)) if hello.protocol == PROTOCOL_VERSION => Ok(Ok(Self {
                lines,
                instance: hello.instance,
            })),
            Ok(Greeting::Hello(hello)) => Ok(Err(Response::Error(Failure::ProtocolMismatch {
                server: hello.protocol,
                client: Some(PROTOCOL_VERSION),
                server_made: hello.made,
                client_made: PROTOCOL_MADE,
            }))),
            // 版を交わさないアプリは、最初の 1 行を依頼として読もうとして、こう答える。
            Ok(Greeting::Error(Failure::BadRequest { .. })) | Err(_) => Err(SendError::NoHandshake),
            Ok(Greeting::Error(failure)) => Ok(Err(Response::Error(failure))),
        }
    }

    /// 封筒を 1 つ送って、応答の 1 行を待つ。
    fn exchange(&mut self, envelope: &Envelope) -> Result<Response, SendError> {
        match self.lines.exchange(envelope, usize::MAX, None)? {
            Received::Line(line) => Ok(serde_json::from_slice(&line)?),
            // 長さを限っていない。
            Received::TooLong => Err(SendError::NoResponse),
        }
    }
}

/// 読めたもの。
#[derive(Debug, PartialEq, Eq)]
enum Received {
    /// 改行までの 1 行 (改行は含まない)。
    Line(Vec<u8>),
    /// 上限を超えても改行が来ない。
    TooLong,
}

/// 1 行ずつ読み書きする、クライアントの側の接続。
struct Lines {
    stream: UnixStream,
    /// 読んだが、まだ行として返していないバイト。
    buffer: Vec<u8>,
}

impl Lines {
    fn new(stream: UnixStream) -> Self {
        Self {
            stream,
            buffer: Vec::new(),
        }
    }

    /// 1 行書いて、1 行読む。
    fn exchange(
        &mut self,
        message: &impl Serialize,
        max: usize,
        deadline: Option<Instant>,
    ) -> Result<Received, SendError> {
        let mut text = serde_json::to_vec(message)?;
        text.push(b'\n');
        // サーバーが先に断って閉じる (busy など) と、書き込みは失敗するが、断りの応答は届いている。
        // 書けなくても応答を読み、応答がなかったときにだけ書き込みの失敗を返す。
        let written = self.stream.write_all(&text);
        match (written, self.read_line(max, deadline)) {
            (_, Ok(Some(received))) => Ok(received),
            (Err(e), _) | (Ok(()), Err(e)) => Err(e.into()),
            (Ok(()), Ok(None)) => Err(SendError::NoResponse),
        }
    }

    /// 改行までの 1 行を読む。改行が来る前に相手が閉じたら `None` (途中まで届いていても: 途中で切れた 1 行は、応答ではない)。
    /// `max` バイトを超えても改行が来なければ、そこで読むのをやめる。`deadline` があれば、全体でその時刻まで。
    /// なければ、1 度の読み込みごとに [`CLIENT_TIMEOUT`] まで。
    fn read_line(&mut self, max: usize, deadline: Option<Instant>) -> io::Result<Option<Received>> {
        let mut chunk = [0_u8; 4096];
        let mut searched = 0;
        loop {
            let fresh = self.buffer.get(searched..).unwrap_or_default();
            if let Some(offset) = fresh.iter().position(|byte| *byte == b'\n') {
                let end = searched.saturating_add(offset);
                if end > max {
                    return Ok(Some(Received::TooLong));
                }
                let rest = self.buffer.split_off(end.saturating_add(1));
                let mut line = std::mem::replace(&mut self.buffer, rest);
                line.truncate(end);
                return Ok(Some(Received::Line(line)));
            }
            searched = self.buffer.len();
            if searched > max {
                return Ok(Some(Received::TooLong));
            }
            let timeout = match deadline {
                None => CLIENT_TIMEOUT,
                Some(deadline) => match deadline.checked_duration_since(Instant::now()) {
                    Some(left) if !left.is_zero() => left,
                    _ => return Err(io::ErrorKind::TimedOut.into()),
                },
            };
            // 設定できないのは相手が閉じたときだけで、そのときは読み込みが待たずに戻る。
            let _ = self.stream.set_read_timeout(Some(timeout));
            // 上限を 1 バイト超えるところまでしか読まない。
            let room = max.saturating_sub(searched).saturating_add(1);
            let want = chunk.get_mut(..room.min(4096)).unwrap_or_default();
            match self.stream.read(want) {
                Ok(0) => return Ok(None),
                Ok(read) => self
                    .buffer
                    .extend_from_slice(want.get(..read).unwrap_or_default()),
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(e) => return Err(e),
            }
        }
    }
}

/// 画面が描くのに必要なものすべて。JSON は、画面にだけ渡る。
///
/// `Serialize` ではない (`remote`): クリップに番号を付けずに画面へ送る道は、コンパイルできない。送るのは [`Windowed`]。
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(remote = "Self")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct View {
    /// どの文書か。アプリが別のプロジェクトに替わる (新規・開く) たびに変わる。依頼の前提に添えられる
    /// ([`Expected::document`])。
    pub document: DocumentId,
    /// アプリの状態の通し番号。何かを変えうる依頼 (編集・再生・新規・開く・保存) が通るたびに 1 増える。
    /// 読むだけの依頼と、通らなかった依頼では増えない。だから、同じ番号の表示は同じ中身で、
    /// 2 つの表示のどちらが新しいかは、この番号が大きいほう。文書が替わっても戻らない。
    ///
    /// JSON では 10 進の文字列 (`"12"`)。画面 (JavaScript) の数は 2⁵³ を超えると 1 つずつ数えられないので、
    /// 数としては渡さない。画面は、文字列を桁のまま比べる (`apps/desktop/src/logic/viewOrder.ts`)。
    #[serde(with = "decimal")]
    #[cfg_attr(feature = "ts", ts(type = "string"))]
    pub sequence: u64,
    /// プロジェクト。Rust の側では全体で、JSON では、クリップは要約になり、画面が開いている 1 つだけに中身が付く。
    /// 書くのは [`Windowed`]: ここからは書かない。
    #[serde(skip_serializing)]
    #[cfg_attr(feature = "ts", ts(as = "ProjectSummary"))]
    pub project: OnScreen,
    /// `project` の revision。成功した編集 1 つごとに増える (`aoto_core::Session::revision`)。
    /// 再生 (起動・停止) では増えない。そちらは `runtime.revision` が数える。
    pub revision: Revision,
    /// 何が鳴っているか。
    pub runtime: Runtime,
    /// 再生位置 (この答えを作ったときのもの)。画面は、ここから先を自分で進める。
    pub playhead: Playhead,
    /// コンプレッサーとリミッターが、いま下げている量 (この表示を作ったとき)。画面は、動き続ける値を [`Request::Meters`] と同じ
    /// ものから読むので、これは使わない。1 つもないか、音声の流れを持たなければ、項目ごと出ない。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<Reduction>>", optional))]
    pub reductions: Vec<Reduction>,
    /// 文書のいちばん新しい編集が、頼まれたことのほかに起こしたこと (外れたもの、置いてきたもの、もとに残ったもの)。次の編集で消える。
    #[serde(flatten)]
    pub aftermath: Aftermath,
    /// 開いているファイル。まだ保存していなければ null。
    pub path: Option<String>,
    /// 保存していない変更があるか。再生 (起動・停止) では変わらない。
    pub dirty: bool,
    /// 前の起動が残した、保存していない作業。アプリが落ちたあとの起動で、取り戻す ([`Request::Recover`]) か
    /// 捨てる ([`Request::RecoveryDiscard`]) まで並ぶ。なければ、項目ごと出ない。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<Recoverable>>", optional))]
    pub recovery: Vec<Recoverable>,
    /// 前の起動が残した作業の、記録の大きさの合計 (バイト)。なければ、項目ごと出ない。
    /// 上限 (`aoto_app::PENDING_LIMIT_BYTES`) を超えているあいだ、新しい編集は書き留められない ([`Protection::Degraded`])。
    /// 記録は、取り戻すか捨てるまで、黙って消されない。
    #[serde(default, skip_serializing_if = "is_zero")]
    #[cfg_attr(feature = "ts", ts(as = "Option<f64>", optional))]
    pub recovery_bytes: u64,
    /// 保存していない編集が、いま復旧用の記録に書き留められているか。
    pub protection: Protection,
    /// いまの文書が、前の起動の作業を取り戻したもの ([`Request::Recover`]) なら、その結果。
    /// 別の文書に替わる (新規・開く) まで出る。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub recovered: Option<RecoveredWork>,
    /// 音声の依頼 (`audio_*`) への答え。ほかの依頼への答えには無い (描くものではなく、頼んだ側が受け取るもの。
    /// 通し番号が同じ表示は、これを除いて同じ中身)。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub audio: Option<AudioReport>,
    /// 使っている音声ファイルの状態 (`project.assets` と同じ順)。1 つもなければ、項目ごと出ない。
    /// 答えるたびにディスクを見るので、通し番号が同じでも、外でファイルが動かされれば変わる。
    #[serde(default, rename = "asset_files", skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<AssetState>>", optional))]
    pub assets: Vec<AssetState>,
    /// 音声ファイルを使っているとき: そのフォルダ。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub asset_folder: Option<String>,
    /// サンプラーが使っている音 (`project.assets` と同じ順) の、読み込みの状態。`ready` のほかは、そのトラックは鳴らない。
    /// `asset_files` はファイルが**いま**どう見えるか、こちらは鳴らす側が何を持っているか: 読み込んだあとにファイルがなくなっても、
    /// 鳴りつづける。使っている音がないか、音を読み込まないアプリなら、項目ごと出ない。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<SampleState>>", optional))]
    pub samples: Vec<SampleState>,
    /// `sample_outline` の答え: 波形の絵。ほかの依頼への答えには無い (どの答えにも添えるには、大きい)。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub sample_outline: Option<Box<SampleOutline>>,
    /// `clip_detail` の答え: クリップ 1 つの中身。ほかの依頼への答えには無い。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub clip_detail: Option<Box<Clip>>,
    /// `line_detail` の答え: 曲の時間の線 1 つ。ほかの依頼への答えには無い。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub line_detail: Option<Box<LineDetail>>,
    /// 足りない音声ファイルがあるとき: 探したフォルダと、戻し方。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub asset_help: Option<String>,
    /// この依頼が、行き先に写せなかった音声ファイル。もとのフォルダに、そのまま残っている。ほかの答えには無い。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub left_behind: Option<LeftBehind>,
    /// `asset_import` で取り込んだものと、入れたところ。ほかの答えには無い。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub imported: Option<Imported>,
    /// `assets_import` で取り込んだものと、入れたところ (ファイルの順)。ほかの答えには無い。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub imported_together: Option<Vec<Imported>>,
    /// `asset_verify` / `asset_unused` / `asset_purge` / `asset_restore` の結果。ほかの依頼への答えには無い。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub asset_report: Option<Box<AssetReport>>,
    /// `project` のトラックごとの、つなげないグループとリターン、その理由 ([`Project::refused_routes`])。画面が、選べない行き先を
    /// 理由と一緒に見せる。なければ、項目ごと出ない。CLI には渡さない (CLI は、つなごうとしたときに同じ理由で断られる)。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<RefusedRoutes>>", optional))]
    pub refused_routes: Vec<RefusedRoutes>,
    /// `project` のコンプレッサーごとの、鍵にできないトラックと、その理由 ([`Project::refused_keys`])。`refused_routes` と同じく、
    /// CLI には渡さない。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<RefusedKeys>>", optional))]
    pub refused_keys: Vec<RefusedKeys>,
    /// `project` に、いまは足せない役割 (トラック・リターン・グループ) と、その理由 ([`Project::refused_adds`])。上限に
    /// 達していなければ、項目ごと出ない。`refused_routes` と同じく、CLI には渡さない。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<RefusedAdd>>", optional))]
    pub refused_adds: Vec<RefusedAdd>,
    /// 終わった仕事の結果 (`asset_report`・`left_behind`・`imported`) が、どの文書の、どの状態のものか。あとから尋ねた結果
    /// ([`Request::JobStatus`]) は、この表示の文書 (`document`・`path`・`revision`) のものとは限らない。ほかの答えには無い。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub result_of: Option<Box<ResultOf>>,
    /// いま進んでいる仕事 (音声ファイルの取り込みなど)。どの答えにも出る。なければ、項目ごと出ない。
    /// 進み具合は、通し番号が同じでも変わる。音の索引を探す仕事は、それを名指しで尋ねた答え ([`Request::JobStatus`]) にだけ出る。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub job: Option<Job>,
    /// この依頼が始めた仕事。この答えの時点では、まだ何も変わっていない。結果は [`Request::JobStatus`] で尋ねる
    /// (画面には [`JobChange`] が届く)。ほかの答えには無い。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub started: Option<JobId>,
    /// 進んでいる録音。どの答えにも出る。なければ、項目ごと出ない。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub recording: Option<Recording>,
    /// 曲に録っている演奏。どの答えにも出る。なければ、項目ごと出ない。クリップの数は、通し番号が同じでも増える。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub song_recording: Option<SongRecording>,
    /// このアプリで最後に曲に録った演奏の結果。どの答えにも出る。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub song_recorded: Option<Box<SongRecorded>>,
    /// このアプリで最後に終わった録音の結果。どの答えにも出る。`take_status` の答えでは、尋ねられた録音の結果。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub take: Option<Box<TakeResult>>,
    /// `take_list` の答え。ほかの依頼への答えには無い。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub takes: Option<Box<TakeList>>,
    /// プリセットの依頼 (`preset_*` と `library_set`) の答え。ほかの依頼への答えには無い。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub presets: Option<Box<PresetReport>>,
    /// 音のフォルダの依頼 (`sound_*`) の答え。ほかの依頼への答えには無い。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub sounds: Option<Box<SoundReport>>,
    /// 進んでいる、音のフォルダを見る仕事 (`sound_scan`・`sound_folder_add`)。`job` とは別に、並んで進む: これが進んでいても、
    /// ほかの仕事は断られない。`job_cancel` には、いつもこの `id` を書く。どの答えにも出る。なければ、項目ごと出ない。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub scan: Option<Job>,
    /// 答えを待っている、見つけた音を読む仕事 (`sound_outline`)。`job` とも `scan` とも並んで進む。`job_cancel` には、いつもこの `id` を書く。
    /// どの答えにも出る。なければ、項目ごと出ない。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub read: Option<Job>,
    /// 進んでいる書き出し (`export`)。ほかのどの仕事とも並んで進む。`job_cancel` には、いつもこの `id` を書く。
    /// どの答えにも出る。なければ、項目ごと出ない。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub export: Option<Job>,
    /// 終わった `export` の結果。ほかの依頼への答えには無い。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub exported: Option<Box<ExportReport>>,
    /// 終わった `bounce` の結果。ほかの依頼への答えには無い。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub bounced: Option<Box<BounceReport>>,
    /// `clip_slice` の結果。ほかの依頼への答えには無い。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub sliced: Option<Box<SliceReport>>,
    /// 終わった `midi_read` の答え。ほかの依頼への答えには無い。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub midi_listing: Option<Box<MidiListing>>,
    /// 終わった `midi_import` の結果。ほかの依頼への答えには無い。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub midi_placed: Option<Box<MidiPlaced>>,
    /// 終わった `midi_export` の結果。ほかの依頼への答えには無い。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub midi_written: Option<Box<MidiWritten>>,
}

/// 波形の絵を読む依頼 (`sample_outline`) への、画面への答え。表示 ([`View`]) の全体は付けない: 音の多い曲を開くと
/// 絵を続けて何十枚も読み、大きい曲では、表示の全体のほうがずっと重い。
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct ReadAnswer {
    /// どの文書の、どの revision から読んだか。画面は、いま出しているものと違う答えを使わない。
    pub document: DocumentId,
    pub revision: Revision,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub sample_outline: Option<Box<SampleOutline>>,
}

impl From<View> for ReadAnswer {
    fn from(view: View) -> Self {
        Self {
            document: view.document,
            revision: view.revision,
            sample_outline: view.sample_outline,
        }
    }
}

/// アセット 1 つの、ディスクでの状態。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct AssetState {
    pub asset: AssetId,
    /// アセットのフォルダ (`<プロジェクトのファイル名>.assets`) の中での名前。
    pub file: String,
    pub state: AssetStatus,
    /// `state` を、どこまで見て言っているか。
    pub checked: AssetDepth,
}

/// サンプラーが使っている音 1 つの、読み込みの状態。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct SampleState {
    pub asset: AssetId,
    pub state: SampleStatus,
    /// 読み込んだときの大きさ (バイト)。読み込んでいなくても、要る大きさ。
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub bytes: u64,
    /// 数でない値 (NaN・無限大) だったので、0 にして鳴らしているサンプルの数。
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub broken_samples: u64,
}

/// 波形の絵の、欲しいところ: `start` 以上 `end` 未満のフレーム。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(deny_unknown_fields)]
pub struct OutlinePart {
    /// 絵のはじまり (ファイルのフレーム)
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub start: u64,
    /// 絵の終わり (ファイルのフレーム。そのフレームは入らない)。音の終わりを超えたぶんは、捨てる
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub end: u64,
    /// 点の数 ([`MAX_OUTLINE_POINTS`] まで)。範囲がこれより短ければ、1 フレームに 1 点
    pub points: u16,
}

/// 1 つの絵に頼める点の数の上限。
pub const MAX_OUTLINE_POINTS: u16 = 4_096;

/// 読み込んだ音 1 つの、波形の絵。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct SampleOutline {
    pub asset: AssetId,
    /// どの中身の絵か (同じ `asset` でも、`asset-locate --replace` で中身が替わる)。
    pub content: Identity,
    /// 絵にした範囲。頼まれなければ、音の全体。
    pub span: FrameSpan,
    /// `span` を等分した区間ごとの `[最小, 最大]` (左右を合わせて。フルスケールが 1000)。頼まれなければ、多くても 1024 個。
    pub points: Vec<[i16; 2]>,
    /// `span` の中の、打音の頭のフレーム (増える順)。ワープが、そのまま残す頭と同じもの。多くても [`MAX_OUTLINE_ONSETS`] 個で、頭のほうから。
    pub onsets: Vec<u32>,
    /// `span` の中の、入りきらなかった打音の数 (`onsets` の最後より後ろにある)。
    pub onsets_left_out: usize,
}

/// 1 つの絵に入れる打音の頭の上限。打音が 1 秒に 20 個ある音の、3 分 24 秒ぶん。
pub const MAX_OUTLINE_ONSETS: usize = 4_096;

impl SampleOutline {
    /// 読み込んだ音の、`span` の絵 `points`。打音 `onsets` (音の全体のもの) は、`span` の中の、入るところまで。
    #[must_use]
    pub fn new(
        (asset, content): (AssetId, Identity),
        span: FrameSpan,
        points: Vec<[i16; 2]>,
        onsets: &[u32],
    ) -> Self {
        let before = |end: u64| onsets.partition_point(|onset| u64::from(*onset) < end);
        let inside = before(span.start)..before(span.end);
        let onsets = onsets.get(inside).unwrap_or_default();
        Self {
            asset,
            content,
            span,
            points,
            onsets: onsets.iter().take(MAX_OUTLINE_ONSETS).copied().collect(),
            onsets_left_out: onsets.len().saturating_sub(MAX_OUTLINE_ONSETS),
        }
    }
}

/// サンプラーの音が、鳴らせるか。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum SampleStatus {
    /// 読み込んでいる・順番を待っている。
    Loading,
    /// 前に選んでいた音をまだ鳴らしているので、置く場所が空くのを待っている。空けば、読み込む。
    Waiting,
    /// 鳴らせる。
    Ready,
    /// ファイルがない。
    Missing,
    /// ファイルの中身が、参照の言う音ではない。
    Damaged,
    /// ファイルを読めない。
    Unreadable,
    /// いま使う音を合わせると、上限を超える。トラックの順で、入らなかったもの。
    OverBudget,
    /// メモリを確保できない。
    NoMemory,
}

/// 音声ファイルを、どこまで確かめたか。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum AssetDepth {
    /// あるかと、長さだけ。長さを変えずに書き換えられたことは分からない。
    Length,
    /// 中身をすべて読んだ。
    Content,
}

/// アセットのファイルが、使える状態か。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum AssetStatus {
    Ok,
    /// ない。`asset_locate` で戻せる。
    Missing,
    /// その名前に、違うものがある。`asset_locate` で戻せる (あるものは、消さずによける)。
    Changed,
    /// 読めない (権限がない、フォルダがリンクになっている、など)。
    Unreadable,
}

/// 音声ファイル 1 つの、名前と長さ。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct AssetFile {
    pub file: String,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub bytes: u64,
}

/// 触らずに残したファイルと、その理由。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct LeftAsset {
    pub file: String,
    pub reason: String,
}

/// 行き先に写せなかった音声ファイル。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct LeftBehind {
    /// もとのフォルダ。
    pub from: String,
    pub files: Vec<LeftAsset>,
}

/// `asset_import` で取り込んだものと、入れたところ。入れたあとに見つけ直すのではなく、入れたときに決まったもの。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Imported {
    pub asset: AssetId,
    /// クリップか、サンプラーの音を入れたトラック (足したものも)。取り込んだだけなら、項目ごと出ない。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub track: Option<TrackId>,
    /// クリップを置いたシーン。クリップでなければ、項目ごと出ない。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub scene: Option<SceneId>,
    /// 音を入れたドラムのパッド (足したものも)。パッドでなければ、項目ごと出ない。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub pad: Option<PadId>,
    /// 切り分けたスライスの数 ([`ImportTarget::Sliced`])。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub slices: Option<usize>,
}

/// 仕事が終わったときの、文書と場所と revision。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct ResultOf {
    pub document: DocumentId,
    /// そのときのファイル。まだ保存していなければ null。
    pub path: Option<String>,
    pub revision: Revision,
}

/// 音声ファイルについて、分かったことと、したこと。
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct AssetReport {
    /// どこからも使われていないファイル (中身まで読んで、名前と合うもの)。`asset_purge` なら、隔離に移したもの。
    pub unused: Vec<AssetFile>,
    /// `asset_purge` が移した先の、隔離のフォルダの名前 (`asset_restore` に渡せる)。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub moved_to: Option<String>,
    /// `asset_restore` が、もとの場所に戻したもの。
    pub restored: Vec<AssetFile>,
    /// 隔離の期限 (30 日) が来ていたので、`asset_purge` が消したもの。これだけは、戻せない。
    pub removed: Vec<AssetFile>,
    /// `asset_verify` が、中身まで読んで確かめた結果 (そのときの `project.assets` の順)。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub verified: Option<Vec<AssetState>>,
    /// aoto のアセットだと確かめられないので、触らなかったもの。
    pub left: Vec<LeftAsset>,
    /// いま隔離にあるもの。
    pub quarantine: Vec<QuarantinedAssets>,
}

/// 隔離のフォルダ 1 つ。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct QuarantinedAssets {
    /// アセットのフォルダの中での名前。
    pub folder: String,
    /// 隔離した時刻 (UTC) と、理由。
    pub at: String,
    pub why: String,
    pub files: Vec<AssetFile>,
    /// 書き付けを読めない理由。読めないものは、期限が来ても消さない。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub problem: Option<String>,
}

/// 保存していない編集が、アプリが落ちても取り戻せるように書き留められているか。
///
/// `Protected` 以外は、**いま落ちると、保存していない編集を失いうる**。1 度そうなったら、記録が働いていると確かめ直せるまで
/// (いまの状態を、記録として新しく書き、ディスクに届かせるまで) 戻らない: 次の何かがたまたま通っただけでは、戻さない。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum Protection {
    /// 通った編集は、どれも記録に書き留めてある。
    Protected,
    /// 記録のフォルダはあるが、書き留められていない編集がある (書けなかった: 空きがない、など。
    /// 前の起動の記録が上限を超えていて、新しく書き始められない)。`reason` は、その理由。
    Degraded { reason: String },
    /// このアプリは、書き留めていない (記録のフォルダを決められない・使えない、ほかのアプリが使っている)。
    Off { reason: String },
}

/// 取り戻した作業 ([`Request::Recover`]) が、どの記録の、どこまでか。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct RecoveredWork {
    /// 取り戻した記録の名前。
    pub journal: DocumentId,
    /// 記録から当て直した編集の数。
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub entries: u64,
    /// 記録の最後の行が欠けていたので、落としたか (書いている途中で落ちた、答える前の編集 1 つぶん)。
    /// 真なら、落ちる直前の編集 1 つは、取り戻せていないかもしれない。
    pub dropped_last_entry: bool,
    /// 演奏を曲に録っている途中で落ちていたら、その演奏。編集を当て直したあとの曲に、Undo の 1 段として並べてある。
    /// 落ちる直前の部分は、入っていない。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub performance: Option<RecoveredPerformance>,
}

/// 取り戻した、録っている途中の演奏。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct RecoveredPerformance {
    /// 曲に置いた配置の数。
    pub placed: usize,
    /// 曲の線にした、つまみの数。
    pub knobs: usize,
    /// 先がもうないか、曲に入らないので、書かなかったつまみの数。
    pub knobs_left_out: usize,
    /// 並べられなかった理由。編集は、すべて取り戻してある。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub problem: Option<String>,
}

/// ファイルの中身の指紋: 長さと SHA-256 (`aoto_file::Identity` の、依頼と応答での形)。
///
/// コマンドラインでは `sha256:<64 桁の 16 進>:<長さ>` と書く (`aoto --live save --overwrite sha256:…:1234`)。
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(deny_unknown_fields)]
pub struct FileIdentity {
    /// 長さ (バイト)。
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub bytes: u64,
    /// SHA-256 (小文字の 16 進 64 桁)。
    pub sha256: String,
}

impl std::fmt::Display for FileIdentity {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "sha256:{}:{}", self.sha256, self.bytes)
    }
}

/// 指紋として読めない書き方。
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error(
    "`{0}` is not a file identity: write sha256:<64 lowercase hexadecimal digits>:<bytes> \
     (it is printed as \"found\" when a save is refused as a conflict)"
)]
pub struct InvalidFileIdentity(String);

impl std::str::FromStr for FileIdentity {
    type Err = InvalidFileIdentity;

    fn from_str(written: &str) -> Result<Self, Self::Err> {
        let invalid = || InvalidFileIdentity(written.to_owned());
        let rest = written.strip_prefix("sha256:").ok_or_else(invalid)?;
        let (sha256, bytes) = rest.split_once(':').ok_or_else(invalid)?;
        let hex = sha256.len() == 64
            && sha256
                .bytes()
                .all(|digit| matches!(digit, b'0'..=b'9' | b'a'..=b'f'));
        if !hex {
            return Err(invalid());
        }
        Ok(Self {
            bytes: bytes.parse().map_err(|_| invalid())?,
            sha256: sha256.to_owned(),
        })
    }
}

/// 前の起動が残した、保存していない作業 1 つ (復旧用の記録 1 つ)。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Recoverable {
    /// 記録の名前。取り戻す・捨てる依頼に書く。
    pub journal: DocumentId,
    /// その作業をしていた文書のファイル。まだどこにも保存していなかった文書なら null。
    pub path: Option<String>,
    /// いま開いている文書の作業か (同じファイル。どちらもまだ保存していない文書なら、それも真)。
    pub current: bool,
    /// 記録のファイルの大きさ (バイト)。
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub bytes: u64,
    /// 記録に最後に書いた時刻 (1970-01-01 UTC からのミリ秒)。分からなければ、項目ごと出ない。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(type = "number", optional))]
    pub modified_ms: Option<u64>,
    /// この作業に入っている編集の依頼の数。記録が読めなければ、項目ごと出ない。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub edits: Option<EditCount>,
    /// 記録が読めないときの理由。読めない記録は取り戻せないが、捨てられる。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub problem: Option<String>,
}

/// 前の起動が残した作業に入っている、編集の依頼の数。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum EditCount {
    /// 少なくともこの数: 長い作業では、記録をいまの状態から始め直すことがあり、その前の編集は (中身は入っているが) 数えられない。
    AtLeast {
        #[cfg_attr(feature = "ts", ts(type = "number"))]
        count: u64,
    },
    /// 数えていない: 記録が大きいか、残っている記録が多く、起動のときに読む量の上限を超えた。取り戻すことも、捨てることもできる。
    Unknown,
}

/// `u64` を、JSON の 10 進の文字列として読み書きする ([`View::sequence`])。
mod decimal {
    use std::fmt::Display;

    use serde::{Deserialize, Deserializer, Serializer};

    /// 数を、その 10 進の表記で書く。
    pub(super) fn serialize<T: Display, S: Serializer>(
        value: &T,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        serializer.collect_str(value)
    }

    pub(super) fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<u64, D::Error> {
        let text = String::deserialize(deserializer)?;
        // 書くときと同じ形 (符号なし・先頭に 0 なし) だけを読む。同じ番号は、同じ文字列。
        let canonical = text == "0" || !text.starts_with(['0', '+']);
        text.parse().ok().filter(|_| canonical).ok_or_else(|| {
            serde::de::Error::custom(format!("not a decimal sequence number: {text:?}"))
        })
    }
}

/// CLI など、画面の外から来た操作をフロントエンドに知らせるイベント。
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct ExternalChange {
    #[cfg_attr(feature = "ts", ts(as = "View"))]
    pub view: Windowed,
    pub request: Request,
}

/// 依頼なしで守りの状態が変わったことを、画面に知らせるイベント (書き留めた編集の書き出しだけが失敗した、など)。
/// 変わったときに 1 度だけ届く。
///
/// `document` と `sequence` は、変わったのを見たときの [`View`] のもの。画面は、これより新しい表示が出ていれば使わない
/// (その表示が、あとの状態を運んできている)。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct ProtectionChange {
    pub document: DocumentId,
    #[serde(with = "decimal")]
    #[cfg_attr(feature = "ts", ts(type = "string"))]
    pub sequence: u64,
    pub protection: Protection,
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::thread;

    fn pair() -> (Lines, UnixStream) {
        let (ours, theirs) = UnixStream::pair().expect("pair");
        (Lines::new(ours), theirs)
    }

    #[test]
    fn lines_come_one_by_one_and_a_line_cut_short_is_not_a_line() {
        let (mut lines, mut app) = pair();
        app.write_all(b"one\ntwo\n\nthr").expect("write");
        let line = |text: &[u8]| Some(Received::Line(text.to_vec()));
        assert_eq!(lines.read_line(100, None).expect("read"), line(b"one"));
        assert_eq!(lines.read_line(100, None).expect("read"), line(b"two"));
        assert_eq!(lines.read_line(100, None).expect("read"), line(b""));
        // レビュー (#84): 行の途中で相手が閉じたものを、1 行として読んでいた。
        drop(app);
        assert_eq!(lines.read_line(100, None).expect("read"), None);
        let (mut lines, app) = pair();
        drop(app);
        assert_eq!(lines.read_line(100, None).expect("read"), None);
    }

    /// レビュー (#84): 版の答えを、長さの上限なしに読んでいた。
    #[test]
    fn a_line_longer_than_the_limit_is_given_up_without_reading_the_rest() {
        let (mut lines, mut app) = pair();
        let writer = thread::spawn(move || {
            // 読まれなくなったら、書き込みは止まるか失敗する。
            let _ = app.set_write_timeout(Some(Duration::from_millis(200)));
            let mut written = 0_usize;
            while written < 64 * 1024 * 1024 && app.write_all(&[b'x'; 4096]).is_ok() {
                written += 4096;
            }
            written
        });
        assert_eq!(
            lines.read_line(GREETING_BYTES, None).expect("read"),
            Some(Received::TooLong)
        );
        assert!(
            lines.buffer.len() <= GREETING_BYTES + 1,
            "{}",
            lines.buffer.len()
        );
        assert!(writer.join().expect("writer") < 64 * 1024 * 1024);
        // ちょうど上限の 1 行は読める。1 バイト長ければ、改行が届いていても読まない。
        for (len, fits) in [(8, true), (9, false)] {
            let (mut lines, mut app) = pair();
            app.write_all(&[&vec![b'x'; len][..], b"\n"].concat())
                .expect("write");
            let read = lines.read_line(8, None).expect("read");
            assert_eq!(matches!(read, Some(Received::Line(_))), fits, "{len}");
        }
    }

    /// レビュー (#84): 待つ時間は 1 度の読み込みごとだったので、細かく送り続ける相手を、いつまでも待った。
    #[test]
    fn trickled_bytes_do_not_extend_the_total_deadline() {
        let (mut lines, mut app) = pair();
        let writer = thread::spawn(move || {
            // 100 ms ごとに 1 バイト。改行は送らない。
            while app.write_all(b"x").is_ok() {
                thread::sleep(Duration::from_millis(100));
            }
        });
        let started = Instant::now();
        let deadline = started.checked_add(Duration::from_millis(450));
        let error = lines
            .read_line(GREETING_BYTES, deadline)
            .expect_err("期限を過ぎても読み続けた");
        assert!(
            matches!(
                error.kind(),
                io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock
            ),
            "{error}"
        );
        assert!(
            started.elapsed() < Duration::from_secs(2),
            "{:?}",
            started.elapsed()
        );
        assert!(lines.buffer.len() >= 2, "細かく届いていたはず");
        drop(lines);
        writer.join().expect("writer");
    }
}
