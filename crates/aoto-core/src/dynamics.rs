//! コンプレッサーとリミッター ([`crate::DeviceKind::Compressor`]、[`crate::DeviceKind::Limiter`]) の選択肢と上限。

use serde::{Deserialize, Serialize};

/// コンプレッサーが、音の大きさをどう測るか。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum Detector {
    /// サンプルごとの大きさ (速い。1 サンプルのピークにも効く)
    #[default]
    Peak,
    /// 直近 10 ms の二乗平均 (耳に聞こえる大きさに近い)
    Rms,
}

impl Detector {
    pub const ALL: [Self; 2] = [Self::Peak, Self::Rms];

    /// JSON と CLI での名前。
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Peak => "peak",
            Self::Rms => "rms",
        }
    }
}

/// コンプレッサーの先読みの上限 (ms)。コンプレッサーもリミッターも、設定によらず、音をいつもこれだけ遅らせる。
pub const MAX_LOOKAHEAD_MS: f32 = 1.5;

/// ほかのトラックの音を鍵にしているデバイスの、プロジェクト全体での数の上限。
///
/// 鍵 1 つにつき、音を 1 度ずつ写す道が 1 本増える。64 本すべてのストリップに 2 つずつ置ける数。
pub const MAX_KEYED_DEVICES: usize = 128;
