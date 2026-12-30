//! いくつもの音声ファイルを 1 つの編集で取り込む依頼 ([`crate::Request::AssetsImport`]) の頼み方。

use std::path::PathBuf;

use aoto_core::{SceneRef, TrackRef};
use serde::{Deserialize, Serialize};

/// 1 度に取り込めるファイルの数。トラックの数の上限と、1 つのトラックのパッドの数の上限と同じ。
pub const MAX_FILES_AT_ONCE: usize = 64;

/// いくつもの音の行き先。どれも、もうあるものを替えない: 埋まっているところは飛ばして、次の空きに入れる。
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Spread {
    /// オーディオトラックの、このシーンから下の、空のスロット。
    Slots { track: TrackRef, scene: SceneRef },
    /// このノートから上の、空いているノートの、新しいパッド (`pad_add`)。トラックの音源はドラムに替わる。
    Pads { track: TrackRef, note: u8 },
}

/// [`crate::Request::AssetsImport`] の頼み方。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(deny_unknown_fields)]
pub struct SeveralOrder {
    /// 入れる順。1 つから [`MAX_FILES_AT_ONCE`] まで。
    pub files: Vec<PathBuf>,
    /// 省くと、取り込むだけ (どこにも置かない)。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub into: Option<Spread>,
}
