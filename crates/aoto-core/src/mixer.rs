//! ミキサー: トラックごとのチャンネルストリップ ([`Strip`]) と、マスター ([`Master`])。
//!
//! # 音の通り道
//!
//! ```text
//! 音源 → エフェクト (デバイスチェーン) → ストリップ: ミュート / ソロ → 音量 → パン ─┐
//! ほかのトラック ────────────────────────────────────────────────────────────────┴▶ 和 → マスター: 音量 → エフェクト → 出力
//! ```
//!
//! # マスターのチェーンは、音量のあと
//!
//! トラックでは、チェーンの出口に音量がある。マスターだけは逆で、音量のあとにチェーン ([`Master::devices`]) がある。チェーンの最後の
//! リミッターが **出力そのもの** を天井に収めるため: 音量があとにあると、音量を上げたぶんだけ天井を超え、動かしているあいだの値も
//! 天井に入らない。その代わりに、マスターの音量は、チェーンの歪みや圧縮の深さを変える。音量を変えずに深さだけを変えるには、
//! チェーンの中の音量 (`gain`) を使う。
//!
//! # 音量は 2 つある
//!
//! デバイスの音量 ([`crate::ParamId::GainDb`]) は **チェーンの中の 1 点** で、どこにでも、いくつでも置ける
//! (歪みの前に置けば、歪みの深さが変わる)。ストリップの音量は **チェーンの出口** で、いつもちょうど 1 つあり、音色を変えない。
//! 片方をもう片方の別名にはしない: 混ぜる作業で触るつまみが、音色を変えてはいけない。
//!
//! # ミュートとソロは、プロジェクトの一部
//!
//! ミュート・ソロ・アームも編集で、Undo で戻り、ファイルに残る。どのトラックを鳴らすかは曲の一部で、書き出し (`aoto render`)
//! にも効く。何が聞こえるかは [`crate::Project::heard`] が決める。再生の状態 ([`crate::Runtime`]) に置くと、保存して開いた曲と、ファイルから書き出した音が、聞いていたものと違ってしまう。
//!
//! # パラメータの表
//!
//! 数の値 (音量・パン) の範囲・単位・既定値は [`MixParam::descriptor`] の表だけが持つ。コマンドの検査、ファイルの検査、CLI のヘルプ、
//! `show` の `mix_parameters`、画面の表 (`bindings/PARAMETERS.ts` の `MIX_PARAMETERS`) は、どれもこれを読む。
//! デバイスの表 ([`crate::ParamId`]) と分けてあるのは、あちらの行がどれも「ある種類のデバイスのもの」だから: 混ぜると、
//! `device-set-param <track> <device> pan` のような、決して通らない組が型として書けてしまう。

use std::fmt;

use serde::{Deserialize, Serialize};

use crate::devices::Device;
use crate::envelope::Envelope;
use crate::lfo::Lfo;
use crate::parameters::{Scaling, Smoothing, Unit};
use crate::project::SameBits;
use crate::racks::Rack;

/// ストリップとマスターの、数の値の名前。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(
    feature = "cli",
    derive(clap::ValueEnum),
    value(rename_all = "snake_case")
)]
#[serde(rename_all = "snake_case")]
pub enum MixParam {
    /// 音量 (dB)。チェーンの出口の音量で、デバイスの `gain_db` とは別
    VolumeDb,
    /// パン。-1 が左、0 が中央、1 が右
    Pan,
}

/// [`MixParam`] 1 つの決まり。
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct MixDescriptor {
    pub id: MixParam,
    /// 画面やヘルプに出す名前。
    pub label: &'static str,
    pub unit: Unit,
    pub min: f32,
    pub max: f32,
    /// 新しいトラックと、新しいプロジェクトのマスターでの値。
    pub default: f32,
    pub scaling: Scaling,
    pub smoothing: Smoothing,
    /// マスターにもあるか (`false` なら、トラックだけ)。
    pub master: bool,
}

/// ストリップの値が通らなかった理由。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, thiserror::Error)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[error("{param} must be {allowed}, found {found}")]
pub struct MixError {
    pub param: MixParam,
    /// 取れる値の説明 ([`MixDescriptor::allowed`])。
    pub allowed: String,
    #[serde(with = "crate::found::single")]
    #[cfg_attr(feature = "ts", ts(as = "crate::found::FoundNumber"))]
    pub found: f32,
}

