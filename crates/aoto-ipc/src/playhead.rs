//! 再生位置の知らせ。アプリが、依頼に答えるたびに添える ([`crate::View::playhead`]、CLI への応答の `playhead`)。
//!
//! 位置のための通信は、これだけ: フレームごと・拍ごとの知らせはない。画面は、受け取った位置と時刻から、
//! テンポとループの範囲で先を求めて描く (`apps/desktop/src/logic/playhead.ts`)。

use aoto_core::{BarBeatTick, Beats, Project, Runtime};
use serde::{Deserialize, Serialize};

/// ある時点の再生位置。
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Playhead {
    /// 曲の頭からの拍 (0 が頭)。
    pub beats: f64,
    /// 同じ位置を、いまの拍子の 小節:拍:tick で (小節と拍は 1 始まり)。
    pub position: BarBeatTick,
    /// 曲が動いているか。再生を頼んであっても、カウントインを数えているあいだと、音声の流れがないあいだは、動いていない。
    pub rolling: bool,
    /// カウントインを数えているか。
    pub counting_in: bool,
    /// この位置を読んだ時刻 (アプリの起動からのミリ秒)。音声スレッドが書いた位置を読んだときだけ付く。
    /// 付いていなければ、位置は「命じた位置」(`runtime.transport.position`) で、時刻から先を求めない。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(type = "number", optional))]
    pub at_ms: Option<u64>,
}

/// 音声スレッドが書いた位置を、制御側が読んだもの。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Heard {
    /// 次に書くブロックの先頭の位置 (tick 未満は切り捨て)。
    pub position: Beats,
    pub rolling: bool,
    pub counting_in: bool,
    /// 読んだ時刻 (アプリの起動からのミリ秒)。
    pub at_ms: u64,
}

impl Playhead {
    /// 曲の頭で、止まっている (時刻なし)。
    pub const AT_START: Self = Self {
        beats: 0.0,
        position: BarBeatTick {
            bar: 1,
            beat: 1,
            tick: 0,
        },
        rolling: false,
        counting_in: false,
        at_ms: None,
    };

    /// `project` の拍子で書いた再生位置。`heard` (音声スレッドが書いた位置) がなければ、`runtime` の命じた位置。
    #[must_use]
    pub fn of(project: &Project, runtime: &Runtime, heard: Option<Heard>) -> Self {
        let transport = runtime.transport();
        let position = heard.map_or(transport.position(), |heard| heard.position);
        Self {
            beats: position.to_f64(),
            position: BarBeatTick::of(position, project.transport.time_signature),
            rolling: heard.map_or(transport.playing(), |heard| heard.rolling),
            counting_in: heard.is_some_and(|heard| heard.counting_in),
            at_ms: heard.map(|heard| heard.at_ms),
        }
    }
}
