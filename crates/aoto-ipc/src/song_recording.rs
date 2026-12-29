//! 演奏を曲に録っていることと、その結果。

use aoto_core::{Beats, ClipId, Revision, TakeEnd, TrackId};
use serde::{Deserialize, Serialize};

use crate::DocumentId;

/// 演奏を曲に録っている。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct SongRecording {
    /// どの演奏か。アプリが起きてからの番号 (1 始まり)。
    pub turn: u32,
    /// 録り始めた拍。曲が動き出すのを待っているあいだは、項目ごと出ない。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub began: Option<f64>,
    /// いま終えたら曲に並ぶ、クリップの数 (鳴り続けているものは、まだ入らない)。
    pub clips: usize,
}

/// 演奏を曲に録った結果。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct SongRecorded {
    /// どの演奏か ([`SongRecording::turn`])。
    pub turn: u32,
    /// 録った文書。
    pub document: DocumentId,
    /// 終わった理由。
    pub end: TakeEnd,
    /// 録り始めた拍と、終えた拍。始まらないまま終わったら、どちらも null。
    pub from: Option<f64>,
    pub to: Option<f64>,
    /// 曲に置いた配置の数。0 なら、起動も停止もしなかった (止めただけなら、曲のその範囲が空いて、0)。
    pub placed: usize,
    /// そのうち、録っているあいだにスロットから消えたクリップを、鳴ったときの写しから置いた数。
    pub from_copies: usize,
    /// 置けなかった数: 1/16 拍より短い、トラックか音がもうない。
    pub left_out: usize,
    /// 曲が変わったか。変わっていれば、Undo 1 回で戻る。
    pub changed: bool,
    /// 終わったときの revision。[`View::revision`](crate::View::revision) がこれより進んでいたら、いま Undo で戻るのは、別の編集。
    pub revision: Revision,
    /// 曲に置けなかった理由。何も変わっていない。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub problem: Option<String>,
}

/// 拍を、JSON の数に。
#[must_use]
pub fn beats(at: Option<Beats>) -> Option<f64> {
    at.map(Beats::to_f64)
}

/// 録っている演奏の、曲に並ぶことになるもの。画面だけが受け取る。何か替わったときにだけ届く (鳴り続けているだけなら、届かない)。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct PerformanceChange {
    pub document: DocumentId,
    /// どの演奏か ([`SongRecording::turn`])。
    pub turn: u32,
    /// この演奏の、何番めの知らせか (1 始まり)。飛んでいたら、画面は全体を頼み直す。
    pub number: u32,
    /// 全体か。違えば、`tracks` は前の知らせから替わったトラックだけ。
    pub whole: bool,
    pub tracks: Vec<PerformedTrack>,
}

/// 演奏したトラック 1 本の、いまのすべて。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct PerformedTrack {
    pub track: TrackId,
    /// もう終わった区間。始まりの順で、重ならない。
    pub spans: Vec<PerformedSpan>,
    /// いま鳴っているもの (か、止めてあること)。終わりは再生位置。曲を鳴らしていれば、項目ごと出ない。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub now: Option<PerformedNow>,
}

/// 曲の `[start, end)` 拍。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct PerformedSpan {
    pub start: f64,
    pub end: f64,
    /// 鳴っていたクリップ。止めてあった (曲のそこが空く) なら null。
    pub clip: Option<ClipId>,
}

/// `start` 拍から鳴り続けているもの。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct PerformedNow {
    pub start: f64,
    pub clip: Option<ClipId>,
}
