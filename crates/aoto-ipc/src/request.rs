//! アプリに頼めることのすべて ([`Request`])。何を変える依頼かは、`class` が選ぶ。

mod class;

use std::path::PathBuf;

use aoto_core::{
    AssetRef, ChainPlace, ClipRef, Command, DeviceRef, HostRef, LineTargetRef, MapTargetRef,
    PadRef, RackRef, SceneRef, TrackRef,
};
use serde::{Deserialize, Serialize};

use crate::omitted::is_false;
use crate::{
    AudioChange, BounceOrder, DocumentId, Expected, ExportOrder, FileIdentity, HandGrip, HandMove,
    JobId, MidiExportOrder, MidiInputs, MidiOrder, OutlinePart, PresetSeen, PreviewChange,
    SeveralOrder, SliceBy, SliceOrder, SoundCursor, SoundQuery, SoundSeen, TableCutOrder,
};

pub use class::RequestClass;

#[cfg(doc)]
use crate::{
    AudioRefusalReason, AudioStatus, Failure, LiveLoudness, Meters, MidiStatus, Monitoring,
    PresetDone, PresetEntry, PreviewSettings, PreviewState, ProjectSummary, SongRecording,
    SoundEntry, SoundPage, SoundReport, Spread, TakeFate, View,
};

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
    /// ウェーブテーブルの表にする (`track_set_table`)。トラックの音源はウェーブテーブルに替わり、前の表もこれに替わる。長さが合わなければ断る。
    Table { track: TrackRef },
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
    /// ウェーブテーブルの表にしている音声ファイルの、並んだ波形の絵を返す ([`View::table_outline`])。何も変えない。
    /// まだ読み込めていない・どのトラックの表でもないファイルなら、断る ([`View::samples`] に、`form` が `table` で `ready` のものだけにある)。
    TableOutline { asset: AssetRef },
    /// クリップ 1 つの中身の全部 (ノートか音、エンベロープ、起動の設定) を返す ([`View::clip_detail`])。何も変えない。
    /// 画面に渡る表示には、クリップの要約だけが並ぶ ([`ProjectSummary`]) ので、画面は、開いたクリップの中身を、これで読む。
    ClipDetail { track: TrackRef, scene: ClipRef },
    /// オーディオクリップの鳴らす区間を聞いて、テンポと 1 拍めを推定する ([`View::clip_tempo`])。言うだけで、何も変えない。
    ///
    /// まるごと読み込んである音なら、すぐに答える。鳴らしながら少しずつ読む音なら、ファイルを読む仕事になり ([`View::read`])、代わり方も
    /// やめ方も [`Request::SoundTempo`] と同じ: 列も同じなので、新しい頼みは、前の頼みに代わる。聞くのは、区間の頭から
    /// [`MOST_HEARD_SECONDS`](crate::MOST_HEARD_SECONDS) 秒まで。
    ///
    /// 使うときは `clip_set_warp_tempo` と、場所が分かっていれば `clip_set_start` を、1 つにまとめて送る。
    ClipTempo { track: TrackRef, scene: ClipRef },
    /// 曲の時間の線 ([`aoto_core::Track::lines`]、[`aoto_core::Master::lines`]) 1 つの、点の全部を返す ([`View::line_detail`])。何も変えない。画面に渡る表示には、
    /// 先と点の数だけが並ぶので、画面は、開いた線の点を、これで読む。
    LineDetail {
        track: HostRef,
        target: LineTargetRef,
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
    ///
    /// 音源のトラックなら、マイクは開かず、**弾いた音をノートに録る** ([`View::note_recording`]): 空のスロットなら新しいクリップ (いつ始めて
    /// 終えるかは、同じ)、ノートのクリップがあれば、それが鳴っているあいだ重ねる。`quantize` があれば、始まりをその格子に寄せる。
    RecordStart {
        slot: SlotRef,
        /// 弾いた音の始まりを寄せる格子。書かなければ、弾いたまま。オーディオトラックに付けたら断る。
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        quantize: Option<aoto_core::QuantizeGrid>,
        #[serde(flatten)]
        expected: Expected,
    },
    /// 録音を終える。次の起動の境界 (まだ始まっていなければ、すぐ) で終わり、クリップになる。答えたときには、まだ終わっていない。
    /// 録音していなければ、断る。`take` を書けば、終えるのは、そのテイクの録音だけ: それがもう終わっていて、別の録音が進んで
    /// いるなら、断る (遅れて届いた依頼が、頼んだ人の見ていない録音を切らない)。書かなければ、入力の録音も、弾いた音の録音も終える。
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
    ///
    /// `lap` は、クリップが鳴らす周の番号 ([`crate::StoredTake::laps`]。1 から)。なければ、終わりまで録れた最後の周。どの周でも、入るのは
    /// テイクの全部の音で、変わるのはクリップの区間と長さだけ。その番号の周がなければ断る。
    TakeRecover {
        take: String,
        slot: SlotRef,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        lap: Option<u32>,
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
    /// 見つけた音のテンポと 1 拍めを推定する ([`SoundReport::tempo`])。言うだけで、何も変えない。分からないことは、誤りではない。
    ///
    /// 読み方も、代わり方も、控えも [`Request::SoundOutline`] と同じで、列も同じ: 新しい頼みは、どちらの種類でも、前の頼みに代わる。
    /// 絵と別に頼むのは、一緒に作ると絵が遅くなるから。
    SoundTempo { path: PathBuf, seen: SoundSeen },
    /// 音を WAV に書き出す。書くのは、頼まれたときのプロジェクトの音: 書いているあいだに編集しても、変わらない。文書は変わらない。
    ///
    /// ほかのどの仕事とも、再生とも並んで進む仕事になる ([`View::export`])。結果は [`View::exported`]。1 度に 1 つで、前のものが
    /// 進んでいれば断る ([`Failure::JobRunning`])。やめるときは、名前を書く ([`Request::JobCancel`])。
    ///
    /// 隣に書いてから置き換えるので、やめても、失敗しても、前のファイルはそのまま残る。
    Export { order: ExportOrder },
    /// トラックの音を、デバイスチェーンを出たところ (ストリップの前) で書き出し、アセットにして、新しいオーディオトラックで鳴らす。
    ///
    /// 新しいトラックは、もとのストリップ・行き先・センドと、それを動かす線と LFO を写す。もとのトラックは、オフにして残すか、消す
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
    /// 音から波形を切って、ウェーブテーブルの表にする。
    ///
    /// 範囲に等間隔に置いたところから 1 周期ずつ切り、2,048 フレームに伸ばして並べた、新しい音声ファイルを作る。ファイルを足すことと、トラックの表に
    /// 選ぶこと (音源も替わる) は 1 つの編集で、Undo 1 回で戻る (書いたファイルは残る)。もとの音は変わらない。どこを切ったかは、文書に残らない。
    ///
    /// 音声ファイルの仕事になる ([`View::job`])。結果は [`View::table_cut`]。[`TableCutOrder::dry_run`] なら、切るところを答えるだけ。
    TableCut {
        order: TableCutOrder,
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
    /// 音を読み込んでいなくても鳴る (ファイルから、そこだけを読む)。読むのは、答えたあと: 音のファイルやフォルダがなければ、試し聞きの状態
    /// ([`crate::PreviewSound::state`]) に出る。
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
    /// 曲に合わせる設定 ([`PreviewSettings::follow_tempo`]) で、曲が動いていれば、曲の次の境界を待つ ([`PreviewState::Waiting`])。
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
    /// 画面のキーの割り当てを並べる ([`View::keys`])。割り当ては、プロジェクトの外のファイルにあり、アプリと CLI が同じものを読む。
    Keys,
    /// 操作 `operation` のキーを `keys` にする (空なら、キーなし)。プロジェクトにも Undo にも入らない。
    ///
    /// 同じ場所でほかの操作が持っているキーは断る ([`crate::AppReason::KeyTaken`])。`take` なら、そこから外して付ける: どちらの操作も、
    /// ファイルを 1 度書くだけで替わる。
    KeysSet {
        operation: String,
        keys: Vec<String>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        #[cfg_attr(feature = "ts", ts(as = "Option<bool>", optional))]
        take: bool,
        #[serde(flatten)]
        expected: Expected,
    },
    /// 操作のキーを既定に戻す。`operation` がなければ、すべて: それだけは、ファイルが読めなくても通り、前のファイルを別の名前で残す。
    KeysReset {
        operation: Option<String>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        #[cfg_attr(feature = "ts", ts(as = "Option<bool>", optional))]
        take: bool,
        #[serde(flatten)]
        expected: Expected,
    },
}
