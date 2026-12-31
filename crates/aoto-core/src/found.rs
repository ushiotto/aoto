//! 断りに載せる「見つけた値」の、JSON での形。
//!
//! 断られるのは、おかしな値なので、JSON の数にならないもの (無限大、数でないもの) もある。そのまま書くと `null` になり、読み戻せない:
//! 断りが読めなければ、頼んだ側には、通ったかどうかも分からない。そういう値だけ、名前 (`"inf"`・`"-inf"`・`"NaN"`) で書く。

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::{LfoRate, ParamValue};

/// 見つけた数。
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(untagged)]
pub enum FoundNumber {
    Finite(f64),
    Other(NotFinite),
}

/// JSON の数にならない値。
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum NotFinite {
    #[serde(rename = "NaN")]
    NotANumber,
    #[serde(rename = "inf")]
    Infinite,
    #[serde(rename = "-inf")]
    NegativelyInfinite,
}

impl From<f64> for FoundNumber {
    fn from(value: f64) -> Self {
        if value.is_nan() {
            Self::Other(NotFinite::NotANumber)
        } else if value == f64::INFINITY {
            Self::Other(NotFinite::Infinite)
        } else if value == f64::NEG_INFINITY {
            Self::Other(NotFinite::NegativelyInfinite)
        } else {
            Self::Finite(value)
        }
    }
}

impl From<FoundNumber> for f64 {
    fn from(found: FoundNumber) -> Self {
        match found {
            FoundNumber::Finite(value) => value,
            FoundNumber::Other(NotFinite::NotANumber) => Self::NAN,
            FoundNumber::Other(NotFinite::Infinite) => Self::INFINITY,
            FoundNumber::Other(NotFinite::NegativelyInfinite) => Self::NEG_INFINITY,
        }
    }
}

/// `f64` の項目 (`#[serde(with = "found::double")]`)。
pub mod double {
    use super::{Deserialize, Deserializer, FoundNumber, Serialize, Serializer};

    #[expect(clippy::trivially_copy_pass_by_ref, reason = "serde の決めた形")]
    pub fn serialize<S: Serializer>(value: &f64, to: S) -> Result<S::Ok, S::Error> {
        FoundNumber::from(*value).serialize(to)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(from: D) -> Result<f64, D::Error> {
        FoundNumber::deserialize(from).map(f64::from)
    }
}

/// `f32` の項目 (`#[serde(with = "found::single")]`)。
pub mod single {
    use super::{Deserialize, Deserializer, FoundNumber, Serialize, Serializer};

    #[expect(clippy::trivially_copy_pass_by_ref, reason = "serde の決めた形")]
    pub fn serialize<S: Serializer>(value: &f32, to: S) -> Result<S::Ok, S::Error> {
        if value.is_finite() {
            // `f64` に広げてから書くと、`0.1` が `0.10000000149011612` になる。
            value.serialize(to)
        } else {
            FoundNumber::from(f64::from(*value)).serialize(to)
        }
    }

    #[expect(
        clippy::cast_possible_truncation,
        reason = "もとが f32 なので、いちばん近い f32 はもとの値"
    )]
    pub fn deserialize<'de, D: Deserializer<'de>>(from: D) -> Result<f32, D::Error> {
        FoundNumber::deserialize(from).map(|found| f64::from(found) as f32)
    }
}

/// 見つけたパラメータの値: [`ParamValue`] か、その数が JSON の数にならないとき。
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(untagged)]
pub enum FoundValue {
    Usual(ParamValue),
    Other(NotFinite),
}

/// パラメータの値の項目。
pub mod value {
    use super::{
        single, Deserialize, Deserializer, FoundValue, NotFinite, ParamValue, Serialize, Serializer,
    };

    #[expect(clippy::trivially_copy_pass_by_ref, reason = "serde の決めた形")]
    pub fn serialize<S: Serializer>(value: &ParamValue, to: S) -> Result<S::Ok, S::Error> {
        match value {
            ParamValue::Number(number) => single::serialize(number, to),
            choice => choice.serialize(to),
        }
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(from: D) -> Result<ParamValue, D::Error> {
        Ok(match FoundValue::deserialize(from)? {
            FoundValue::Usual(value) => value,
            FoundValue::Other(NotFinite::NotANumber) => ParamValue::Number(f32::NAN),
            FoundValue::Other(NotFinite::Infinite) => ParamValue::Number(f32::INFINITY),
            FoundValue::Other(NotFinite::NegativelyInfinite) => {
                ParamValue::Number(f32::NEG_INFINITY)
            }
        })
    }
}

/// 見つけた LFO の速さ。形は [`LfoRate`] と同じで、数だけが [`FoundNumber`]。
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum FoundRate {
    Beats(FoundNumber),
    Hz(FoundNumber),
}

/// LFO の速さの項目。
pub mod rate {
    use super::{Deserialize, Deserializer, FoundRate, LfoRate, Serialize, Serializer};

    pub fn serialize<S: Serializer>(rate: &LfoRate, to: S) -> Result<S::Ok, S::Error> {
        match *rate {
            LfoRate::Beats(beats) => FoundRate::Beats(beats.into()),
            LfoRate::Hz(hz) => FoundRate::Hz(hz.into()),
        }
        .serialize(to)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(from: D) -> Result<LfoRate, D::Error> {
        Ok(match FoundRate::deserialize(from)? {
            FoundRate::Beats(beats) => LfoRate::Beats(beats.into()),
            FoundRate::Hz(hz) => LfoRate::Hz(hz.into()),
        })
    }
}
