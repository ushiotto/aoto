//! どんな音からでも波形を切り、ウェーブテーブルの表にする依頼 ([`crate::Request::TableCut`]) と、その結果。

use std::path::PathBuf;

use aoto_core::{AssetId, AssetRef, TrackId, TrackRef};
use serde::{Deserialize, Serialize};

use crate::SoundSeen;

/// 切る音。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum TableSource {
    /// プロジェクトの音声ファイル。
    Asset { asset: AssetRef },
    /// プロジェクトの外の WAV。読むだけで、取り込まない。`seen` は、`sound_search` か、切るところの答え ([`TableCutReport::seen`]) にある
    /// しるし: いまもそのファイルのときだけ切る。
    File {
        path: PathBuf,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        seen: Option<SoundSeen>,
    },
}

/// 1 周期の長さの決め方。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum TableCycle {
    /// 切るところごとに、高さを見つける (30 Hz〜2 kHz)。はっきりしなければ、2,048 フレーム (範囲がそれより短ければ、その全部)。
    Pitch,
    /// 決まったフレーム数 (2〜8,192)。
    Frames { frames: u32 },
    /// ノート番号 `note` の高さの 1 周期 (いちばん近いフレーム数)。
    Note { note: u8 },
}

/// [`crate::Request::TableCut`] の頼み方。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(deny_unknown_fields)]
pub struct TableCutOrder {
    pub source: TableSource,
    /// 表を鳴らすトラック。音源は、ウェーブテーブルに替わる。
    pub track: TrackRef,
    /// 切る範囲: このフレームから。省くと、頭から。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional, type = "number"))]
    pub start: Option<u64>,
    /// このフレームの手前まで。省くと、終わりまで。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional, type = "number"))]
    pub end: Option<u64>,
    pub cycle: TableCycle,
    /// 波形の数 (1〜256)。範囲に、等間隔に置く。
    pub waves: u16,
    /// つなぎ目を混ぜて閉じる長さの、1 周期に対する割合 (0〜1)。0 なら、開いたまま。
    pub fade: f64,
    /// 真なら、切るところを答えるだけで、何も変えない。
    #[serde(default, skip_serializing_if = "crate::omitted::is_false")]
    #[cfg_attr(feature = "ts", ts(as = "Option<bool>", optional))]
    pub dry_run: bool,
    /// 真で、[`Self::dry_run`] も真なら、答えに、読んだ音の波形の絵を載せる ([`TableCutReport::outline`])。
    #[serde(default, skip_serializing_if = "crate::omitted::is_false")]
    #[cfg_attr(feature = "ts", ts(as = "Option<bool>", optional))]
    pub outline: bool,
}

/// 切った波形 1 つ。
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct TableWave {
    /// もとの音のフレーム。
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub start: u64,
    pub frames: u32,
    /// 見つけた高さの、はっきりさ (0〜1)。高さを探さなかったなら、項目ごと出ない。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub clearness: Option<f64>,
    /// 高さを探したのに、はっきりしなかったので、決まった長さで切ったか。
    pub unpitched: bool,
    /// つなぎ目を閉じたか。
    pub closed: bool,
}

/// [`crate::Request::TableCut`] の結果。プロジェクトは、どこを切ったかを覚えない: もう 1 度同じに切るための値は、ここにすべてある。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct TableCutReport {
    /// できた表の音声ファイル。切るところを尋ねただけなら、項目ごと出ない。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub asset: Option<AssetId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub track: Option<TrackId>,
    /// 読んだファイルのしるし ([`TableSource::File`] の `seen` にそのまま添えると、同じ中身のときだけ切る)。プロジェクトの音なら、項目ごと出ない。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub seen: Option<SoundSeen>,
    /// もとの音の名前。
    pub name: String,
    pub sample_rate: u32,
    /// 2 チャンネルの音を、平均して切ったか。
    pub mixed: bool,
    /// 音の全体の長さ (フレーム)。
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub frames: u64,
    /// 切った範囲 (`end` の手前まで)。
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub start: u64,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub end: u64,
    pub cycle: TableCycle,
    pub fade: f64,
    /// 表の順に。
    pub waves: Vec<TableWave>,
    /// 頼まれたときだけの、音の全体の絵: 長さを等分した区間 (多くても 1024 個) ごとの `[最小, 最大]`。フルスケールが 1000
    /// ([`crate::SampleOutline::points`] と同じ)。切ったところと、同じ 1 度の読み込みから作る。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub outline: Option<Vec<[i16; 2]>>,
}