impl MixParam {
    pub const ALL: [Self; 2] = [Self::VolumeDb, Self::Pan];

    /// JSON と CLI での名前。
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::VolumeDb => "volume_db",
            Self::Pan => "pan",
        }
    }

    /// 決まり。範囲・単位・既定値の、ただ 1 つの定義。
    #[must_use]
    pub const fn descriptor(self) -> MixDescriptor {
        match self {
            Self::VolumeDb => MixDescriptor {
                id: self,
                label: "Vol",
                unit: Unit::Db,
                min: -70.0,
                max: 6.0,
                default: 0.0,
                scaling: Scaling::Linear,
                smoothing: Smoothing::Ramp { ms: 5 },
                master: true,
            },
            Self::Pan => MixDescriptor {
                id: self,
                label: "Pan",
                unit: Unit::None,
                min: -1.0,
                max: 1.0,
                default: 0.0,
                scaling: Scaling::Linear,
                smoothing: Smoothing::Ramp { ms: 5 },
                master: false,
            },
        }
    }

    /// `value` が、表の範囲に入っているか。
    ///
    /// # Errors
    ///
    /// 範囲の外か、数でない (NaN) とき。
    pub fn check(self, value: f32) -> Result<(), MixError> {
        let descriptor = self.descriptor();
        if (descriptor.min..=descriptor.max).contains(&value) {
            return Ok(());
        }
        Err(MixError {
            param: self,
            allowed: descriptor.allowed(),
            found: value,
        })
    }

    /// コマンドが保存する値: 範囲を確かめ、-0.0 は 0.0 にする ([`crate::ParamDescriptor::canonical`] と同じ理由)。
    pub(crate) fn accept(self, value: f32) -> Result<f32, MixError> {
        self.check(value)?;
        Ok(if value == 0.0 { 0.0 } else { value })
    }
}

impl fmt::Display for MixParam {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

impl MixDescriptor {
    /// 取れる値の説明 (`between -70 and 6 dB`)。エラーの文と CLI のヘルプが、同じこの文を使う。
    #[must_use]
    pub fn allowed(&self) -> String {
        let Self { min, max, unit, .. } = self;
        format!("between {min} and {max}{}", unit.suffix())
    }
}

/// トラックの切り替え (入 / 切)。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Switch {
    Muted,
    Soloed,
    Armed,
    Off,
}

/// オーディオトラックで、入力の音を聞くか (モニター)。
///
/// ここに保存するのは「聞くなら、どのトラックで・いつ」だけ。マイクを開いてスピーカーに出し始めるのは、アプリを起動している
/// 人が、その文書について頼んだときだけで (`monitor_listen`)、そのことはファイルに残らない。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "cli", derive(clap::ValueEnum))]
#[serde(rename_all = "snake_case")]
pub enum Monitor {
    /// 聞かない。
    #[default]
    Off,
    /// 録音の対象にしてあって、このトラックのクリップが鳴っていないあいだ。
    Auto,
    /// いつでも (クリップが鳴っていれば、それに足して)。
    In,
}

impl Monitor {
    /// 聞くことがありうるか。
    #[must_use]
    pub const fn listens(self, armed: bool) -> bool {
        match self {
            Self::Off => false,
            Self::Auto => armed,
            Self::In => true,
        }
    }
}

impl std::fmt::Display for Monitor {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Off => "off",
            Self::Auto => "auto",
            Self::In => "in",
        })
    }
}

/// トラック 1 本のチャンネルストリップ。
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[expect(
    clippy::struct_excessive_bools,
    reason = "互いに独立した切り替えで、どの組み合わせもありうる"
)]
pub struct Strip {
    /// 音量 (dB)。
    pub volume_db: f32,
    /// パン。-1 が左、0 が中央、1 が右。
    pub pan: f32,
    pub muted: bool,
    pub soloed: bool,
    /// 録音の対象か。入れてあるあいだ、MIDI の入力から弾いた音が、このトラックで鳴る (録音は #44 / #51)。
    pub armed: bool,
    /// 入力の音を聞くか。オーディオトラックだけが、`off` でなくなれる。
    pub monitor: Monitor,
    /// オフか。出ていく音をすべて (前から送るセンドも、鍵も) 止め、計算もしない。グループなら、中身も ([`Project::heard`](crate::Project::heard))。
    pub off: bool,
}

