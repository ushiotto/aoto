//! コンプレッサーとリミッター ([`crate::DeviceKind::Compressor`]、[`crate::DeviceKind::Limiter`]) の選択肢と上限。

use serde::{Deserialize, Serialize};

use crate::choices::choices;
use crate::parameters::ParamValue;

choices! {
    /// コンプレッサーが、音の大きさをどう測るか。
    Detector;
    /// サンプルごとの大きさ (速い。1 サンプルのピークにも効く)
    Peak "peak",
    /// 直近 10 ms の二乗平均 (耳に聞こえる大きさに近い)
    Rms "rms",
}

/// コンプレッサーの先読みの上限 (ms)。コンプレッサーもリミッターも、設定によらず、音をいつもこれだけ遅らせる。
pub const MAX_LOOKAHEAD_MS: f32 = 1.5;

/// ほかのトラックの音を鍵にしているデバイスの、プロジェクト全体での数の上限。
///
/// 鍵 1 つにつき、音を 1 度ずつ写す道が 1 本増える。64 本すべてのストリップに 2 つずつ置ける数。
pub const MAX_KEYED_DEVICES: usize = 128;
