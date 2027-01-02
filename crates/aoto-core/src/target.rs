//! 線・LFO・手が動かす先 ([`EnvelopeTarget`]) の、指し方と書き方。

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

use crate::command::CommandError;
use crate::devices::DeviceKind;
use crate::ids::{
    driven_device, DeviceId, DeviceRef, InvalidSelector, MacroId, MacroRef, TrackId, TrackRef,
};
use crate::mixer::MixParam;
use crate::overrides::macro_share;
use crate::parameters::{Automation, ParamId, ParamValue};

/// エンベロープが動かす先。`D` / `T` は、デバイスとリターンの指し方: プロジェクトの中では ID、コマンドでは番号か ID。
///
/// `/` で区切って書く (CLI): `device_param/3/cutoff_hz`、`track_mix/volume_db`、`send_level/7`。
/// トラックは書かない: いつも、クリップのあるトラック。
///
/// `M` は、ラックのマクロの指し方 (`macro/1.2`)。マクロを動かせるのは線だけで、その線は、計画を作るときに、先ごとの線に開く。だから、そのあとの
/// もの (エンジン) と、先 1 つずつを見るもの (上書き・手・LFO) の型では [`NoMacro`] で、マクロの先は作れない。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum EnvelopeTarget<D, T, M = NoMacro> {
    /// デバイスのパラメータ。
    DeviceParam { device: D, param: ParamId },
    /// ストリップの音量・パン。
    TrackMix { param: MixParam },
    /// リターンへのセンドの量 (もうあるセンドだけ)。
    SendLevel { to: T },
    /// ラックのマクロの位置 (0 から 1)。動かせるのは、線だけ。
    Macro { r#macro: M },
}

/// プロジェクトの中の先 (ID で指す)。
pub type Automated = EnvelopeTarget<DeviceId, TrackId>;
/// コマンドの中の先 (番号か ID で指す)。
pub type EnvelopeTargetRef = EnvelopeTarget<DeviceRef, TrackRef>;
/// プロジェクトの中の、線の先: [`Automated`] か、ラックのマクロ。
pub type LineTarget = EnvelopeTarget<DeviceId, TrackId, MacroId>;
/// コマンドの中の、線の先。
pub type LineTargetRef = EnvelopeTarget<DeviceRef, TrackRef, MacroRef>;

/// 値のない型: マクロが先にならないところの、[`EnvelopeTarget`] の `M`。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(type = "never"))]
pub enum NoMacro {}

/// マクロを、先にできないところに書いたとき。
const ONLY_LINES: &str = "only a line moves a macro: aim at one of the parameters it turns";

impl fmt::Display for NoMacro {
    fn fmt(&self, _: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {}
    }
}

impl FromStr for NoMacro {
    type Err = InvalidSelector;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        Err(InvalidSelector::because(format!(
            "{ONLY_LINES} (found macro/{text})"
        )))
    }
}

impl Serialize for NoMacro {
    fn serialize<S: serde::Serializer>(&self, _: S) -> Result<S::Ok, S::Error> {
        match *self {}
    }
}

impl<'de> Deserialize<'de> for NoMacro {
    fn deserialize<D: serde::Deserializer<'de>>(_: D) -> Result<Self, D::Error> {
        Err(serde::de::Error::custom(ONLY_LINES))
    }
}

impl From<Automated> for LineTarget {
    fn from(target: Automated) -> Self {
        match target {
            EnvelopeTarget::DeviceParam { device, param } => Self::DeviceParam { device, param },
            EnvelopeTarget::TrackMix { param } => Self::TrackMix { param },
            EnvelopeTarget::SendLevel { to } => Self::SendLevel { to },
        }
    }
}

impl From<Automated> for LineTargetRef {
    fn from(target: Automated) -> Self {
        LineTarget::from(target).into()
    }
}

impl From<EnvelopeTargetRef> for LineTargetRef {
    fn from(target: EnvelopeTargetRef) -> Self {
        match target {
            EnvelopeTarget::DeviceParam { device, param } => Self::DeviceParam { device, param },
            EnvelopeTarget::TrackMix { param } => Self::TrackMix { param },
            EnvelopeTarget::SendLevel { to } => Self::SendLevel { to },
        }
    }
}

impl<D, T, M> EnvelopeTarget<D, T, M> {
    /// マクロでなければ、同じ先。マクロなら、その指し方。
    ///
    /// # Errors
    ///
    /// 先がマクロのとき。
    pub fn straight(self) -> Result<EnvelopeTarget<D, T>, M> {
        Ok(match self {
            Self::DeviceParam { device, param } => EnvelopeTarget::DeviceParam { device, param },
            Self::TrackMix { param } => EnvelopeTarget::TrackMix { param },
            Self::SendLevel { to } => EnvelopeTarget::SendLevel { to },
            Self::Macro { r#macro } => return Err(r#macro),
        })
    }
}

impl<D: fmt::Display, T: fmt::Display, M: fmt::Display> fmt::Display for EnvelopeTarget<D, T, M> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::DeviceParam { device, param } => write!(f, "device_param/{device}/{param}"),
            Self::TrackMix { param } => write!(f, "track_mix/{param}"),
            Self::SendLevel { to } => write!(f, "send_level/{to}"),
            Self::Macro { r#macro } => write!(f, "macro/{macro}"),
        }
    }
}