impl Default for Strip {
    fn default() -> Self {
        Self {
            volume_db: MixParam::VolumeDb.descriptor().default,
            pan: MixParam::Pan.descriptor().default,
            muted: false,
            soloed: false,
            armed: false,
            monitor: Monitor::Off,
            off: false,
        }
    }
}

impl PartialEq for Strip {
    /// 小数をビットまで見る (`SameBits`)。
    fn eq(&self, other: &Self) -> bool {
        // `..` を書かない: 項目を足すと、ここで比べ方を決めることになる。
        let Self {
            volume_db,
            pan,
            muted,
            soloed,
            armed,
            monitor,
            off,
        } = self;
        volume_db.same_bits(&other.volume_db)
            && pan.same_bits(&other.pan)
            && (*muted, *soloed, *armed, *off)
                == (other.muted, other.soloed, other.armed, other.off)
            && *monitor == other.monitor
    }
}

impl Strip {
    #[must_use]
    pub const fn get(&self, param: MixParam) -> f32 {
        match param {
            MixParam::VolumeDb => self.volume_db,
            MixParam::Pan => self.pan,
        }
    }

    pub(crate) fn value_mut(&mut self, param: MixParam) -> &mut f32 {
        match param {
            MixParam::VolumeDb => &mut self.volume_db,
            MixParam::Pan => &mut self.pan,
        }
    }

    pub(crate) const fn switch(&self, switch: Switch) -> bool {
        match switch {
            Switch::Muted => self.muted,
            Switch::Soloed => self.soloed,
            Switch::Armed => self.armed,
            Switch::Off => self.off,
        }
    }

    pub(crate) fn switch_mut(&mut self, switch: Switch) -> &mut bool {
        match switch {
            Switch::Muted => &mut self.muted,
            Switch::Soloed => &mut self.soloed,
            Switch::Armed => &mut self.armed,
            Switch::Off => &mut self.off,
        }
    }

    /// どの値も、表の範囲に入っているか。
    ///
    /// # Errors
    ///
    /// 入っていない最初の 1 つ。
    pub fn check(&self) -> Result<(), MixError> {
        let mut params = MixParam::ALL.into_iter();
        params.try_for_each(|param| param.check(self.get(param)))
    }
}

/// マスター。すべてのトラックの和が、出力の前に 1 度だけ通る。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Master {
    /// 音量 (dB)。
    pub volume_db: f32,
    /// 音量のあとの、デバイスチェーン (音源はない)。何も挿していなければ、音量を通った音が、そのまま出る。
    pub devices: Vec<Device>,
    /// チェーンの中のラック ([`crate::Rack`])。1 つもなければ、JSON には現れない。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<Rack>>", optional))]
    pub racks: Vec<Rack>,
    /// 曲の時間に沿って、マスターの値 (音量と、デバイスのパラメータ) を動かす線。決まりは [`crate::Track::lines`] と同じ。
    /// 1 つもなければ、JSON には現れない。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<Envelope>>", optional))]
    pub lines: Vec<Envelope>,
    /// マスターの値 (音量と、デバイスのパラメータ) を揺らす LFO。決まりは [`crate::Track::lfos`] と同じ。1 つもなければ、JSON には現れない。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<Lfo>>", optional))]
    pub lfos: Vec<Lfo>,
}

impl Default for Master {
    fn default() -> Self {
        Self {
            volume_db: MixParam::VolumeDb.descriptor().default,
            devices: Vec::new(),
            racks: Vec::new(),
            lines: Vec::new(),
            lfos: Vec::new(),
        }
    }
}

impl PartialEq for Master {
    /// 小数をビットまで見る (`SameBits`)。
    fn eq(&self, other: &Self) -> bool {
        let Self {
            volume_db,
            devices,
            racks,
            lines,
            lfos,
        } = self;
        volume_db.same_bits(&other.volume_db)
            && *devices == other.devices
            && *racks == other.racks
            && *lines == other.lines
            && *lfos == other.lfos
    }
}

/// [`MixParam`] の表の一覧。`show` とコマンドの結果に `mix_parameters` として入る。
/// 値を持たないのは [`crate::Catalog`] と同じ。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct MixCatalog;

impl Serialize for MixCatalog {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_seq(MixParam::ALL.map(MixParam::descriptor))
    }
}

impl<'de> Deserialize<'de> for MixCatalog {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        serde::de::IgnoredAny::deserialize(deserializer).map(|_| Self)
    }
}
