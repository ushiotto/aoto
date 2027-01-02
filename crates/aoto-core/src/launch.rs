//! クリップの起動の決まり: いつ始まるか (クオンタイズ)、もう一度押すとどうなるか (モード)、シーンの空きスロットの扱い。
//!
//! どれもプロジェクトのデータ (編集のコマンドで変え、Undo でき、保存される)。起動や停止の依頼そのものは
//! 再生の状態で、ここにはない ([`crate::Runtime`])。

use serde::{Deserialize, Serialize};

use crate::follow::FollowAction;
use crate::ids::ClipId;
use crate::time::{Beats, Grid};

/// 鳴っているクリップの頭が、曲のどこにあるか (tick)。クリップの中の位置は `曲の拍 - 頭` で、クリップの長さごとに回る。
///
/// トランスポートのループを折り返すと、頭も同じだけ前へ動くので、曲の頭 (拍 0) より前にもなる。だから、[`Beats`] と違って符号がある。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub struct ClipOrigin(i64);

impl ClipOrigin {
    /// 曲の頭。
    pub const SONG_START: Self = Self(0);

    /// 拍 `beat` で起動したクリップの頭。
    #[must_use]
    pub fn at(beat: Beats) -> Self {
        Self(i64::try_from(beat.ticks()).unwrap_or(i64::MAX))
    }

    #[must_use]
    pub const fn from_ticks(ticks: i64) -> Self {
        Self(ticks)
    }

    #[must_use]
    pub const fn ticks(self) -> i64 {
        self.0
    }

    /// 曲が `by` だけ戻ったとき、クリップの中の位置を変えない頭。
    #[must_use]
    pub const fn moved_back(self, by: Beats) -> Self {
        Self(self.0.saturating_sub_unsigned(by.ticks()))
    }

    /// 曲の拍 `song` までに、頭から進んだ長さ (頭より前なら 0)。
    #[must_use]
    pub const fn elapsed(self, song: Beats) -> Beats {
        Beats::from_ticks(match self.0 {
            0.. => song.ticks().saturating_sub(self.0.unsigned_abs()),
            _ => song.ticks().saturating_add(self.0.unsigned_abs()),
        })
    }

    /// 頭から `elapsed` 進んだところの、曲の上の tick (曲の頭より前なら負)。
    #[must_use]
    pub const fn after(self, elapsed: Beats) -> i64 {
        self.0.saturating_add_unsigned(elapsed.ticks())
    }

    /// [`Self::to_f64`] の逆。表せない拍なら `None`。
    #[must_use]
    pub fn from_f64(beats: f64) -> Option<Self> {
        let ticks = Beats::from_f64(beats.abs()).ok()?.ticks();
        let ticks = i64::try_from(ticks).ok()?;
        Some(Self(if beats < 0.0 { -ticks } else { ticks }))
    }

    /// 拍 (曲の頭より前なら負)。
    #[must_use]
    pub fn to_f64(self) -> f64 {
        let beats = Beats::from_ticks(self.0.unsigned_abs()).to_f64();
        if self.0 < 0 {
            -beats
        } else {
            beats
        }
    }
}

/// 起動と停止を、どの境界まで待つか。境界は、曲の頭 (拍 0) から数える。小さいほうから、細かい順。
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default, Serialize, Deserialize,
)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(
    feature = "cli",
    derive(clap::ValueEnum),
    value(rename_all = "snake_case")
)]
#[serde(rename_all = "snake_case")]
pub enum LaunchQuantize {
    /// 待たない
    None,
    /// 4 分音符 (1 拍)
    Quarter,
    /// 2 分音符 (2 拍)
    Half,
    /// 1 小節
    #[default]
    Bar,
    /// 2 小節
    TwoBars,
    /// 4 小節
    FourBars,
    /// 8 小節
    EightBars,
}

impl LaunchQuantize {
    pub const ALL: [Self; 7] = [
        Self::None,
        Self::Quarter,
        Self::Half,
        Self::Bar,
        Self::TwoBars,
        Self::FourBars,
        Self::EightBars,
    ];

    /// 境界の格子。
    #[must_use]
    pub const fn grid(self) -> Grid {
        match self {
            Self::None => Grid::None,
            Self::Quarter => Grid::Quarter,
            Self::Half => Grid::Half,
            Self::Bar => Grid::Bar,
            Self::TwoBars => Grid::Bars(2),
            Self::FourBars => Grid::Bars(4),
            Self::EightBars => Grid::Bars(8),
        }
    }
}

/// 鳴っている (か、鳴ることになっている) クリップを、`clip-launch` でもう一度起動したときの動き。
/// シーンの起動は、どちらのモードでも、いつも頭から始める。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(
    feature = "cli",
    derive(clap::ValueEnum),
    value(rename_all = "snake_case")
)]
#[serde(rename_all = "snake_case")]
pub enum LaunchMode {
    /// 頭から鳴らし直す
    #[default]
    Trigger,
    /// 止める
    Toggle,
}

/// シーンを起動したとき、その行にクリップがないトラックをどうするか。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(
    feature = "cli",
    derive(clap::ValueEnum),
    value(rename_all = "snake_case")
)]
#[serde(rename_all = "snake_case")]
pub enum EmptySlots {
    /// 止める
    #[default]
    Stop,
    /// 鳴っているものを、そのまま続ける
    Leave,
}

/// プロジェクトに 1 つの、起動の設定。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(deny_unknown_fields)]
pub struct LaunchSettings {
    /// 起動と停止が待つ境界。
    pub quantize: LaunchQuantize,
    /// シーンの空きスロットの扱い。
    pub empty_slots: EmptySlots,
}

impl LaunchSettings {
    /// 書き換えられた項目の集まり (1 ビットが 1 つの項目)。
    pub(crate) fn differing(self, other: Self) -> u16 {
        let Self {
            quantize,
            empty_slots,
        } = self;
        u16::from(quantize != other.quantize) | u16::from(empty_slots != other.empty_slots) << 1
    }
}

/// クリップごとの、起動の設定。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(deny_unknown_fields)]
pub struct ClipLaunchSettings {
    pub mode: LaunchMode,
    /// このクリップの起動が待つ境界。`null` なら、プロジェクトの設定 ([`LaunchSettings::quantize`]) に従う。
    pub quantize: Option<LaunchQuantize>,
    /// 決めた長さだけ鳴ったあとにすること。なければ鳴り続け、JSON には現れない ([`crate::follow`])。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub follow: Option<FollowAction>,
}

impl ClipLaunchSettings {
    /// クリップ `from` のこの設定を、クリップ `to` に付けるときの設定。自分を名指ししていたところは `to` を指す。
    /// ほかのクリップの名指しは、同じトラックの中 (`same_track`) でだけ残る。
    pub(crate) fn renamed(self, from: ClipId, to: ClipId, same_track: bool) -> Self {
        let find = |clip| {
            if clip == from {
                Some(to)
            } else {
                same_track.then_some(clip)
            }
        };
        Self {
            follow: self.follow.map(|follow| follow.renamed(find)),
            ..self
        }
    }

    /// 書き換えられた項目の集まり (1 ビットが 1 つの項目)。
    pub(crate) fn differing(self, other: Self) -> u16 {
        let Self {
            mode,
            quantize,
            follow,
        } = self;
        u16::from(mode != other.mode)
            | u16::from(quantize != other.quantize) << 1
            | u16::from(follow != other.follow) << 2
    }
}
