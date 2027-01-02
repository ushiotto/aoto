//! 試し聞き: 取り込む前の音を、起動中のアプリの出力で聞く ([`crate::Request::SoundPlay`])。文書にも、書き出しにも、録音にも入らない。

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use aoto_core::{BarBeatTick, Bpm};

use crate::{NoTempo, Refusal, TempoSource};

/// 試し聞きの設定。アプリの設定ファイルに残り、プロジェクトにも Undo にも入らない。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(deny_unknown_fields)]
pub struct PreviewSettings {
    /// 大きさ (dB)。[`PreviewSettings::LEVELS`]。ファイルの値に掛けるだけで、そろえない。
    pub level_db: i32,
    /// 画面で音を選んだら、鳴らすか。
    pub on_choosing: bool,
    /// 曲のテンポに合わせて伸び縮みさせ、曲が動いていれば、曲の次の境界から鳴らすか。入れていなければ書かない (前の aoto も、設定を読める)。
    #[serde(default, skip_serializing_if = "crate::omitted::is_false")]
    #[cfg_attr(feature = "ts", ts(as = "Option<bool>", optional))]
    pub follow_tempo: bool,
}

impl PreviewSettings {
    /// 選べる大きさ (dB)。ファイルより大きくはしない。
    pub const LEVELS: std::ops::RangeInclusive<i32> = -70..=0;
}

impl Default for PreviewSettings {
    fn default() -> Self {
        Self {
            level_db: -12,
            on_choosing: false,
            follow_tempo: false,
        }
    }
}

/// [`PreviewSettings`] のうち、変えるものだけ。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(deny_unknown_fields)]
pub struct PreviewChange {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub level_db: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub on_choosing: Option<bool>,
    /// 次に鳴らす音から効く。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub follow_tempo: Option<bool>,
}

impl PreviewChange {
    /// `settings` に、変えるものを当てたもの。
    #[must_use]
    pub fn applied_to(self, settings: PreviewSettings) -> PreviewSettings {
        PreviewSettings {
            level_db: self.level_db.unwrap_or(settings.level_db),
            on_choosing: self.on_choosing.unwrap_or(settings.on_choosing),
            follow_tempo: self.follow_tempo.unwrap_or(settings.follow_tempo),
        }
    }
}

/// 試し聞きの、いま ([`crate::AudioStatus::preview`])。
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Preview {
    pub settings: PreviewSettings,
    /// 最後に頼まれた音。まだ頼まれていなければ null。
    pub sound: Option<PreviewSound>,
}

/// 試し聞きを頼まれた音。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct PreviewSound {
    /// 何度めの頼みか。頼まれるたびに進む。
    pub turn: u32,
    pub path: PathBuf,
    #[serde(flatten)]
    pub state: PreviewState,
    /// ここまでに読んだ音のピーク (dBFS。大きさを掛ける前の、ファイルの値)。鳴っている位置より、先まで読んでいる。無音なら null。
    /// 鳴っているあいだの変化は、[`crate::Meters::preview`] に出る。
    pub peak_db: Option<f32>,
    /// 鳴らしたところまでの、0 dBFS を超えた値の数 (大きさを掛ける前の、ファイルの値)。
    #[cfg_attr(feature = "ts", ts(as = "f64"))]
    pub samples_over_0db: u64,
    /// ディスクが間に合わずに、音が途切れた回数。
    pub gaps: u32,
    /// 曲のテンポに合わせるように頼まれていたなら、どの速さで鳴らすか。まだ読んでいるあいだは、項目ごと出ない。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub tempo: Option<PreviewTempo>,
}

/// 曲のテンポに合わせるように頼まれた試し聞きの、速さ。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(tag = "speed", rename_all = "snake_case")]
pub enum PreviewTempo {
    /// テンポ `from` の音を、曲のテンポ `song` で鳴らす。`song` は、鳴らし始めたときのもの。高さは変わらない。
    Followed {
        from: Bpm,
        by: TempoSource,
        song: Bpm,
    },
    /// もとの速さのまま。
    Own { why: OwnSpeed },
}

/// 曲のテンポに合わせられないわけ。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(tag = "reason", rename_all = "snake_case")]
pub enum OwnSpeed {
    /// 名前に書いてなく、推定でも分からない。
    NoTempo { why: NoTempo },
    /// 全部を読んで鳴らすには、長すぎる。
    TooLong,
}

/// [`PreviewSound`] の段階。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum PreviewState {
    /// 読んでいて、まだ鳴っていない。
    Reading,
    /// 読めていて、曲の次の境界を待っている。曲の `at` (小節:拍:tick) から鳴る。頭出しやテンポの変化で動く。
    Waiting {
        at: BarBeatTick,
    },
    Playing,
    /// 終わったか、止めた。
    Ended,
    /// 0 dBFS を超えて出るところの手前で、止めた。`over` を付けて頼むと、そのまま鳴らす。
    TooLoud,
    /// 読めなかった。
    Failed {
        refusal: Refusal,
    },
}

/// 鳴っている試し聞き ([`crate::Meters::preview`])。
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct PreviewMeter {
    /// どの頼みか ([`PreviewSound::turn`])。
    pub turn: u32,
    /// 鳴らしたところ (秒。音の頭から)。
    pub seconds: f64,
    /// [`PreviewSound::peak_db`] と同じ。
    pub peak_db: Option<f32>,
    /// [`PreviewSound::samples_over_0db`] と同じ。
    #[cfg_attr(feature = "ts", ts(as = "f64"))]
    pub samples_over_0db: u64,
    /// [`PreviewSound::gaps`] と同じ。
    pub gaps: u32,
}
