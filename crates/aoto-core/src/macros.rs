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

use crate::change::Change;
use crate::devices::Device;
use crate::ids::{DeviceId, Host, MacroId, RackId, TrackId};
use crate::mapping::{Dial, MapRange};
use crate::parameters::{Automation, ParamId, ParamValue, Range};
use crate::project::SameBits;
use crate::racks::{Rack, RackError};
use crate::target::Automated;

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

/// つまみの端から端までの中で、これより離れた先は、マクロからずれている (画面の言うずれと同じ。32-bit の丸めは、ずれに数えない)。
const DRIFT: f64 = 0.0005;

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

impl Macro {
    /// `device` の `param` を先にする。もう先なら、範囲を替える。`range` の書いていない端は、いまのまま (新しい先なら、パラメータの端)。
    ///
    /// はじめの先を足したら、つまみの位置を、いまの値のところに合わせる。値のほうは、どの先も変えない。先になれるかと、範囲が中かは、
    /// ラックの検査 ([`check`]) が見る。
    ///
    /// # Errors
    ///
    /// デバイスに、そのパラメータがないとき。
    pub(crate) fn map(
        &mut self,
        device: &Device,
        param: ParamId,
        (from, to): (Option<f32>, Option<f32>),
    ) -> Result<(), RackError> {
        let now = device.settings.get(param).ok_or(RackError::MacroParam {
            id: self.id,
            device: device.id,
            param,
        })?;
        let dial = Dial::Param(param);
        let full = dial.full();
        let mut target = MacroTarget {
            device: device.id,
            param,
            from: full.from,
            to: full.to,
        };
        let place = target.order();
        let known = self
            .targets
            .binary_search_by_key(&place, MacroTarget::order);
        if let Some(own) = known.ok().and_then(|at| self.targets.get(at)) {
            target = *own;
        }
        // -0.0 は 0.0 にする (`crate::ParamDescriptor::canonical` と同じ理由)。
        target.from = from.map_or(target.from, |value| value + 0.0);
        target.to = to.map_or(target.to, |value| value + 0.0);
        if let (true, ParamValue::Number(now)) = (self.targets.is_empty(), now) {
            #[expect(
                clippy::cast_possible_truncation,
                reason = "0 から 1 の位置を f32 に丸めるだけ"
            )]
            let share = dial.share(target.range(), now) as f32;
            // 無限大の範囲では NaN になる。位置はそのままにして、範囲のほうを検査に断らせる。
            if (0.0..=1.0).contains(&share) {
                self.value = share + 0.0;
            }
        }
        match known {
            Ok(at) => {
                if let Some(own) = self.targets.get_mut(at) {
                    *own = target;
                }
            }
            Err(at) => self.targets.insert(at, target),
        }
        Ok(())
    }

    /// つまみの位置にできる値か (決まり 2)。
    ///
    /// # Errors
    ///
    /// 0 から 1 ではないとき (NaN も)。
    pub(crate) fn check_value(&self, value: f32) -> Result<(), RackError> {
        if (0.0..=1.0).contains(&value) {
            return Ok(());
        }
        Err(RackError::MacroValue { id: self.id })
    }

    /// 先を 1 つ外す。
    ///
    /// # Errors
    ///
    /// 先ではないとき。
    pub(crate) fn unmap(&mut self, device: DeviceId, param: ParamId) -> Result<(), RackError> {
        let own = |own: &MacroTarget| (own.device, own.param) == (device, param);
        let at = self.targets.iter().position(own);
        let id = self.id;
        let at = at.ok_or(RackError::MacroNotMapped { id, device, param })?;
        self.targets.remove(at);
        Ok(())
    }
}

/// デバイスがラックからいなくなって、マクロが失った先 1 つ。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct DroppedMacroTarget {
    pub track: Host<TrackId>,
    pub rack: RackId,
    pub r#macro: MacroId,
    pub device: DeviceId,
    pub param: ParamId,
}

/// `changes` で、デバイスがラックからいなくなって、マクロが失った先。マクロごと消えたものと、自分で外したものは、入らない。
pub(crate) fn dropped(changes: &[Change]) -> Vec<DroppedMacroTarget> {
    let mut found = Vec::new();
    for change in changes {
        let Change::Racks {
            track_id,
            before,
            after,
        } = change
        else {
            continue;
        };
        for rack in after {
            let was = before.iter().find(|own| own.id == rack.id);
            for old in was.iter().flat_map(|own| &own.macros) {
                let inside = |own: &MacroTarget| rack.devices().any(|id| id == own.device);
                let gone = old.targets.iter().filter(|own| !inside(own));
                found.extend(gone.map(|own| DroppedMacroTarget {
                    track: *track_id,
                    rack: rack.id,
                    r#macro: old.id,
                    device: own.device,
                    param: own.param,
                }));
            }
        }
    }
    found
}

impl Rack {
    /// マクロ `id` の呼び名: 名前か、なければ、画面と同じ `M2` (番号は 1 始まり)。
    pub(crate) fn caption(&self, id: MacroId) -> Option<String> {
        let mut all = (1..).zip(&self.macros);
        let (number, own) = all.find(|(_, own)| own.id == id)?;
        Some(if own.name.is_empty() {
            format!("M{number}")
        } else {
            own.name.clone()
        })
    }
}

/// `racks` の中で、`target` を回すマクロ。
pub(crate) fn turning(racks: &[Rack], target: Automated) -> Option<&Macro> {
    let Automated::DeviceParam { device, param } = target else {
        return None;
    };
    let turns = |own: &MacroTarget| (own.device, own.param) == (device, param);
    let mut macros = racks.iter().flat_map(|own| &own.macros);
    macros.find(|own| own.targets.iter().any(turns))
}

/// 表の違いが、マクロの位置だけなら、動いたマクロと、前と後の位置。ほかも違えば `None`。
pub(crate) fn only_turned(before: &[Rack], after: &[Rack]) -> Option<Vec<(MacroId, f32, f32)>> {
    let mut same = before.to_vec();
    let mut moved = Vec::new();
    let news = after.iter().flat_map(|own| &own.macros);
    for (own, new) in same.iter_mut().flat_map(|own| &mut own.macros).zip(news) {
        if own.id == new.id && !own.value.same_bits(&new.value) {
            moved.push((own.id, own.value, new.value));
            own.value = new.value;
        }
    }
    (same == after).then_some(moved)
}

impl MacroTarget {
    /// マクロの位置が `value` (0 から 1) のときの、先の値。つまみの目盛りの上で、まっすぐ動く (MIDI の割り当てと同じ)。
    #[must_use]
    pub fn at(&self, value: f32) -> f32 {
        Dial::Param(self.param).at(self.range(), f64::from(value))
    }

    /// マクロが `share` にあるとき、`value` が、その置くところにあるか。わずかな違いは、ずれに数えない。
    #[must_use]
    pub fn is_at(&self, share: f32, value: ParamValue) -> bool {
        let dial = Dial::Param(self.param);
        let place = |value: f32| dial.share(dial.full(), value);
        let value = value.number();
        value.is_some_and(|value| (place(value) - place(self.at(share))).abs() <= DRIFT)
    }

    /// 回すパラメータ。
    #[must_use]
    pub const fn place(&self) -> Automated {
        Automated::DeviceParam {
            device: self.device,
            param: self.param,
        }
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
        own.check_value(own.value)?;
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
