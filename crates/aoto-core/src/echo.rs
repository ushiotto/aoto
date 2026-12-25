//! ディレイ ([`crate::DeviceKind::Delay`]) の選択肢: 間隔を拍で決めるときの音符の長さと、左右の行き来。

use serde::{Deserialize, Serialize};

use crate::parameters::ParamValue;

/// 音符の長さの一覧から、選択肢の型・名前・拍数を作る。
macro_rules! note_lengths {
    ($($variant:ident $name:literal $beats:expr,)*) => {
        /// ディレイの間隔を拍で決めるときの、音符の長さ。`free` なら、ミリ秒の値 (`delay_time_ms`) で決める。
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
        #[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
        pub enum DelaySync {
            /// 拍に合わせない
            #[default]
            #[serde(rename = "free")]
            Free,
            $(#[serde(rename = $name)] $variant,)*
        }

        impl DelaySync {
            /// 短いものから。
            pub const ALL: &'static [Self] = &[Self::Free, $(Self::$variant,)*];
            pub(crate) const VALUES: &'static [ParamValue] =
                &[ParamValue::DelaySync(Self::Free), $(ParamValue::DelaySync(Self::$variant),)*];

            /// JSON と CLI での名前。
            #[must_use]
            pub const fn name(self) -> &'static str {
                match self {
                    Self::Free => "free",
                    $(Self::$variant => $name,)*
                }
            }

            /// 長さ (拍。4 分音符が 1)。拍に合わせないなら `None`。
            #[must_use]
            pub const fn beats(self) -> Option<f64> {
                match self {
                    Self::Free => None,
                    $(Self::$variant => Some($beats),)*
                }
            }
        }
    };
}

note_lengths! {
    ThirtySecondTriplet "1/32t" 1.0 / 12.0,
    ThirtySecond "1/32" 1.0 / 8.0,
    SixteenthTriplet "1/16t" 1.0 / 6.0,
    ThirtySecondDotted "1/32d" 3.0 / 16.0,
    Sixteenth "1/16" 1.0 / 4.0,
    EighthTriplet "1/8t" 1.0 / 3.0,
    SixteenthDotted "1/16d" 3.0 / 8.0,
    Eighth "1/8" 1.0 / 2.0,
    QuarterTriplet "1/4t" 2.0 / 3.0,
    EighthDotted "1/8d" 3.0 / 4.0,
    Quarter "1/4" 1.0,
    HalfTriplet "1/2t" 4.0 / 3.0,
    QuarterDotted "1/4d" 3.0 / 2.0,
    Half "1/2" 2.0,
    HalfDotted "1/2d" 3.0,
    Whole "1/1" 4.0,
}

/// ディレイの左右の行き来。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum DelayMode {
    /// 左右が別々に繰り返す
    #[default]
    Stereo,
    /// 左右の和が、左・右・左…と交互に繰り返す
    PingPong,
}

impl DelayMode {
    pub const ALL: [Self; 2] = [Self::Stereo, Self::PingPong];

    /// JSON と CLI での名前。
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Stereo => "stereo",
            Self::PingPong => "ping_pong",
        }
    }
}
