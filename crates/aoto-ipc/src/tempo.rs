//! 音から推定したテンポ。言うだけで、何も決めない: 使うかどうかは、人が決める。
//!
//! ここにあるのは型だけ。推定するのは `aoto_pcm::BeatFinder`。

use aoto_core::{AssetId, Bpm, FrameSpan, Identity};
use serde::{Deserialize, Serialize};

use crate::{SoundSeen, SoundShape};

/// 見つけた音 1 つの、テンポ (`sound_tempo` の答え)。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct SoundTempo {
    /// 頼まれた音。
    pub path: String,
    pub seen: SoundSeen,
    pub shape: SoundShape,
    /// 名前に書いてあるテンポ ([`crate::SoundEntry::named_bpm`])。あれば、推定より先に見せる。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub named_bpm: Option<Bpm>,
    pub estimate: TempoEstimate,
    /// 名前のテンポから見た、推定。どちらかがなければ、項目ごと出ない。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub beside_name: Option<TempoMatch>,
    /// 答えを控えられなかったなら、その理由。次に頼まれたときも、音を終わりまで読む。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub not_kept: Option<String>,
}

/// オーディオクリップの音の、テンポ (`clip_tempo` の答え)。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct ClipTempo {
    pub asset: AssetId,
    /// どの中身のものか (同じ `asset` でも、中身が替わる)。
    pub content: Identity,
    /// クリップの鳴らす区間 (ファイルのフレーム)。
    pub span: FrameSpan,
    /// 区間を終わりまで聞いていないときだけ: 聞いたところの終わり (ファイルのフレーム)。聞くのは、区間の頭から [`MOST_HEARD_SECONDS`] 秒まで
    /// で、`estimate` は (`steady` も)、そこまでのこと。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(type = "number", optional))]
    pub heard_until: Option<u64>,
    /// `1 秒 = sample_rate フレーム`。
    pub sample_rate: u32,
    /// もとのファイルの名前に書いてあるテンポ。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub named_bpm: Option<Bpm>,
    /// 推定。`first_frame` は、区間の頭からではなく、ファイルの頭から数える: そのまま `clip_set_start` に書ける。
    pub estimate: TempoEstimate,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub beside_name: Option<TempoMatch>,
    /// 使うなら、どれか 1 つを、そのまま 1 つの `batch` にする。名前のテンポが先。拍を 3 つ以上のマーカーで決めてあるクリップには、
    /// ない: 人が合わせたものを動かさない。
    pub offers: Vec<TempoOffer>,
    /// 鳴らしながら少しずつ読む音。ワープには、音のまるごとがメモリに要るのに、入らない: だから `offers` は、いつも空。
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[cfg_attr(feature = "ts", ts(as = "Option<bool>", optional))]
    pub streamed: bool,
}

/// クリップのテンポを聞く長さの上限 (秒): 4 時間。推定に使うメモリは長さに比例し、レートの低いファイルなら 1 GiB で 18 時間になる。
pub const MOST_HEARD_SECONDS: u64 = 4 * 60 * 60;

/// テンポの使い方 1 つ: `clip_set_warp_tempo` と、あれば `clip_set_start`、`clip_set_length`。
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct TempoOffer {
    pub from: TempoSource,
    pub bpm: Bpm,
    /// 鳴らし始めるフレーム (ファイルのはじめが 0)。1 拍めが分からないときと、動かすと、人の決めたループに入れなくなるときは、項目ごと出ない。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(type = "number", optional))]
    pub first_frame: Option<u64>,
    /// 音を鳴らしきる、整数の拍の長さ。長さとループが、スロットに置いたときのままのときだけ: 人が変えたものは、動かさない。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub length_beats: Option<f64>,
}

/// テンポの出どころ。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum TempoSource {
    Name,
    Estimate,
}

/// 推定したテンポと 1 拍め。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum TempoEstimate {
    Known {
        bpm: Bpm,
        /// 半分と倍。推定は、ここを取り違えやすいので、いつも添える。
        half: Bpm,
        double: Bpm,
        /// 小節の頭とみなした、はじめの拍のフレーム (ファイルのはじめが 0)。ゆっくりふくらむ音では、テンポは分かっても、場所は
        /// 分からない: 項目ごと出ない。
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(type = "number", optional))]
        first_frame: Option<u64>,
        /// 終わりまで同じテンポ。`false` なら、テンポがゆれていて、`bpm` は平均。
        steady: bool,
    },
    Unknown {
        why: NoTempo,
    },
}

/// テンポが分からないわけ。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(tag = "reason", rename_all = "snake_case")]
pub enum NoTempo {
    /// 比べられるだけの長さがない。
    TooShort,
    /// くり返しが見つからない。
    NoPulse,
    /// 打音がなく、ゆっくりふくらむだけ。
    Soft,
    /// 半分でも倍でもない 2 つのテンポが、同じくらい合う。
    Torn { one: Bpm, other: Bpm },
    /// テンポが動きすぎる。
    Wandering,
}

/// 名前のテンポから見た、推定したテンポ。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum TempoMatch {
    /// 1 % までの違い。
    Same,
    /// 推定が、名前の半分。
    Half,
    /// 推定が、名前の倍。
    Double,
    Different,
}

impl TempoMatch {
    /// 名前のテンポ `named` から見た、推定 `found`。どちらかがなければ `None`。
    #[must_use]
    pub fn beside(named: Option<Bpm>, found: &TempoEstimate) -> Option<Self> {
        match (named, found) {
            (Some(named), TempoEstimate::Known { bpm, .. }) => Some(Self::of(named, *bpm)),
            _ => None,
        }
    }

    /// `named` から見た `found`。
    #[must_use]
    pub fn of(named: Bpm, found: Bpm) -> Self {
        let near = |bpm: f64| (found.get() - bpm).abs() <= bpm * 0.01;
        if near(named.get()) {
            Self::Same
        } else if near(named.get() / 2.0) {
            Self::Half
        } else if near(named.get() * 2.0) {
            Self::Double
        } else {
            Self::Different
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_half_and_a_double_are_told_from_another_tempo() {
        let bpm = Bpm::clamped;
        for (found, expected) in [
            (174.0, TempoMatch::Same),
            (175.7, TempoMatch::Same),
            (172.3, TempoMatch::Same),
            (175.8, TempoMatch::Different),
            (87.0, TempoMatch::Half),
            (348.0, TempoMatch::Double),
            (116.0, TempoMatch::Different),
        ] {
            assert_eq!(TempoMatch::of(bpm(174.0), bpm(found)), expected, "{found}");
        }
    }
}
