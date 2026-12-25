//! クリップの起動の決まり: いつ始まるか (クオンタイズ)、もう一度押すとどうなるか (モード)、シーンの空きスロットの扱い。
//!
//! どれもプロジェクトのデータ (編集のコマンドで変え、Undo でき、保存される)。起動や停止の依頼そのものは
//! 再生の状態で、ここにはない ([`crate::Runtime`])。

use serde::{Deserialize, Serialize};

use crate::time::Grid;

/// 起動と停止を、どの境界まで待つか。境界は、曲の頭 (拍 0) から数える。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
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
    pub(crate) fn differing(&self, other: &Self) -> u16 {
        let Self {
            quantize,
            empty_slots,
        } = self;
        u16::from(*quantize != other.quantize) | u16::from(*empty_slots != other.empty_slots) << 1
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
}

impl ClipLaunchSettings {
    /// 書き換えられた項目の集まり (1 ビットが 1 つの項目)。
    pub(crate) fn differing(&self, other: &Self) -> u16 {
        let Self { mode, quantize } = self;
        u16::from(*mode != other.mode) | u16::from(*quantize != other.quantize) << 1
    }
}
