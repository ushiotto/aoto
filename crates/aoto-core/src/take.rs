//! 録音の語彙: テイク 1 本が、どこからどこまでで、何が欠けているか。
//!
//! ここにあるのは値だけ。決めるのは、エンジン ([`RecordEdge`] を出す) と `aoto-recording` (入力のフレームに直す)。書き留めるのは
//! `aoto-file` の `takes`。この 3 つが同じ言葉で話すので、いちばん下の層に置く。

use serde::{Deserialize, Serialize};

use crate::{Beats, SampleFrame};

/// 録音が、出力のどのフレームで始まり、折り返し、終わったか。エンジンが、起きたフレームちょうどで出す。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RecordEdge {
    /// 出力の流れのフレーム ([`crate::SampleFrame`]。エンジンが書いた数)。
    pub frame: SampleFrame,
    /// 音がマスターを出るまでの遅れ (フレーム)。`frame` の拍は、これだけ遅れて聞こえる。区間が始まる印では、その区間のもの。
    /// 閉じるだけの印では、閉じた区間が始まったときのもの (途中で遅れが変わっても、区間の長さは、鳴らしたフレームの数)。
    pub latency: u32,
    /// ここで閉じた区間の、終わりの拍。
    pub closed: Option<Beats>,
    /// 閉じた区間が、ループかパンチの、頭から終わりまでか。
    pub complete: bool,
    /// ここから始まる区間の、頭の拍。
    pub opened: Option<Beats>,
    /// 録音が終わったなら、その理由。これより後の印はない。
    pub end: Option<TakeEnd>,
}

/// 録音が終わった理由。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum TakeEnd {
    /// 終えるよう頼まれた。
    Asked,
    /// パンチの終わりに来た。
    PunchedOut,
    /// 曲を止めた。
    TransportStopped,
    /// 曲の位置を動かした。
    Moved,
    /// 別の文書を開いた (新規も)。
    DocumentReplaced,
    /// 出力の流れが止まった (デバイスが抜けた、設定を変えた)。位置を決める時計がなくなるので、そこで終わる。
    OutputLost,
    /// 入力の流れが止まった。
    InputLost,
    /// 書けなかった (ディスクがいっぱい、など)。
    WriteFailed,
    /// 1 本の長さの上限 (取り込める音声ファイルの大きさ) に来た。
    TooLong,
    /// 1 度に鳴らしたところに、境が多すぎた (エンジンの印の置き場より多い)。
    Crowded,
    /// 演奏を曲に録っていて、曲の配置かクリップの中身の数の上限に来た。
    SongFull,
    /// 弾いた音を重ねていたクリップが鳴りやんだ (止めた、別のクリップに替わった、消した)。
    ClipLeft,
    /// クリップ 1 つに入るノートの数の上限に来た。
    ClipFull,
    /// アプリを終えた。
    Quit,
}

impl TakeEnd {
    /// JSON に書かれる名前。
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Asked => "asked",
            Self::PunchedOut => "punched_out",
            Self::TransportStopped => "transport_stopped",
            Self::Moved => "moved",
            Self::DocumentReplaced => "document_replaced",
            Self::OutputLost => "output_lost",
            Self::InputLost => "input_lost",
            Self::WriteFailed => "write_failed",
            Self::TooLong => "too_long",
            Self::Crowded => "crowded",
            Self::SongFull => "song_full",
            Self::ClipLeft => "clip_left",
            Self::ClipFull => "clip_full",
            Self::Quit => "quit",
        }
    }
}

/// 欠けた理由。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum GapReason {
    /// 書くのが追いつかず、受け取れなかった。
    Overrun,
    /// デバイスが渡してこなかった (入力の時刻が跳んだ)。
    Device,
    /// 録音の頭が、残してあった音より前だった。
    Early,
    /// 入力が、終わりまで届かなかった。
    Cut,
}

/// テイクの中の、音が欠けているところ。[`GapReason::Cut`] のほかは、同じ長さの無音で埋めてある (後ろの音はずれない)。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(deny_unknown_fields)]
pub struct TakeGap {
    /// テイクの頭からのフレーム。
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub at: u64,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub frames: u64,
    pub why: GapReason,
}

impl TakeGap {
    /// `gaps` のうしろに足す。すぐ前と同じ理由で続いているなら、1 つにまとめる (欠けは、届くたびに少しずつ分かるので)。
    pub fn append(self, gaps: &mut Vec<Self>) {
        match gaps.last_mut() {
            Some(last) if last.why == self.why && last.at + last.frames == self.at => {
                last.frames += self.frames;
            }
            _ => gaps.push(self),
        }
    }
}

/// 録音の 1 周: ループの 1 周か、パンチの 1 回。どちらもなければ、テイクの全部。
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(deny_unknown_fields)]
pub struct TakeTurn {
    /// 何周めか (1 から)。
    pub number: u32,
    /// テイクの頭からのフレーム。周の長さが拍で同じでも、フレームでは 1 つ違うことがあるので、かけ算では求まらない。
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub start: u64,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub frames: u64,
    /// 長さ (拍)。
    pub beats: f64,
    /// 終わりまで録れたか (途中で止めた周は偽)。
    pub complete: bool,
}

impl TakeTurn {
    /// テイクが `frames` フレームしか残らなかったときの周: 途中で切れた周は短くして、終わりまで録れたとは言わない。
    /// 1 フレームも残らない周は、消える。
    ///
    /// 拍は、フレームの割合で短くする。途中でテンポの変わった周では、正しくない: 周が曲のどこで録られたかも、そのときのテンポも、テイクは
    /// 持っていない。違うのは、その周から作るクリップの長さだけで、音は、録れたまま残る。
    pub fn cut(turns: &mut Vec<Self>, frames: u64) {
        turns.retain_mut(|turn| {
            let kept = turn.frames.min(frames.saturating_sub(turn.start));
            if kept < turn.frames {
                turn.beats *= kept as f64 / turn.frames as f64;
                turn.frames = kept;
                turn.complete = false;
            }
            kept > 0
        });
    }

    /// クリップにする周: 終わりまで録れた最後の周。1 つもなければ、いちばん長い周。
    #[must_use]
    pub fn pick(turns: &[Self]) -> Option<Self> {
        let complete = turns.iter().rfind(|turn| turn.complete);
        complete
            .or(turns.iter().max_by_key(|turn| turn.frames))
            .copied()
    }
}

/// 終わったテイクについて、分かっていること。
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(deny_unknown_fields)]
pub struct TakeSummary {
    pub end: TakeEnd,
    /// 周の数。
    pub turns: u32,
    /// クリップにする周 ([`TakeTurn::pick`])。
    pub clip: Option<TakeTurn>,
    /// 頭の位置を、出力と入力の時刻から決めたか。偽なら、デバイスが時刻を言わないので、届いた順から見積もった。
    pub timed: bool,
    /// 入力の時計が、出力の時計よりどれだけ進んだか (テイクの終わりで、入力のフレーム)。測れなければ null。
    #[cfg_attr(feature = "ts", ts(type = "number | null"))]
    pub slip_frames: Option<i64>,
    /// `slip_frames` が、知らせる境 (1 ミリ秒) を超えたか。aoto は、直さずに知らせる。
    pub drifted: bool,
    /// すべてのサンプルが、ちょうど 0 だったか。マイクが許可されていないと、macOS は無音を渡す。
    pub silent: bool,
}
