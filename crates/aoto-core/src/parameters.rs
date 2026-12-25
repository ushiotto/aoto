//! デバイスのパラメータ: 名前 ([`ParamId`])、値 ([`ParamValue`])、決まり ([`ParamDescriptor`])。
//!
//! # 1 つの表
//!
//! パラメータの範囲・単位・既定値・目盛りは、[`ParamId::descriptor`] の表だけが持つ。
//! コマンドの検査 ([`ParamDescriptor::check`])、読み込んだファイルの検査、CLI のヘルプ、`show` が返す一覧
//! ([`Catalog`])、画面のつまみは、どれもこの表を読む。範囲を別の場所に書かない。
//!
//! # 値
//!
//! 値は数か、選択肢 (音源・歪みの種類・フィルターの種類) のどれか。JSON では数か文字列、CLI でも同じ書き方
//! (`-3`、`lowpass`)。選択肢の名前は、種類をまたいで重ならない (重なると、どの種類の値か決まらない。
//! `every_choice_has_its_own_name` が確かめる)。
//!
//! 通らない値 (範囲の外、数でないもの、そのパラメータの選択肢でないもの、そのデバイスにないパラメータ) は、
//! 型つきのエラー ([`ParamError`]) で断り、何も変えない。

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

use crate::devices::DeviceKind;
use crate::project::{Distortion, Filter, Instrument, SameBits};

/// パラメータの名前。どれも、1 つの種類のデバイス ([`ParamId::device`]) のもの。
///
/// 足したら、[`ParamId::descriptor`] と [`DeviceKind::params`]、デバイスの値の読み書き
/// ([`crate::DeviceSettings::get`]) に書くまでコンパイルが通らない。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(
    feature = "cli",
    derive(clap::ValueEnum),
    value(rename_all = "snake_case")
)]
#[serde(rename_all = "snake_case")]
pub enum ParamId {
    /// 音源の種類 (saw、kick、hat)
    Instrument,
    /// 歪みの入力ゲイン (dB)。0 で歪みなし
    DriveDb,
    /// 歪みの種類 (fold、clip)
    Distortion,
    /// ビットクラッシャーのビット数。0 でオフ
    CrushBits,
    /// ビットクラッシャーのサンプルレート (Hz)。0 でオフ
    CrushRateHz,
    /// フィルターの種類 (off、lowpass、highpass、bandpass)
    Filter,
    /// フィルターのカットオフ (Hz)
    CutoffHz,
    /// フィルターのレゾナンス
    Resonance,
    /// 音量 (dB)
    GainDb,
}

/// パラメータの値。
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(
    untagged,
    expecting = "a number, or the name of a choice (an instrument, a distortion or a filter)"
)]
pub enum ParamValue {
    Number(f32),
    Instrument(Instrument),
    Distortion(Distortion),
    Filter(Filter),
}

impl From<f32> for ParamValue {
    fn from(value: f32) -> Self {
        Self::Number(value)
    }
}

impl From<u8> for ParamValue {
    fn from(value: u8) -> Self {
        Self::Number(f32::from(value))
    }
}

impl From<Instrument> for ParamValue {
    fn from(value: Instrument) -> Self {
        Self::Instrument(value)
    }
}

impl From<Distortion> for ParamValue {
    fn from(value: Distortion) -> Self {
        Self::Distortion(value)
    }
}

impl From<Filter> for ParamValue {
    fn from(value: Filter) -> Self {
        Self::Filter(value)
    }
}

impl SameBits for ParamValue {
    fn same_bits(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Number(a), Self::Number(b)) => a.same_bits(b),
            _ => self == other,
        }
    }
}

impl ParamValue {
    /// 選択肢なら、その名前 (JSON と CLI での書き方)。
    #[must_use]
    pub const fn choice_name(self) -> Option<&'static str> {
        match self {
            Self::Number(_) => None,
            Self::Instrument(value) => Some(value.name()),
            Self::Distortion(value) => Some(value.name()),
            Self::Filter(value) => Some(value.name()),
        }
    }

    /// 数なら、その値。
    #[must_use]
    pub const fn number(self) -> Option<f32> {
        match self {
            Self::Number(value) => Some(value),
            Self::Instrument(_) | Self::Distortion(_) | Self::Filter(_) => None,
        }
    }

    /// すべての選択肢 (どのパラメータのものも)。
    fn choices() -> impl Iterator<Item = Self> {
        let instruments = Instrument::ALL.iter().copied().map(Self::Instrument);
        let distortions = Distortion::ALL.iter().copied().map(Self::Distortion);
        let filters = Filter::ALL.iter().copied().map(Self::Filter);
        instruments.chain(distortions).chain(filters)
    }
}