/// 同じ先を、ID で指す。
impl From<LineTarget> for LineTargetRef {
    fn from(target: LineTarget) -> Self {
        match target {
            EnvelopeTarget::DeviceParam { device, param } => Self::DeviceParam {
                device: device.into(),
                param,
            },
            EnvelopeTarget::TrackMix { param } => Self::TrackMix { param },
            EnvelopeTarget::SendLevel { to } => Self::SendLevel { to: to.into() },
            EnvelopeTarget::Macro { r#macro } => Self::Macro {
                r#macro: MacroRef::Id { id: r#macro },
            },
        }
    }
}

/// 同じ先を、ID で指す。
impl From<Automated> for EnvelopeTargetRef {
    fn from(target: Automated) -> Self {
        match target {
            EnvelopeTarget::DeviceParam { device, param } => Self::DeviceParam {
                device: device.into(),
                param,
            },
            EnvelopeTarget::TrackMix { param } => Self::TrackMix { param },
            EnvelopeTarget::SendLevel { to } => Self::SendLevel { to: to.into() },
        }
    }
}

/// マクロの指し方 (か、指せないこと) と、先を書き間違えたときに言う、書き方のすべて。
pub trait Spelled: FromStr<Err = InvalidSelector> {
    const TARGETS: &'static str;
}

impl Spelled for MacroRef {
    const TARGETS: &'static str = "a target as device_param/<device>/<param>, track_mix/<param>, send_level/<return track> or macro/<rack>.<macro>";
}

impl Spelled for NoMacro {
    const TARGETS: &'static str =
        "a target as device_param/<device>/<param>, track_mix/<param> or send_level/<return track>";
}

impl<M: Spelled> FromStr for EnvelopeTarget<DeviceRef, TrackRef, M> {
    type Err = InvalidSelector;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let wrong = || InvalidSelector::expected(M::TARGETS, text);
        let words: Vec<&str> = text.split('/').collect();
        Ok(match words.as_slice() {
            ["device_param", device, param] => Self::DeviceParam {
                device: driven_device(device)?,
                param: ParamId::all()
                    .find(|own| own.name() == *param)
                    .ok_or_else(wrong)?,
            },
            ["track_mix", param] => Self::TrackMix {
                param: MixParam::ALL
                    .into_iter()
                    .find(|own| own.name() == *param)
                    .ok_or_else(wrong)?,
            },
            ["send_level", to] => Self::SendLevel {
                to: to.parse().map_err(|_| wrong())?,
            },
            ["macro", own] => Self::Macro {
                r#macro: own.parse()?,
            },
            _ => return Err(wrong()),
        })
    }
}

impl Automated {
    /// ノート 1 つずつが、別々の値を聞けるか: 鳴っている音にも効く、音源の値だけ。
    #[must_use]
    pub fn sways_with_notes(self) -> bool {
        matches!(self, Self::DeviceParam { param, .. }
            if DeviceKind::Instrument.params().contains(&param)
                && param.descriptor().automation == Automation::Linear)
    }
}

impl LineTarget {
    /// 点に書く値を確かめ、つまみと同じ形にして返す。マクロなら、0 から 1 の位置。
    ///
    /// # Errors
    ///
    /// その先が取れない値のとき。
    pub fn accept(self, value: ParamValue) -> Result<ParamValue, CommandError> {
        match self.straight() {
            Ok(own) => own.accept(value),
            Err(_) => Ok(ParamValue::Number(macro_share(value)? + 0.0)),
        }
    }

    /// どう動かせるか。マクロの位置には、線を引ける。
    #[must_use]
    pub fn automation(self) -> Automation {
        self.straight()
            .map_or(Automation::Linear, |own| own.automation())
    }

    /// デバイスのパラメータなら、そのデバイス。
    #[must_use]
    pub const fn device(&self) -> Option<DeviceId> {
        match *self {
            Self::DeviceParam { device, .. } => Some(device),
            Self::TrackMix { .. } | Self::SendLevel { .. } | Self::Macro { .. } => None,
        }
    }

    /// デバイスのパラメータなら、その名前。
    pub(crate) const fn param(&self) -> Option<ParamId> {
        match *self {
            Self::DeviceParam { param, .. } => Some(param),
            Self::TrackMix { .. } | Self::SendLevel { .. } | Self::Macro { .. } => None,
        }
    }
}
