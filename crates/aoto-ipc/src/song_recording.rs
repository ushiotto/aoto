//! 演奏を曲に録っていることと、その結果。

use aoto_core::{Beats, ClipId, CommandError, Host, LineTarget, Revision, TakeEnd, TrackId};
use serde::{Deserialize, Serialize};

use crate::{DocumentId, MacroWritten};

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
    /// 手が触った値の数 (曲の線にできるもの)。マクロは、先がいくつでも 1 つ。
    pub knobs: usize,
    /// パンチを入れて始めたら、曲に並ぶ範囲。始めたときのもので、あとで動かしても変わらない。入れていなければ、項目ごと出ない。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub punch: Option<PunchedRange>,
}

/// 曲の `[start, end)` (拍)。
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct PunchedRange {
    pub start: f64,
    pub end: f64,
}

/// 演奏のあいだに手が動かしたのに、曲の線にならなかった (か、途中までになった) 値。つまみの値は、どれも、手が置いたところ。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct KnobLeftOut {
    pub track: Host<TrackId>,
    pub target: LineTarget,
    pub reason: KnobLeftOutReason,
    /// どの値が、なぜ、どうすればよいか (英語)。
    pub message: String,
}

/// [`KnobLeftOut`] の理由。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum KnobLeftOutReason {
    /// そこで鳴るクリップが、同じ値の線を自分で持っている。曲の線より、そちらが勝つ。クリップに書くには、書くことにする (`envelope-arm`)。
    /// ほかのところで動かしたぶんは、書いてある。
    ClipLine,
    /// 時間で動かせない値。
    NotAutomatable,
    /// トラック 1 本の曲の線が、もう上限の数だけある。
    TooManyLines,
    /// 点が上限に届いた。そこまでは書いた。
    TooManyPoints,
    /// 文書の全体のノートと点が、上限に届く。この線は、どこも書いていない。
    DocumentFull,
    /// 並べるときには、トラックか、つまみがなくなっていた。
    Gone,
    /// 線は書いた。前には線がなかったので、パンチの範囲の外では、触る前の値のまま: 曲を鳴らすと、つまみは、手が置いたところから、そこへ戻る。
    OutsidePunch,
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
    /// 手の動きを書いた、曲の線の数。マクロの線は 1 本で、先は数えない。
    pub knobs: usize,
    /// ならなかったもの。なければ、項目ごと出ない。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<KnobLeftOut>>", optional))]
    pub knobs_left_out: Vec<KnobLeftOut>,
    /// 曲の線になったマクロ。なければ、項目ごと出ない。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<MacroWritten>>", optional))]
    pub macros: Vec<MacroWritten>,
    /// 曲が変わったか。変わっていれば、Undo 1 回で戻る。
    pub changed: bool,
    /// 終わったときの revision。[`View::revision`](crate::View::revision) がこれより進んでいたら、いま Undo で戻るのは、別の編集。
    pub revision: Revision,
    /// 曲に置けなかった理由。何も変わっていない。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub problem: Option<String>,
    /// 並べられなかった理由の、データ。`problem` は、これを英語にしたもの。コマンドの断りでなければ、項目ごと出ない。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub why: Option<Box<CommandError>>,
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
