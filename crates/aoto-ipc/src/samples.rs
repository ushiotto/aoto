//! 鳴らすために読み込んだ音の状態と、波形の絵。

use aoto_core::{AssetId, FrameSpan, Identity};
use serde::{Deserialize, Serialize};

use crate::{decimal, AssetState, DocumentId};

/// 音声ファイルを、何にして鳴らすか。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum SampleForm {
    /// 音のまま (サンプラー、パッド、オーディオクリップ)。
    Sound,
    /// ウェーブテーブルの表。
    Table,
}

/// 使っている音 1 つの、読み込みの状態。1 つの音声ファイルを両方に使っていれば、`form` ごとに 1 つずつ。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct SampleState {
    pub asset: AssetId,
    pub form: SampleForm,
    pub state: SampleStatus,
    /// 読み込んだときの大きさ (バイト)。読み込んでいなくても、要る大きさ。
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub bytes: u64,
    /// 数でない値 (NaN・無限大) だったので、0 にして鳴らしているサンプルの数。
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub broken_samples: u64,
}

/// 音の読み込みが進んだことを、画面に知らせるイベント。プロジェクトは変わっていないので、表示の全体は送らない。
///
/// 使えるのは、`since` から `sequence` までの番号の表示を出しているときだけ: そのあいだに進んだのは読み込みだけなので、
/// プロジェクトは同じもの。これより新しい表示は、もっと新しい状態を運んできている。これより古い表示しか出ていなければ、
/// プロジェクトを変えた答えがまだ届いていないので、届くまで取っておく。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct SamplesChange {
    pub document: DocumentId,
    /// 進んだあとの通し番号。
    #[serde(with = "decimal")]
    #[cfg_attr(feature = "ts", ts(type = "string"))]
    pub sequence: u64,
    /// 読み込みのほかに何かが変わった、最後の通し番号。1 つ前の知らせが届かなくても、これで、同じプロジェクトだと分かる。
    #[serde(with = "decimal")]
    #[cfg_attr(feature = "ts", ts(type = "string"))]
    pub since: u64,
    /// 使っている音すべての、いまの状態 ([`crate::View::samples`])。
    pub samples: Vec<SampleState>,
    /// いま読んだ (読めなかった) 音のファイルの、読むときに見えた状態。同じ中身のアセットの数だけ。`samples` と違って、ほかの音のぶんは
    /// 載らないので、この知らせが届かなければ、次の知らせでは追いつかない: 次の答え ([`crate::View::assets`]) で出る。
    pub files: Vec<AssetState>,
}

/// 波形の絵の、欲しいところ: `start` 以上 `end` 未満のフレーム。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(deny_unknown_fields)]
pub struct OutlinePart {
    /// 絵のはじまり (ファイルのフレーム)
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub start: u64,
    /// 絵の終わり (ファイルのフレーム。そのフレームは入らない)。音の終わりを超えたぶんは、捨てる
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub end: u64,
    /// 点の数 ([`MAX_OUTLINE_POINTS`] まで)。範囲がこれより短ければ、1 フレームに 1 点
    pub points: u16,
}

/// 1 つの絵に頼める点の数の上限。
pub const MAX_OUTLINE_POINTS: u16 = 4_096;

/// 読み込んだ音 1 つの、波形の絵。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct SampleOutline {
    pub asset: AssetId,
    /// どの中身の絵か (同じ `asset` でも、`asset-locate --replace` で中身が替わる)。
    pub content: Identity,
    /// 絵にした範囲。頼まれなければ、音の全体。
    pub span: FrameSpan,
    /// `span` を等分した区間ごとの `[最小, 最大]` (左右を合わせて。フルスケールが 1000)。頼まれなければ、多くても 1024 個。
    pub points: Vec<[i16; 2]>,
    /// `span` の中の、打音の頭のフレーム (増える順)。ワープが、そのまま残す頭と同じもの。多くても [`MAX_OUTLINE_ONSETS`] 個で、頭のほうから。
    pub onsets: Vec<u32>,
    /// `span` の中の、入りきらなかった打音の数 (`onsets` の最後より後ろにある)。
    pub onsets_left_out: usize,
    /// `span` の頭より手前の、いちばん近い打音。なければ `null`。
    ///
    /// 伸び縮みさせるループの重なりは、ループの頭と終わりの、それぞれすぐ手前の打音で決まる。`span` をループにして頼めば、
    /// 打音がいくつあっても、これと [`Self::last_hit`] で分かる。
    pub hit_before: Option<u32>,
    /// `span` の終わりより手前の、いちばん近い打音 (`span` の中になければ、頭より手前のもの)。なければ `null`。
    pub last_hit: Option<u32>,
}

/// 音声ファイルから作った表 1 つの、並んだ波形の絵。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct TableOutline {
    pub asset: AssetId,
    /// どの中身の絵か (同じ `asset` でも、中身が替わる)。
    pub content: Identity,
    /// 波形 1 周期ずつ、並びの順 (多くても 256 個)。1 周期を 128 等分した幅ごとの、いちばん低いところと高いところが 1 文字ずつ。
    /// 文字は `0`〜`9`、`A`〜`Z`、`a`〜`z` の順に高く、`0` が -1.8、`z` が 1.8 (フルスケールが 1。超えたぶんは端に寄せる)。
    pub waves: Vec<String>,
}

/// 1 つの絵に入れる打音の頭の上限。打音が 1 秒に 20 個ある音の、3 分 24 秒ぶん。
pub const MAX_OUTLINE_ONSETS: usize = 4_096;

impl SampleOutline {
    /// 読み込んだ音の、`span` の絵 `points`。打音 `onsets` (音の全体のもの) は、`span` の中の、入るところまで。
    #[must_use]
    pub fn new(
        (asset, content): (AssetId, Identity),
        span: FrameSpan,
        points: Vec<[i16; 2]>,
        onsets: &[u32],
    ) -> Self {
        let before = |end: u64| onsets.partition_point(|onset| u64::from(*onset) < end);
        let inside = before(span.start)..before(span.end);
        let hit_before = |end: u64| onsets.get(before(end).checked_sub(1)?).copied();
        let (first, last) = (hit_before(span.start), hit_before(span.end));
        let onsets = onsets.get(inside).unwrap_or_default();
        Self {
            asset,
            content,
            span,
            points,
            onsets: onsets.iter().take(MAX_OUTLINE_ONSETS).copied().collect(),
            onsets_left_out: onsets.len().saturating_sub(MAX_OUTLINE_ONSETS),
            hit_before: first,
            last_hit: last,
        }
    }
}

/// サンプラーの音が、鳴らせるか。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum SampleStatus {
    /// 読み込んでいる・順番を待っている。
    Loading,
    /// 前に選んでいた音をまだ鳴らしているので、置く場所が空くのを待っている。空けば、読み込む。
    Waiting,
    /// 鳴らせる。
    Ready,
    /// 鳴らせる。上限に入らない長い音なので、鳴らしながら少しずつ読む。
    Streamed,
    /// ファイルがない。
    Missing,
    /// ファイルの中身が、参照の言う音ではない。
    Damaged,
    /// ファイルを読めない。
    Unreadable,
    /// いま使う音を合わせると、上限を超える。まるごと要る音 (サンプラー・パッド・表・伸び縮みさせるクリップ) で、入らなかったもの。
    /// 少しずつ読めるクリップの音なら、スロットが多すぎて、その頭を先に読んでおけないもの。
    OverBudget,
    /// メモリを確保できない。
    NoMemory,
}
