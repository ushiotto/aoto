//! 試し聞き: 取り込む前の音を、起動中のアプリの出力で聞く ([`crate::Request::SoundPlay`])。文書にも、書き出しにも、録音にも入らない。

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::Refusal;

/// 試し聞きの設定。アプリの設定ファイルに残り、プロジェクトにも Undo にも入らない。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(deny_unknown_fields)]
pub struct PreviewSettings {
    /// 大きさ (dB)。[`PreviewSettings::LEVELS`]。ファイルの値に掛けるだけで、そろえない。
    pub level_db: i32,
    /// 画面で音を選んだら、鳴らすか。
    pub on_choosing: bool,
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
}

impl PreviewChange {
    /// `settings` に、変えるものを当てたもの。
    #[must_use]
    pub fn applied_to(self, settings: PreviewSettings) -> PreviewSettings {
        PreviewSettings {
            level_db: self.level_db.unwrap_or(settings.level_db),
            on_choosing: self.on_choosing.unwrap_or(settings.on_choosing),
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
}

/// [`PreviewSound`] の段階。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum PreviewState {
    /// 読んでいて、まだ鳴っていない。
    Reading,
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