impl fmt::Display for ParamValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match (self, self.choice_name()) {
            (Self::Number(value), _) => write!(f, "{value}"),
            (_, Some(name)) => f.write_str(name),
            (_, None) => Ok(()),
        }
    }
}

/// CLI に書かれた値が読めなかった理由。
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("expected a number or the name of a choice, found \"{0}\"")]
pub struct InvalidParamValue(String);

impl FromStr for ParamValue {
    type Err = InvalidParamValue;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        if let Some(choice) = Self::choices().find(|choice| choice.choice_name() == Some(text)) {
            return Ok(choice);
        }
        text.parse()
            .map(Self::Number)
            .map_err(|_| InvalidParamValue(text.to_owned()))
    }
}

/// 値の単位。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum Unit {
    Db,
    Hz,
    Bits,
    /// 単位なし (0 から 1 の量、選択肢)。
    None,
}

impl Unit {
    /// 値のあとに付ける書き方 (`" dB"`)。単位なしは空。
    #[must_use]
    pub const fn suffix(self) -> &'static str {
        match self {
            Self::Db => " dB",
            Self::Hz => " Hz",
            Self::Bits => " bits",
            Self::None => "",
        }
    }
}

/// つまみの目盛りの取り方。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum Scaling {
    /// 等間隔。
    Linear,
    /// 比で等間隔 (周波数)。
    Logarithmic,
    /// とびとびの値 (整数、選択肢)。
    Discrete,
}

/// 値が変わったとき、エンジンがどう追いかけるか。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum Smoothing {
    /// 短い時間をかけて、まっすぐ目標へ向かう (つまみを動かしても、段にならない)。
    Ramp,
    /// 次のブロックの最初のフレームで切り替わる。
    Step,
}

/// 取れる値の範囲。
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(untagged)]
pub enum Range {
    /// `min` 以上 `max` 以下の数。`off` があれば、その値 (範囲の外にある「オフ」) も取れる。`integer` なら整数だけ。
    Number {
        min: f32,
        max: f32,
        off: Option<f32>,
        integer: bool,
    },
    /// 選択肢のどれか。
    Choice { choices: &'static [ParamValue] },
}

/// パラメータ 1 つの決まり。[`ParamId::descriptor`] が返す。
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct ParamDescriptor {
    pub id: ParamId,
    /// このパラメータを持つデバイスの種類。
    pub device: DeviceKind,
    /// 画面やヘルプに出す名前。
    pub label: &'static str,
    pub unit: Unit,
    pub range: Range,
    /// 新しく挿したデバイスでの値。
    pub default: ParamValue,
    pub scaling: Scaling,
    pub smoothing: Smoothing,
}

/// 値が通らなかった理由。
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum ParamError {
    /// 範囲の外。`allowed` は、取れる値の説明 ([`ParamDescriptor::allowed`])。
    #[error("{param} must be {allowed}, found {found}")]
    OutOfRange {
        param: ParamId,
        allowed: String,
        found: f32,
    },
    /// 数ではない (NaN)。
    #[error("{param} must be {allowed}, found a value that is not a number")]
    NotANumber { param: ParamId, allowed: String },
    /// 整数のパラメータに、端数のある数。
    #[error("{param} must be {allowed}, found {found}")]
    NotAnInteger {
        param: ParamId,
        allowed: String,
        found: f32,
    },
    /// そのパラメータの選択肢ではない (数のパラメータに選択肢、選択肢のパラメータに数や別の種類の選択肢)。
    #[error("{param} must be {allowed}, found {found}")]
    NotAChoice {
        param: ParamId,
        allowed: String,
        found: ParamValue,
    },
    /// そのデバイスにはないパラメータ。
    #[error("a {device} device has no parameter {param}: it has {}", names(device.params()))]
    NoSuchParam { device: DeviceKind, param: ParamId },
}

fn names(params: &[ParamId]) -> String {
    let names: Vec<&str> = params.iter().map(|param| param.name()).collect();
    names.join(", ")
}

impl fmt::Display for ParamId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

const fn number(min: f32, max: f32) -> Range {
    Range::Number {
        min,
        max,
        off: None,
        integer: false,
    }
}

const INSTRUMENTS: &[ParamValue] = &[
    ParamValue::Instrument(Instrument::Saw),
    ParamValue::Instrument(Instrument::Kick),
    ParamValue::Instrument(Instrument::Hat),
];
const DISTORTIONS: &[ParamValue] = &[
    ParamValue::Distortion(Distortion::Fold),
    ParamValue::Distortion(Distortion::Clip),
];
const FILTERS: &[ParamValue] = &[
    ParamValue::Filter(Filter::Off),
    ParamValue::Filter(Filter::Lowpass),
    ParamValue::Filter(Filter::Highpass),
    ParamValue::Filter(Filter::Bandpass),
];

impl ParamId {
    /// すべてのパラメータ。デバイスの種類の順 ([`DeviceKind::ALL`])、その中では [`DeviceKind::params`] の順。
    pub fn all() -> impl Iterator<Item = Self> {
        DeviceKind::ALL
            .iter()
            .flat_map(|kind| kind.params().iter().copied())
    }

