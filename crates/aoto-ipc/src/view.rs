//! 画面が描くもの。

use aoto_core::{Aftermath, Clip, RefusedAdd, RefusedKeys, RefusedRoutes, Revision, Runtime};
use serde::Serialize;

use crate::decimal;
use crate::omitted::is_zero;
use crate::{
    AssetReport, AssetState, AudioReport, BounceReport, ClipTempo, DocumentId, ExportReport,
    Imported, Job, JobId, KeyReport, LeftBehind, LineDetail, LongSounds, MidiListing, MidiPlaced,
    MidiWritten, NotReopened, NoteRecorded, NoteRecording, OnScreen, Playhead, PresetReport,
    Protection, Recording, Recoverable, RecoveredWork, Reduction, Request, ResultOf, SampleOutline,
    SampleState, Saving, SliceReport, SongRecorded, SongRecording, SoundReport, TableCutReport,
    TableOutline, TakeList, TakeResult, Windowed,
};

#[cfg(doc)]
use crate::{Expected, FilesSeen, JobChange};
#[cfg(doc)]
use aoto_core::Project;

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
    #[cfg_attr(feature = "ts", ts(as = "crate::ProjectSummary"))]
    pub project: OnScreen,
    /// `project` の revision。成功した編集 1 つごとに増える (`aoto_core::Session::revision`)。
    /// 再生 (起動・停止) では増えない。そちらは `runtime.revision` が数える。
    pub revision: Revision,
    /// 何が鳴っているか。
    pub runtime: Runtime,
    /// 再生位置 (この答えを作ったときのもの)。画面は、ここから先を自分で進める。
    pub playhead: Playhead,
    /// コンプレッサーとリミッターが、いま下げている量 (この表示を作ったとき)。画面は、動き続ける値を [`Request::Meters`] と同じ
    /// ものから読むので、これは使わない。1 つもないか、音声の流れを持たないか、
    /// 書き込みと重なって、まだ 1 度も読めていなければ、項目ごと出ない。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<Reduction>>", optional))]
    pub reductions: Vec<Reduction>,
    /// 鳴らしながら少しずつ読む音の、うまくいっていないこと (この表示を作ったとき)。画面は、変わるたびに届く [`AudioStatus`](crate::AudioStatus)
    /// から読むので、これは使わない。なければ、項目ごと出ない。
    #[serde(default, skip_serializing_if = "LongSounds::is_calm")]
    #[cfg_attr(feature = "ts", ts(as = "Option<LongSounds>", optional))]
    pub long_sounds: LongSounds,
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
    /// 起動のときに開き直せなかった、前回のプロジェクト。別の文書に替わるか、保存するまで出る。なければ、項目ごと出ない。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub not_reopened: Option<NotReopened>,
    /// 音声の依頼 (`audio_*`) への答え。ほかの依頼への答えには無い (描くものではなく、頼んだ側が受け取るもの。
    /// 通し番号が同じ表示は、これを除いて同じ中身)。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub audio: Option<AudioReport>,
    /// 使っている音声ファイルの状態 (`project.assets` と同じ順)。
    /// 答えるたびにディスクを見るので、通し番号が同じでも、外でファイルが動かされれば変わる。
    ///
    /// JSON では、`asset_folder`・`asset_help` と一緒に `on_disk` ([`crate::OnDisk`]) になる。書くのは [`Windowed`]: ここからは書かない。
    /// 音声ファイルを使っていなければ、項目ごと出ない。
    #[serde(skip_serializing)]
    #[cfg_attr(
        feature = "ts",
        ts(rename = "on_disk", as = "Option<crate::OnDisk>", optional)
    )]
    pub assets: Vec<AssetState>,
    /// 音声ファイルを使っているとき: そのフォルダ。
    #[serde(skip_serializing)]
    #[cfg_attr(feature = "ts", ts(skip))]
    pub asset_folder: Option<String>,
    /// 使っている音と、ウェーブテーブルの表 (`project.assets` と同じ順) の、読み込みの状態。`ready` のほかは、そのトラックは鳴らない。
    /// `asset_files` はファイルが**いま**どう見えるか、こちらは鳴らす側が何を持っているか: 読み込んだあとにファイルがなくなっても、
    /// 鳴りつづける。使っている音がないか、音を読み込まないアプリなら、項目ごと出ない。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<SampleState>>", optional))]
    pub samples: Vec<SampleState>,
    /// `sample_outline` の答え: 波形の絵。ほかの依頼への答えには無い (どの答えにも添えるには、大きい)。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub sample_outline: Option<Box<SampleOutline>>,
    /// `table_outline` の答え: 表の、並んだ波形の絵。ほかの依頼への答えには無い。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub table_outline: Option<Box<TableOutline>>,
    /// `clip_tempo` の答え: クリップの音の、推定したテンポ。ほかの依頼への答えには無い。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub clip_tempo: Option<Box<ClipTempo>>,
    /// `clip_detail` の答え: クリップ 1 つの中身。ほかの依頼への答えには無い。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub clip_detail: Option<Box<Clip>>,
    /// `line_detail` の答え: 曲の時間の線 1 つ。ほかの依頼への答えには無い。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub line_detail: Option<Box<LineDetail>>,
    /// 足りない音声ファイルがあるとき: 探したフォルダと、戻し方。JSON では `on_disk` の中。
    #[serde(skip_serializing)]
    #[cfg_attr(feature = "ts", ts(skip))]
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
    /// 弾いた音をノートに録っている。どの答えにも出る。なければ、項目ごと出ない。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub note_recording: Option<NoteRecording>,
    /// このアプリで最後に、弾いた音をノートに録った結果。どの答えにも出る。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub note_recorded: Option<Box<NoteRecorded>>,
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
    /// キーの依頼 (`keys_*`) の答え。ほかの依頼への答えには無い。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub keys: Option<Box<KeyReport>>,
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
    /// いまの文書の、長びいている保存 (ドライブが答えないのかもしれない)。待つか、`job_cancel` にこの `job` を書いてやめるか、別の場所に
    /// 保存する。どの答えにも出る。なければ、項目ごと出ない。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub saving: Option<Saving>,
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
    /// 終わった `table_cut` の結果。ほかの依頼への答えには無い。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub table_cut: Option<Box<TableCutReport>>,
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

