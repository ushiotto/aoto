//! マクロ: ラックの中のパラメータを、1 つのつまみでまとめて回すもの。
//!
//! [`Macro`] は、ラックの表 ([`crate::Rack::macros`]) の一部。覚えているのは、つまみの位置 (0 から 1) と、先 ([`MacroTarget`]) ごとの範囲だけで、
//! 音を決めるのは、いつも先のデバイスの値。だから、先を直に回せば、マクロの位置とはずれる。
//!
//! # 決まり
//!
//! 見るのは [`crate::check_racks`] (中身は、この [`check`]):
//!
//! 1. ラックに [`MAX_MACROS_PER_RACK`] 個、マクロに先が [`MAX_MACRO_TARGETS`] 個、名前は [`MAX_MACRO_NAME_BYTES`] バイトまで。先はなくてもよい。
//! 2. 位置は 0 から 1。
//! 3. 先は、同じラックの中のデバイスの、線の引けるパラメータ ([`Automation::Linear`])。
//! 4. 範囲は、パラメータの下の端から上の端まで。「オフ」は範囲の外なので、マクロでは届かない。`from` > `to` なら逆向き。
//! 5. 先は、デバイスの ID とパラメータの名前の順。1 つのパラメータを回すマクロは、1 つまで。
//!
//! デバイスがラックからいなくなれば、それを指す先だけが外れる ([`release`])。

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::devices::Device;
use crate::ids::{DeviceId, MacroId};
use crate::mapping::{Dial, MapRange};
use crate::parameters::{Automation, ParamId, Range};
use crate::project::SameBits;
use crate::racks::{Rack, RackError};

/// ラック 1 つに置けるマクロの数の上限。
pub const MAX_MACROS_PER_RACK: usize = 8;

/// マクロ 1 つが回せるパラメータの数の上限。
pub const MAX_MACRO_TARGETS: usize = 8;

/// マクロの名前の長さの上限 (バイト)。わけは [`crate::MAX_CHAIN_NAME_BYTES`] と同じ。
pub const MAX_MACRO_NAME_BYTES: usize = 255;

/// マクロ 1 つ。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Macro {
    pub id: MacroId,
    pub name: String,
    /// つまみの位置 (0 から 1)。
    pub value: f32,
    /// 回すパラメータ (デバイスの ID と、パラメータの名前の順)。
    pub targets: Vec<MacroTarget>,
}

/// マクロの先 1 つ。
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct MacroTarget {
    pub device: DeviceId,
    pub param: ParamId,
    /// マクロが 0 のときの値 (単位はパラメータのもの)。
    pub from: f32,
    /// マクロが 1 のときの値。`from` より小さければ、逆向き。
    pub to: f32,
}

impl PartialEq for Macro {
    /// 小数をビットまで見る (`SameBits`)。
    fn eq(&self, other: &Self) -> bool {
        let Self {
            id,
            name,
            value,
            targets,
        } = self;
        *id == other.id
            && *name == other.name
            && value.same_bits(&other.value)
            && *targets == other.targets
    }
}

impl PartialEq for MacroTarget {
    /// 小数をビットまで見る (`SameBits`)。
    fn eq(&self, other: &Self) -> bool {
        let Self {
            device,
            param,
            from,
            to,
        } = self;
        (*device, *param) == (other.device, other.param)
            && from.same_bits(&other.from)
            && to.same_bits(&other.to)
    }
}

impl MacroTarget {
    /// マクロの位置が `value` (0 から 1) のときの、先の値。つまみの目盛りの上で、まっすぐ動く (MIDI の割り当てと同じ)。
    #[must_use]
    pub fn at(&self, value: f32) -> f32 {
        Dial::Param(self.param).at(self.range(), f64::from(value))
    }

    const fn range(&self) -> MapRange {
        MapRange {
            from: self.from,
            to: self.to,
        }
    }

    /// 先の並び順 (LFO の先と同じ)。
    pub(crate) fn order(&self) -> (DeviceId, &'static str) {
        (self.device, self.param.name())
    }
}

/// `rack` のマクロが、決まり (モジュールの先頭) どおりか。ラックのデバイスは、もう `devices` と合っている。
///
/// ファイルから来た表のために、数を先に見る。
///
/// # Errors
///
/// 決まりに反するとき。最初に見つけた 1 つ。
pub(crate) fn check(rack: &Rack, devices: &[Device]) -> Result<(), RackError> {
    if rack.macros.len() > MAX_MACROS_PER_RACK {
        return Err(RackError::TooManyMacros { rack: rack.id });
    }
    let mut turned = BTreeSet::new();
    for own in &rack.macros {
        let id = own.id;
        if own.targets.len() > MAX_MACRO_TARGETS {
            return Err(RackError::TooManyMacroTargets { id });
        }
        if own.name.len() > MAX_MACRO_NAME_BYTES {
            return Err(RackError::LongMacroName { id });
        }
        if !(0.0..=1.0).contains(&own.value) {
            return Err(RackError::MacroValue { id });
        }
        let mut before = None;
        for target in &own.targets {
            let place = target.order();
            if before.is_some_and(|before| before >= place) {
                return Err(RackError::MacroUnsorted { id });
            }
            before = Some(place);
            check_target(rack, devices, id, target)?;
            if !turned.insert(place) {
                let (device, param) = (target.device, target.param);
                return Err(RackError::MacroContested { device, param });
            }
        }
    }
    Ok(())
}

fn check_target(
    rack: &Rack,
    devices: &[Device],
    id: MacroId,
    target: &MacroTarget,
) -> Result<(), RackError> {
    let (device, param) = (target.device, target.param);
    let inside = rack.devices().any(|own| own == device);
    let found = devices.iter().find(|own| inside && own.id == device);
    let rack = rack.id;
    let found = found.ok_or(RackError::MacroOutside { rack, id, device })?;
    let descriptor = param.descriptor();
    if descriptor.device != found.kind() {
        return Err(RackError::MacroParam { id, device, param });
    }
    let (Automation::Linear, Range::Number { min, max, .. }) =
        (descriptor.automation, descriptor.range)
    else {
        return Err(RackError::MacroNotLinear { id, param });
    };
    let full = min..=max;
    if !full.contains(&target.from) || !full.contains(&target.to) {
        return Err(RackError::MacroRange { id, param });
    }
    Ok(())
}

/// もうラックの中にいないデバイスを指す先を外す。マクロは、先がなくなっても、位置と名前ごと残る。
pub(crate) fn release(racks: &mut [Rack]) {
    for rack in racks {
        let inside: Vec<DeviceId> = rack.devices().collect();
        for own in &mut rack.macros {
            own.targets.retain(|own| inside.contains(&own.device));
            // 履歴の大きさは中身で数えるので、中身より大きな容量を取らない。
            own.targets.shrink_to_fit();
        }
    }
}