    /// JSON と CLI での名前。
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Instrument => "instrument",
            Self::DriveDb => "drive_db",
            Self::Distortion => "distortion",
            Self::CrushBits => "crush_bits",
            Self::CrushRateHz => "crush_rate_hz",
            Self::Filter => "filter",
            Self::CutoffHz => "cutoff_hz",
            Self::Resonance => "resonance",
            Self::GainDb => "gain_db",
        }
    }

    /// このパラメータを持つデバイスの種類。
    #[must_use]
    pub const fn device(self) -> DeviceKind {
        self.descriptor().device
    }

    /// このパラメータの決まり。範囲・単位・既定値・目盛りの、ただ 1 つの定義。
    #[must_use]
    pub const fn descriptor(self) -> ParamDescriptor {
        let (device, label, unit, range, default, scaling, smoothing) = match self {
            Self::Instrument => (
                DeviceKind::Instrument,
                "Instrument",
                Unit::None,
                Range::Choice {
                    choices: INSTRUMENTS,
                },
                ParamValue::Instrument(Instrument::Saw),
                Scaling::Discrete,
                Smoothing::Step,
            ),
            Self::DriveDb => (
                DeviceKind::Drive,
                "Drive",
                Unit::Db,
                number(0.0, 48.0),
                ParamValue::Number(0.0),
                Scaling::Linear,
                Smoothing::Step,
            ),
            Self::Distortion => (
                DeviceKind::Drive,
                "Distortion",
                Unit::None,
                Range::Choice {
                    choices: DISTORTIONS,
                },
                ParamValue::Distortion(Distortion::Fold),
                Scaling::Discrete,
                Smoothing::Step,
            ),
            Self::CrushBits => (
                DeviceKind::Crush,
                "Bits",
                Unit::Bits,
                Range::Number {
                    min: 1.0,
                    max: 16.0,
                    off: Some(0.0),
                    integer: true,
                },
                ParamValue::Number(0.0),
                Scaling::Discrete,
                Smoothing::Step,
            ),
            Self::CrushRateHz => (
                DeviceKind::Crush,
                "Rate",
                Unit::Hz,
                Range::Number {
                    min: 50.0,
                    max: 48_000.0,
                    off: Some(0.0),
                    integer: false,
                },
                ParamValue::Number(0.0),
                Scaling::Logarithmic,
                Smoothing::Step,
            ),
            Self::Filter => (
                DeviceKind::Filter,
                "Filter",
                Unit::None,
                Range::Choice { choices: FILTERS },
                ParamValue::Filter(Filter::Off),
                Scaling::Discrete,
                Smoothing::Step,
            ),
            Self::CutoffHz => (
                DeviceKind::Filter,
                "Cutoff",
                Unit::Hz,
                number(20.0, 20_000.0),
                ParamValue::Number(1_000.0),
                Scaling::Logarithmic,
                Smoothing::Ramp,
            ),
            Self::Resonance => (
                DeviceKind::Filter,
                "Resonance",
                Unit::None,
                number(0.0, 1.0),
                ParamValue::Number(0.0),
                Scaling::Linear,
                Smoothing::Ramp,
            ),
            Self::GainDb => (
                DeviceKind::Gain,
                "Gain",
                Unit::Db,
                number(-70.0, 24.0),
                ParamValue::Number(0.0),
                Scaling::Linear,
                Smoothing::Ramp,
            ),
        };
        ParamDescriptor {
            id: self,
            device,
            label,
            unit,
            range,
            default,
            scaling,
            smoothing,
        }
    }

    /// `value` が、このパラメータの値として通るか。
    ///
    /// # Errors
    ///
    /// [`ParamDescriptor::check`] と同じ。
    pub fn check(self, value: ParamValue) -> Result<(), ParamError> {
        self.descriptor().check(value)
    }
}

