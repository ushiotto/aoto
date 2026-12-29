//! 音の書き出し ([`crate::Request::Export`]) の、注文と結果。

use std::path::PathBuf;

use aoto_core::{ClipRef, SceneRef, TrackRef};
use serde::{Deserialize, Serialize};

use crate::SampleState;

/// 書き出しの注文。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct ExportOrder {
    /// 書き出す先 (WAV)。あれば置き換える。
    #[cfg_attr(feature = "ts", ts(type = "string"))]
    pub out: PathBuf,
    pub what: ExportWhat,
    /// メトロノームを入れるか。
    #[serde(default)]
    pub click: bool,
    /// フォローアクションの選び方の種。省くと、`playing` ではアプリの種、ほかでは 0。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub seed: Option<u32>,
    pub sample_rate: u32,
    pub format: ExportFormat,
}

/// 何を、どれだけ鳴らすか。長さの `bars` は、プロジェクトの拍子の小節。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum ExportWhat {
    /// 頼まれたときに、このまま待てば鳴るもの (いま鳴っているものと、待っているもの) を、頭から。
    Playing { bars: f64 },
    /// 何も鳴っていないところから、シーンとクリップを、この順に起動したもの。
    Launched {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        scene: Option<SceneRef>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        #[cfg_attr(feature = "ts", ts(as = "Option<Vec<ExportClip>>", optional))]
        clips: Vec<ExportClip>,
        bars: f64,
    },
    /// 曲を、頭から最後の配置の終わりまでと、そのあと `tail` 秒。
    Song {
        #[serde(default)]
        tail: f64,
    },
}

/// 起動するクリップ。
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct ExportClip {
    pub track: TrackRef,
    pub scene: ClipRef,
}

/// WAV の中の、1 つの値の形。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum ExportFormat {
    /// 32-bit float。0 dB を超える値も、そのまま残る。
    F32,
    I24,
    I16,
}

/// 書き出した結果。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct ExportReport {
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub frames: u64,
    pub seconds: f64,
    /// いちばん大きい値 (dBFS)。無音なら null。`rms_db` も。
    pub peak_db: Option<f64>,
    pub rms_db: Option<f64>,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub samples_over_0db: u64,
    /// 曲が音の途中で切れているとき: 終わりのピーク (dBFS)。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub cut_off_db: Option<f64>,
    /// サンプラーが使っている音の状態。`ready` でない音のトラックは、無音で書き出してある。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<SampleState>>", optional))]
    pub samples: Vec<SampleState>,
}
