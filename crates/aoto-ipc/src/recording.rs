//! 入力の録音: いまの録音、終わったテイクがどうなったか、置いてあるテイクの一覧。
//!
//! ここにあるのは型だけ。録音 1 回の始まりから終わりまでを持つのは `aoto_app::recording`。

use aoto_core::{ClipId, SceneId, TakeGap, TakeSummary, TakeTurn, TrackId};
use serde::{Deserialize, Serialize};

use crate::{AudioRefusal, DocumentId};

/// 録音のいま。上から下へ進み、戻らない。録音していなければ、録音の項目 ([`crate::View::recording`]) ごとない。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum RecordState {
    /// 入力を開いている。まだ音は届いていない (macOS が、マイクを使ってよいかを尋ねていることもある)。
    Opening,
    /// 入力は届いている。始まる境を待っている (曲が止まっていれば、動き出すまで)。
    Waiting,
    Recording,
    /// 終わりが決まって、残りの音を書いている。
    Finishing,
    /// 録り終えた音を、プロジェクトに入れている。
    Publishing,
}

/// 進んでいる録音。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Recording {
    /// テイクの名前。
    pub take: String,
    pub state: RecordState,
    /// 頼まれた文書。いまの文書と違えば (途中で別の文書を開いた)、クリップは入らず、テイクだけが残る。
    pub document: DocumentId,
    pub track: TrackId,
    pub scene: SceneId,
    pub sample_rate: u32,
    pub channels: u16,
    /// ディスクに届いたと確かめたフレーム数。いま落ちても、ここまでは残る。
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub frames: u64,
}

/// 進んでいる録音が変わったことを、画面に知らせるイベント。依頼の答え ([`crate::View`]) と前後して届くので、どちらが新しいかを
/// 決められるよう、通し番号も持つ。番号が同じなら、違うのは、録音の進み (`state` と `frames`) だけ。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct RecordingChange {
    pub document: DocumentId,
    #[serde(with = "crate::decimal")]
    #[cfg_attr(feature = "ts", ts(type = "string"))]
    pub sequence: u64,
    /// いま進んでいる録音。なければ、項目ごと出ない。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub recording: Option<Recording>,
    /// 最後に終わった録音の結果 ([`crate::View::take`])。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub take: Option<Box<TakeResult>>,
}

#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde が、参照を渡す関数を求める"
)]
const fn is_zero(count: &u32) -> bool {
    *count == 0
}

/// テイクをクリップにできなかった理由の種類。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum KeptReason {
    /// スロットに、ほかのクリップがある。
    SlotTaken,
    /// トラックが消えた。
    TrackGone,
    /// シーンが消えた。
    SceneGone,
    /// 別の文書を開いた。
    OtherDocument,
    /// アプリを終えるところだった。
    Quitting,
    /// 入れている途中で、やめるよう頼まれた。
    Cancelled,
    /// そのほか (ディスクに書けない、アセットがいっぱい、など)。中身は `why`。
    Failed,
}

/// 録り終えたテイクの行き先。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum TakeFate {
    /// 1 フレームも録らずに終わった。テイクはない。
    Nothing,
    /// スロットにクリップとして入った。
    Placed { clip: ClipId },
    /// クリップにはならなかった。テイクは置き場にあり、`take_recover` で、空いているスロットに入れられる。
    Kept {
        reason: KeptReason,
        /// 入れるはずだったトラックとシーンの名前。
        track: String,
        scene: String,
        /// 理由の文。
        why: String,
        /// CLI で、次にすること。
        next: String,
    },
}

/// 終わった録音の結果。行き先が決まってから、テイクの名前で覚える。そのあと変わるのは、残したテイクを、あとからクリップにしたときだけ。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct TakeResult {
    pub take: String,
    pub fate: TakeFate,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub frames: u64,
    pub sample_rate: u32,
    /// 終わった理由、周、時計のずれ、無音だったか。録っていなければ null。
    pub summary: Option<TakeSummary>,
    /// 欠けたところ。
    pub gaps: Vec<TakeGap>,
    /// 入力の流れが「取りこぼした」と知らせた回数。長さは言わないので、`gaps` に出ない短い欠けがあるかもしれない。
    #[serde(default, skip_serializing_if = "is_zero")]
    #[cfg_attr(feature = "ts", ts(as = "Option<u32>", optional))]
    pub xruns: u32,
    /// 書けなかった理由。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub trouble: Option<String>,
    /// 音が来ていなかった (`summary` の `silent`) ときに、見るところ。画面は、同じことを自分の言葉で書く。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub silence: Option<String>,
    /// 入力を使えなかったなら、その理由 (`permission_denied` など)。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub refusal: Option<AudioRefusal>,
}

/// 置いてあるテイクの状態。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum StoredTakeState {
    /// いま録っている。
    Recording,
    /// 録っている途中で、アプリが落ちた。使えるのは、`frames` まで。
    Interrupted,
    Finished,
    /// プロジェクトに 1 度入った。音は残っているので、もう 1 度入れられる。
    Published,
    /// 捨てると頼まれたが、消し終えていない。もう 1 度 `take_discard` すると消える。
    Abandoned,
}

/// 置いてあるテイク 1 つ。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct StoredTake {
    pub take: String,
    pub state: StoredTakeState,
    /// 録ったときの文書のファイル (保存していなければ null)、トラックとシーンの名前。
    pub path: Option<String>,
    pub track_name: String,
    pub scene_name: String,
    /// 頼まれた時刻 (UNIX 時間のミリ秒)。
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub started_ms: u64,
    pub sample_rate: u32,
    pub channels: u16,
    /// 使えるフレーム数。
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub frames: u64,
    pub gaps: Vec<TakeGap>,
    /// 記録が欠けていて、`gaps` のほかにも無音で埋めたところがあるかもしれない。
    pub unexplained: bool,
    pub summary: Option<TakeSummary>,
    /// 周 (ループの 1 周か、パンチの 1 回) の全部。どれをクリップにするかは [`crate::Request::TakeRecover`] の `lap` で選ぶ。
    /// 途中で落ちたテイクでは、分からないので空。
    pub laps: Vec<TakeTurn>,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub bytes: u64,
}

/// 読めなかったテイク。中身には触っていない。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct UnreadableTake {
    pub take: String,
    pub problem: String,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub bytes: u64,
}

/// `take_list` の答え。
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct TakeList {
    /// 頼まれた時刻の順。
    pub takes: Vec<StoredTake>,
    pub unreadable: Vec<UnreadableTake>,
    /// ディスクの上の大きさの合計。aoto は、頼まれるまで消さない。
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub bytes: u64,
}