impl ParamDescriptor {
    /// 取れる値の説明 (`between -70 and 24 dB`、`one of off, lowpass, highpass, bandpass`)。
    /// エラーの文と CLI のヘルプが、同じこの文を使う。
    #[must_use]
    pub fn allowed(&self) -> String {
        let unit = self.unit.suffix();
        match self.range {
            Range::Number {
                min,
                max,
                off,
                integer,
            } => {
                let kind = if integer { "a whole number " } else { "" };
                let off = off.map_or_else(String::new, |off| format!("{off} (off) or "));
                format!("{off}{kind}between {min} and {max}{unit}")
            }
            Range::Choice { choices } => {
                let names: Vec<&str> = choices.iter().filter_map(|c| c.choice_name()).collect();
                format!("one of {}", names.join(", "))
            }
        }
    }

    /// `value` が、このパラメータの値として通るか。0 の符号は見ない (-0.0 は 0.0 と同じに扱う)。
    ///
    /// # Errors
    ///
    /// 範囲の外、NaN、整数でない、このパラメータの選択肢でない、のどれか。
    pub fn check(&self, value: ParamValue) -> Result<(), ParamError> {
        let param = self.id;
        let allowed = || self.allowed();
        match (self.range, value) {
            (
                Range::Number {
                    min,
                    max,
                    off,
                    integer,
                },
                ParamValue::Number(found),
            ) => {
                if found.is_nan() {
                    return Err(ParamError::NotANumber {
                        param,
                        allowed: allowed(),
                    });
                }
                if off.is_some_and(|off| off == found) {
                    return Ok(());
                }
                if !(min..=max).contains(&found) {
                    return Err(ParamError::OutOfRange {
                        param,
                        allowed: allowed(),
                        found,
                    });
                }
                if integer && found.fract() != 0.0 {
                    return Err(ParamError::NotAnInteger {
                        param,
                        allowed: allowed(),
                        found,
                    });
                }
                Ok(())
            }
            (Range::Choice { choices }, found) if choices.contains(&found) => Ok(()),
            (_, found) => Err(ParamError::NotAChoice {
                param,
                allowed: allowed(),
                found,
            }),
        }
    }

    /// コマンドが保存する形にした `value`: -0.0 は 0.0 にする (JSON を往復すると符号が変わりうるので、保存しない)。
    #[must_use]
    pub fn canonical(&self, value: ParamValue) -> ParamValue {
        if value.number() == Some(0.0) {
            ParamValue::Number(0.0)
        } else {
            value
        }
    }
}

/// すべてのパラメータの決まりの一覧。`show` やコマンドの結果 ([`crate::ProjectView`]) に `parameters` として入る。
///
/// 値を持たない: JSON に書くときは、いつも [`ParamId::descriptor`] の表を書く。読むときは、中身を見ずに読み飛ばす
/// (表は、読む側の aoto が自分で持っている)。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Catalog;

impl Catalog {
    /// 一覧の中身。
    pub fn descriptors() -> impl Iterator<Item = ParamDescriptor> {
        ParamId::all().map(ParamId::descriptor)
    }
}

impl Serialize for Catalog {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_seq(Self::descriptors())
    }
}

impl<'de> Deserialize<'de> for Catalog {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        serde::de::IgnoredAny::deserialize(deserializer).map(|_| Self)
    }
}
