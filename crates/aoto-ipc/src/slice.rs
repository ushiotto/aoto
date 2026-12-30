//! オーディオクリップを切って、ドラムのパッドに並べる依頼 ([`crate::Request::ClipSlice`]) と、その結果。

use aoto_core::{SceneId, SceneRef, TrackId, TrackRef};
use serde::{Deserialize, Serialize};

/// どこで切るか。クリップの鳴り始めは、いつも切れ目になる。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum SliceBy {
    /// 打音の頭。クリップでは、読み込むときに見つけたもの (音を読み込んでいるアプリが要る)。取り込むファイルでは、仕事の中で見つける。
    Hits,
    /// クリップの頭から `beats` 拍ごと。
    Grid { beats: f64 },
    /// 音声ファイルの、このフレーム。1 つは要る。
    At {
        #[cfg_attr(feature = "ts", ts(type = "Array<number>"))]
        frames: Vec<u64>,
    },
}

/// [`crate::Request::ClipSlice`] の頼み方。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(deny_unknown_fields)]
pub struct SliceOrder {
    pub track: TrackRef,
    pub scene: SceneRef,
    pub by: SliceBy,
    /// 真なら、切れ目を答えるだけで、何も変えない。
    #[serde(default, skip_serializing_if = "crate::omitted::is_false")]
    #[cfg_attr(feature = "ts", ts(as = "Option<bool>", optional))]
    pub dry_run: bool,
}

/// 切れ目 1 つと、そこから始まるスライスのパッド。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct SliceCut {
    /// 音声ファイルのフレーム。
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub frame: u64,
    /// パッドのノート番号。パッドの数の上限から先の切れ目には、ない (尋ねたときだけ。そのままでは切れない)。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub note: Option<u8>,
    /// いつも切れるところ (鳴り始めと、ループの頭)。頼み方では外せない。
    #[serde(default, skip_serializing_if = "crate::omitted::is_false")]
    #[cfg_attr(feature = "ts", ts(as = "Option<bool>", optional))]
    pub fixed: bool,
}

/// [`crate::Request::ClipSlice`] の結果。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct SliceReport {
    /// 足したドラムのトラック。切れ目を尋ねただけなら、項目ごと出ない。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub track: Option<TrackId>,
    pub scene: SceneId,
    /// 切れるところ: 音声ファイルのフレーム `start` から、`end` の手前まで。
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub start: u64,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub end: u64,
    /// 頭から順に。
    pub cuts: Vec<SliceCut>,
    /// このシーンを起動すると、もとのクリップも一緒に鳴って、2 重に聞こえるか (もとのトラックをミュートしていなければ、真)。
    pub doubled: bool,
}