/// 答えのうち、アプリの錠を放してから分かるもの。[`View`] の同じ名前の項目に入る。
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Looked {
    /// アプリが始まってから何回めに見たものか ([`FilesSeen::look`])。見ていなければ `None`。
    pub look: Option<u64>,
    pub assets: Vec<AssetState>,
    pub asset_folder: Option<String>,
    pub asset_help: Option<String>,
    pub sample_outline: Option<Box<SampleOutline>>,
    pub table_outline: Option<Box<TableOutline>>,
    pub clip_tempo: Option<Box<ClipTempo>>,
}

impl View {
    /// 錠を放してから分かったものを入れる。
    pub fn fill(&mut self, looked: Looked) {
        let Looked {
            look: _,
            assets,
            asset_folder,
            asset_help,
            sample_outline,
            table_outline,
            clip_tempo,
        } = looked;
        self.assets = assets;
        self.asset_folder = asset_folder;
        self.asset_help = asset_help;
        self.sample_outline = sample_outline;
        self.table_outline = table_outline;
        // 仕事の答え (少しずつ読む音) は、もう入っている。
        self.clip_tempo = clip_tempo.or_else(|| self.clip_tempo.take());
    }
}

/// 読み込んだ音を見る依頼 (`sample_outline`、`table_outline`、`clip_tempo`) への、画面への答え。表示 ([`View`]) の全体は付けない: 音の多い曲を開くと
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
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub table_outline: Option<Box<TableOutline>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub clip_tempo: Option<Box<ClipTempo>>,
}

impl From<View> for ReadAnswer {
    fn from(view: View) -> Self {
        Self {
            document: view.document,
            revision: view.revision,
            sample_outline: view.sample_outline,
            table_outline: view.table_outline,
            clip_tempo: view.clip_tempo,
        }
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
