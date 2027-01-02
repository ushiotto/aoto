//! トラックの音を書き出して、新しいオーディオトラックにする依頼 ([`crate::Request::Bounce`]) と、その結果。

use aoto_core::{AssetId, SceneId, SceneRef, TrackId, TrackRef};
use serde::{Deserialize, Serialize};

/// 何を鳴らすか。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum BounceWhat {
    /// 曲の、そのトラックの配置を、頭から鳴り終わるまで。
    Song,
    /// スロットのクリップを、無音から `turns` 周。鍵になるトラックは、同じシーンのクリップを鳴らす。
    /// `settled` なら、書くのは最後の 1 周だけ: 前の周の余韻が重なっているので、つなぎめなく回る。
    Clip {
        scene: SceneRef,
        turns: u16,
        settled: bool,
    },
}

/// [`crate::Request::Bounce`] の頼み方。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(deny_unknown_fields)]
pub struct BounceOrder {
    pub track: TrackRef,
    pub what: BounceWhat,
    /// もとのトラックを、同じ編集で消すか。偽なら、オフにして残す (ほかのトラックの鍵なら、ミュートして)。
    pub replace: bool,
    /// 省くと、起動中のアプリの出力のレート (動いていなければ 48,000)。使ったものは [`BounceReport::sample_rate`]。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub sample_rate: Option<u32>,
}

impl BounceOrder {
    /// クリップを鳴らす周の数の上限。
    pub const MAX_TURNS: u16 = 64;
    /// 曲の終わりから、余韻を待つ長さの上限 (秒)。書き出しの既定 ([`crate::ExportTail::LIMIT_SECONDS`]) と同じ。
    pub const TAIL_SECONDS: u32 = 60;
}

/// [`crate::Request::Bounce`] の結果。大きさは、チェーンを出たところ (ストリップの前) のもの。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct BounceReport {
    pub asset: AssetId,
    /// 足したオーディオトラック。
    pub track: TrackId,
    /// クリップを置いたシーン。曲なら、項目ごと出ない。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub scene: Option<SceneId>,
    /// 音を作ったテンポ (BPM)。スロットのクリップは、いつも曲の頭のもの。鳴らした曲の途中でテンポが変わるなら、項目ごと出ない。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub tempo: Option<f64>,
    /// できたクリップに、鳴らしたテンポ (途中で変わるなら、その変化も) のワープが入り、あとのテンポの編集についていくか。入らないのは、テンポの
    /// 途中で変わる曲で、音がメモリにまるごと入らない長さか、となりのテンポとの比が大きすぎるときだけ。
    pub follows_tempo: bool,
    pub sample_rate: u32,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub frames: u64,
    /// 無音なら `null`。
    pub peak_db: Option<f64>,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub samples_over_0db: u64,
    /// 余韻が、上限 (60 秒) で切れたときの、終わりのピーク (dBFS)。切れていなければ、項目ごと出ない。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub cut_off_db: Option<f64>,
    /// 上限に入らないので、少しずつ読んで鳴らした音の名前。画面では「上限を超えた」と言って鳴らないのに、できた音には入っている。なければ、項目ごと出ない。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<String>>", optional))]
    pub streamed: Vec<String>,
    /// もとのクリップのフォローアクションを、新しいクリップに移せなかったか。移せるのは、頭から鳴らし直す・止めるだけのもので、
    /// ほかのクリップへ移るものは、新しいトラックには行き先がない。
    pub follow_left: bool,
    /// もとのトラックを、どう黙らせて残したか。消したなら、項目ごと出ない。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub kept: Option<BounceKept>,
}

/// バウンスしたもとのトラックの、残し方。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum BounceKept {
    /// オフ。計算もしない。
    Off,
    /// ミュート。ほかのトラックのコンプレッサーの鍵なので、計算は続ける。
    Muted,
}

#[cfg(test)]
mod tests {
    use super::BounceOrder;
    use crate::ExportTail;

    #[test]
    fn a_bounce_waits_for_the_tail_as_long_as_an_export() {
        let bounce = f64::from(BounceOrder::TAIL_SECONDS);
        assert!((bounce - ExportTail::LIMIT_SECONDS).abs() < f64::EPSILON);
    }
}
