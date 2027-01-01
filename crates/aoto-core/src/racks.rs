//! ラック: デバイスチェーンの中の、並列に鳴るところ。
//!
//! # 平らなチェーンの、横に置く表
//!
//! デバイスの並び ([`crate::Track::devices`]) は、ラックがあっても 1 列のまま。[`Rack`] は、その中のどのデバイスが、何本めのチェーン
//! ([`RackChain`]) にいるかだけを、ID で言う。だから、デバイスの番号・線・LFO・MIDI の割り当ては、ラックを知らない。
//!
//! # 決まり
//!
//! 並びと表が合っているかを決めるのは [`check_racks`] だけ:
//!
//! 1. 中のデバイスは、鍵 ([`crate::DeviceSettings::key`]) を持たない。
//! 2. 中のデバイスは、音を加工するもの ([`ChainPart::Audio`]) だけ。
//! 3. 中のデバイスは、どれも同じ持ち主のチェーンに実在し、入っているのは 1 か所だけで、ラックの全員がチェーンの順のまま隣り合う。
//! 4. ラックには、デバイスが 1 つはある (空のチェーンはよい。空のラックは、場所が決まらない)。
//! 5. チェーンの音量は、ミキサーの音量と同じ範囲。
//! 6. 持ち主に [`MAX_RACKS_PER_HOST`] 個、ラックに [`MAX_CHAINS_PER_RACK`] 本、チェーンの名前は [`MAX_CHAIN_NAME_BYTES`] バイトまで。
//! 7. マクロの決まり ([`crate::macros`])。
//!
//! 1 から 4 に合わない表が来ると、エンジンはそのラックを 1 列で鳴らす。5 から 7 は、エンジンは見ない。
//!
//! # デバイスのコマンドと
//!
//! 並びを変えるコマンドは、表も同じ段で合わせる: 抜いたデバイスは表からも出て、最後の 1 つならラックも消える ([`without`])。チェーンの中の
//! 移動は、表の順も変える ([`moved`])。挿したもの・外から動かしたものは、いつもラックの外に入る ([`check_outside`])。ラックを出入りする
//! 移動と、中のデバイスに鍵を付けることは、断る。ラックからいなくなったデバイスは、マクロの先からも外れる ([`macros::release`])。
//!
//! 並びの変更と表の変更は、履歴では別の変更なので、段の途中では食い違う。[`check_racks`] は、段の終わりにだけ見る。

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::command::CommandError;
use crate::devices::{ChainPart, Device};
use crate::envelope::MAX_ENVELOPES_PER_CLIP;
use crate::ids::{DeviceId, Host, IdAllocator, MacroId, RackChainId, RackId};
use crate::macros::{self, Macro, MAX_MACROS_PER_RACK, MAX_MACRO_NAME_BYTES, MAX_MACRO_TARGETS};
use crate::mixer::MixParam;
use crate::parameters::{ParamId, Range};
use crate::project::{Project, SameBits};

/// チェーンの持ち主 1 つに置けるラックの数の上限。
///
/// 値段を測ってあるのは、持ち主 1 つあたり 16 本まで ([`MAX_CHAINS_PER_RACK`] と掛けた数。`docs/architecture.md` の「並列」)。
pub const MAX_RACKS_PER_HOST: usize = 4;

/// ラック 1 つに並べられるチェーンの数の上限。
pub const MAX_CHAINS_PER_RACK: usize = 4;

/// ラックのチェーンの名前の長さの上限 (バイト)。履歴は、ラックを 1 つ変えるたびに、表の名前をすべて 2 度持つ。
pub const MAX_CHAIN_NAME_BYTES: usize = 255;

/// ラック 1 つ。入った音を、どのチェーンにも同じだけ渡し、出てきた音を足す。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Rack {
    pub id: RackId,
    /// 並列のチェーン。デバイスは、この順に、持ち主のチェーンの中で隣り合う。
    pub chains: Vec<RackChain>,
    /// ラックごと素通しにしているか。中のデバイスのバイパスも、チェーンの音量・ミュートも、書いてあるまま残る。素通しにしていなければ、JSON には
    /// 現れない。
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[cfg_attr(feature = "ts", ts(as = "Option<bool>", optional))]
    pub bypassed: bool,
    /// マクロ ([`Macro`])。1 つもなければ、JSON には現れない。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<Macro>>", optional))]
    pub macros: Vec<Macro>,
}

/// ラックの、並列のチェーン 1 本。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct RackChain {
    pub id: RackChainId,
    pub name: String,
    /// チェーンを出た音の音量 (dB)。
    pub gain_db: f32,
    pub muted: bool,
    /// 入っているデバイス (通る順)。空なら、入った音がそのまま出る。
    pub devices: Vec<DeviceId>,
}

impl PartialEq for RackChain {
    /// 小数をビットまで見る (`SameBits`)。
    fn eq(&self, other: &Self) -> bool {
        let Self {
            id,
            name,
            gain_db,
            muted,
            devices,
        } = self;
        (*id, *muted) == (other.id, other.muted)
            && *name == other.name
            && gain_db.same_bits(&other.gain_db)
            && *devices == other.devices
    }
}

impl Rack {
    /// 中のデバイスすべて (持ち主のチェーンの中での順)。
    pub fn devices(&self) -> impl Iterator<Item = DeviceId> + '_ {
        self.chains
            .iter()
            .flat_map(|own| own.devices.iter().copied())
    }
}

/// 打てる位置の言い方。
fn span(first: usize, last: usize) -> String {
    if first == last {
        format!("position {first}")
    } else {
        format!("a position from {first} to {last}")
    }
}

/// `param` の、マクロの届く範囲。
fn reach(param: ParamId) -> String {
    match param.descriptor().range {
        Range::Number { min, max, .. } => format!("{min} and {max}"),
        Range::Choice { .. } => "its ends".to_owned(),
    }
}

/// ラックの表が、決まりに合わない理由。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, thiserror::Error)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(tag = "name", content = "of", rename_all = "snake_case")]
pub enum RackError {
    #[error("device {device} is in rack {rack}, and a device in a rack cannot have a key: put the compressor outside the rack to give it one")]
    Keyed { rack: RackId, device: DeviceId },
    #[error("device {device} is in rack {rack}, but only an effect can be in a rack, not an instrument or a note device")]
    NotAnEffect { rack: RackId, device: DeviceId },
    #[error(
        "rack {rack} holds device {device}, but the device chain around it has no such device"
    )]
    NoSuchDevice { rack: RackId, device: DeviceId },
    #[error("device {device} is in rack {rack} and in another place of a rack, but a device is in one place only")]
    Twice { rack: RackId, device: DeviceId },
    #[error("device {device} is not where rack {rack} has it: the devices of a rack follow each other in the device chain, in the order of its chains")]
    Apart { rack: RackId, device: DeviceId },
    #[error("rack {rack} has no device: a rack holds at least one")]
    Empty { rack: RackId },
    #[error("the gain of rack chain {chain} is out of range: it must be {}", MixParam::VolumeDb.descriptor().allowed())]
    Gain { chain: RackChainId },
    #[error("a device chain holds at most {MAX_RACKS_PER_HOST} racks")]
    TooManyRacks,
    #[error("rack {rack} has too many chains: a rack holds at most {MAX_CHAINS_PER_RACK}")]
    TooManyChains { rack: RackId },
    #[error("the name of rack chain {chain} is too long: it can be at most {MAX_CHAIN_NAME_BYTES} bytes")]
    LongName { chain: RackChainId },
    /// ラックを動かす先が、ほかのラックの中。`before` と `after` は、いちばん近い外の位置。
    #[error("position {position} is inside rack {inside}, and a rack does not go into another one: use position {before} or {after} to have it next to that rack")]
    RackInRack {
        inside: RackId,
        position: usize,
        before: usize,
        after: usize,
    },
    /// 挿す・動かす先が、ラックの中。`before` と `after` は、いちばん近い外の位置。
    #[error("position {position} is inside rack {rack}, so say which chain it goes to (--chain <rack>.<chain>), or use position {before} or {after} to have it next to the rack")]
    Inside {
        rack: RackId,
        position: usize,
        before: usize,
        after: usize,
    },
    /// ラックの中のデバイスを、自分のチェーンの外へ動かす。`first` から `last` までが、いるチェーン。
    #[error("device {device} is in a chain of rack {rack} and stays in it unless told otherwise: use a position from {first} to {last}, or say where it goes (--chain <rack>.<chain>, or --chain none for outside the rack)")]
    Leaves {
        rack: RackId,
        device: DeviceId,
        first: usize,
        last: usize,
    },
    #[error("rack {rack} is listed after a rack that is behind it in the device chain: racks are listed in the order of the chain")]
    Disordered { rack: RackId },
    #[error("the first device to group is behind the last one: give the one nearer to the start of the chain first")]
    Backwards,
    #[error("device {device} is already in rack {rack}, and a rack cannot hold a rack")]
    Grouped { rack: RackId, device: DeviceId },
    #[error("device {device} is an instrument or a note device: only effects can be in a rack")]
    NotGrouped { device: DeviceId },
    #[error("device {device} has a key, and a device in a rack cannot have one: clear it (device-set-key without a source) or leave the device outside")]
    KeyedAlready { device: DeviceId },
    #[error("ungrouping rack {rack} would change the sound: it has {chains} chains. Remove all but one first (rack-chain-remove)")]
    Parallel { rack: RackId, chains: usize },
    #[error("ungrouping rack {rack} would change the sound: its chain is not at 0 dB. Set it to 0 first (rack-chain-set-gain)")]
    NotAtUnity { rack: RackId },
    #[error("ungrouping rack {rack} would change the sound: its chain is muted. Unmute it first (rack-chain-set-mute)")]
    Silenced { rack: RackId },
    #[error("ungrouping rack {rack} would change the sound: it is bypassed, and its devices would be heard. Turn it on first (rack-set-bypass with false), or remove it with its devices (rack-remove)")]
    Bypassed { rack: RackId },
    /// マクロの線を先ごとの線に書き出すと、クリップか曲の 1 つで、線の数の上限を超える。
    #[error("ungrouping rack {rack} writes the lines of its macros out as one line for each parameter, and a clip or the song would then have {found} of at most {MAX_ENVELOPES_PER_CLIP}. Take some lines away first (envelope-clear)")]
    TooManyLines { rack: RackId, found: usize },
    #[error(
        "chain {chain} is the only one of rack {rack}: remove the whole rack instead (rack-remove)"
    )]
    OnlyChain { rack: RackId, chain: RackChainId },
    #[error("chain {chain} holds every device of rack {rack}, and a rack holds at least one: remove the whole rack instead (rack-remove)")]
    LastDevices { rack: RackId, chain: RackChainId },
    #[error("position {position} is not in chain {chain}: use {}", span(*.first, *.last))]
    Beyond {
        chain: RackChainId,
        position: usize,
        first: usize,
        last: usize,
    },
    #[error("device {device} is the only one of rack {rack}, and a rack holds at least one: dissolve the rack (rack-ungroup) or remove it (rack-remove) instead")]
    LastOut { rack: RackId, device: DeviceId },
    #[error("rack {rack} has too many macros: a rack holds at most {MAX_MACROS_PER_RACK}")]
    TooManyMacros { rack: RackId },
    #[error(
        "macro {id} has too many targets: a macro turns at most {MAX_MACRO_TARGETS} parameters"
    )]
    TooManyMacroTargets { id: MacroId },
    #[error("the name of macro {id} is too long: it can be at most {MAX_MACRO_NAME_BYTES} bytes")]
    LongMacroName { id: MacroId },
    #[error("the value of macro {id} must be between 0 and 1")]
    MacroValue { id: MacroId },
    #[error("macro {id} turns device {device}, which is not in rack {rack}: a macro turns only what is in its own rack")]
    MacroOutside {
        rack: RackId,
        id: MacroId,
        device: DeviceId,
    },
    #[error(
        "macro {id} cannot turn {param} of device {device}: that device has no such parameter"
    )]
    MacroParam {
        id: MacroId,
        device: DeviceId,
        param: ParamId,
    },
    #[error("macro {id} cannot turn {param}: it has no values in between")]
    MacroNotLinear { id: MacroId, param: ParamId },
    #[error("the range of {param} in macro {id} must stay between {}", reach(*.param))]
    MacroRange { id: MacroId, param: ParamId },
    #[error("macro {id} does not turn {param} of device {device}")]
    MacroNotMapped {
        id: MacroId,
        device: DeviceId,
        param: ParamId,
    },
    #[error("the targets of macro {id} are not in order, or one of them is there twice")]
    MacroUnsorted { id: MacroId },
    #[error(
        "{param} of device {device} is turned by two macros: one parameter has one macro at most"
    )]
    MacroContested { device: DeviceId, param: ParamId },
}

/// チェーン `devices` の横の表 `racks` が、決まり (モジュールの先頭) どおりか。**決まりを書くのは、ここだけ。**
///
/// ファイルから来た表は、いくらでも大きいことがある。数を先に見て、同じデバイスは 2 度見ないので、仕事はチェーンの長さで決まる。
///
/// # Errors
///
/// 決まりに反するとき。最初に見つけた 1 つ。
pub fn check_racks(devices: &[Device], racks: &[Rack]) -> Result<(), RackError> {
    if racks.len() > MAX_RACKS_PER_HOST {
        return Err(RackError::TooManyRacks);
    }
    let mut taken = BTreeSet::new();
    // 前のラックの、うしろの端。
    let mut end = 0;
    for rack in racks {
        check_chains(rack)?;
        let mut next = None;
        for id in rack.devices() {
            let (rack, device) = (rack.id, id);
            if !taken.insert(id) {
                return Err(RackError::Twice { rack, device });
            }
            let at = devices.iter().position(|own| own.id == id);
            let (at, own) = at
                .and_then(|at| Some((at, devices.get(at)?)))
                .ok_or(RackError::NoSuchDevice { rack, device })?;
            if own.kind().part() != ChainPart::Audio {
                return Err(RackError::NotAnEffect { rack, device });
            }
            if own.settings.key().is_some() {
                return Err(RackError::Keyed { rack, device });
            }
            if next.is_some_and(|next| next != at) {
                return Err(RackError::Apart { rack, device });
            }
            if next.is_none() && at < end {
                return Err(RackError::Disordered { rack });
            }
            next = Some(at + 1);
        }
        end = next.ok_or(RackError::Empty { rack: rack.id })?;
        macros::check(rack, devices)?;
    }
    Ok(())
}

/// ラック 1 つの、デバイスを見なくても分かること: チェーンの数、音量、名前。
fn check_chains(rack: &Rack) -> Result<(), RackError> {
    if rack.chains.len() > MAX_CHAINS_PER_RACK {
        return Err(RackError::TooManyChains { rack: rack.id });
    }
    for own in &rack.chains {
        let chain = own.id;
        if MixParam::VolumeDb.check(own.gain_db).is_err() {
            return Err(RackError::Gain { chain });
        }
        if own.name.len() > MAX_CHAIN_NAME_BYTES {
            return Err(RackError::LongName { chain });
        }
    }
    Ok(())
}

/// `device` のいるラックと、その中のチェーン。
#[must_use]
pub fn rack_with(racks: &[Rack], device: DeviceId) -> Option<(&Rack, &RackChain)> {
    racks.iter().find_map(|rack| {
        let mut chains = rack.chains.iter();
        let chain = chains.find(|own| own.devices.contains(&device))?;
        Some((rack, chain))
    })
}

/// `racks` のうち、音源のすぐうしろ (`devices` の、はじめのエフェクトから) に始まるもの。ドラムのパッドは、このラックのチェーンだけを
/// 名指しできる。見るのは位置だけ: バイパスでは変わらない。
#[must_use]
pub fn rack_behind_the_source<'a>(devices: &[Device], racks: &'a [Rack]) -> Option<&'a Rack> {
    let source = devices
        .iter()
        .position(|own| own.kind().part() == ChainPart::Instrument)?;
    let first = devices.get(source + 1)?.id;
    racks
        .iter()
        .find(|rack| rack.devices().next() == Some(first))
}

/// `device` を抜いたあとの表。デバイスのいなくなったラックは消え、空になっただけのチェーンは残る。
pub(crate) fn without(racks: &[Rack], device: DeviceId) -> Vec<Rack> {
    let mut left = racks.to_vec();
    for chain in left.iter_mut().flat_map(|rack| &mut rack.chains) {
        chain.devices.retain(|own| *own != device);
    }
    left.retain(|rack| rack.devices().next().is_some());
    left
}

/// ラックの外のデバイスを、位置 `position` (1 始まり) に入れてよいか。`devices` は、入れるデバイスを除いた並び。
///
/// # Errors
///
/// 両隣が、同じラックのとき。
pub(crate) fn check_outside(
    devices: &[Device],
    racks: &[Rack],
    position: usize,
) -> Result<(), RackError> {
    let rack_at = |position: usize| {
        let own = position.checked_sub(1).and_then(|at| devices.get(at))?;
        rack_with(racks, own.id).map(|(rack, _)| rack)
    };
    let left = position.checked_sub(1).and_then(rack_at);
    let Some(rack) = left.filter(|left| rack_at(position).is_some_and(|own| own.id == left.id))
    else {
        return Ok(());
    };
    let first = rack.devices().next();
    let first = devices.iter().position(|own| Some(own.id) == first);
    let before = first.map_or(position, |first| first + 1);
    Err(RackError::Inside {
        rack: rack.id,
        position,
        before,
        after: before + rack.devices().count(),
    })
}

/// ラックまるごとを、位置 `position` に入れてよいか。`others` は、中のデバイスを除いた並び。
///
/// # Errors
///
/// 両隣が、同じラックのとき。
pub(crate) fn check_rack_outside(
    others: &[Device],
    racks: &[Rack],
    position: usize,
) -> Result<(), RackError> {
    check_outside(others, racks, position).map_err(|error| match error {
        RackError::Inside {
            rack,
            position,
            before,
            after,
        } => RackError::RackInRack {
            inside: rack,
            position,
            before,
            after,
        },
        other => other,
    })
}

/// デバイスの並び `order` での、前からの順にした表。
pub(crate) fn in_order(racks: &[Rack], order: &[DeviceId]) -> Vec<Rack> {
    let mut after = racks.to_vec();
    after.sort_by_key(|rack| {
        let first = rack.devices().next();
        order.iter().position(|own| Some(*own) == first)
    });
    after
}

/// `device` を位置 `to` (1 始まり) へ動かしたあとの表。ラックの外のデバイスなら `None`。
///
/// # Errors
///
/// `device` のいるチェーンの外へ動かすとき。
pub(crate) fn moved(
    devices: &[Device],
    racks: &[Rack],
    device: DeviceId,
    to: usize,
) -> Result<Option<Vec<Rack>>, RackError> {
    let Some((rack, chain)) = rack_with(racks, device) else {
        return Ok(None);
    };
    let first = chain.devices.first();
    let first = devices.iter().position(|own| Some(&own.id) == first);
    let first = first.map_or(to, |first| first + 1);
    let last = first + chain.devices.len() - 1;
    if !(first..=last).contains(&to) {
        return Err(RackError::Leaves {
            rack: rack.id,
            device,
            first,
            last,
        });
    }
    let mut order = chain.devices.clone();
    order.retain(|own| *own != device);
    order.insert(to - first, device);
    let mut after = racks.to_vec();
    let mut chains = after.iter_mut().flat_map(|rack| &mut rack.chains);
    if let Some(own) = chains.find(|own| own.id == chain.id) {
        own.devices = order;
    }
    Ok(Some(after))
}

/// `racks` から `device` を抜いた表。空になったラックも残す: [`entered`] が、そこへ入れるかもしれない。
fn lifted(racks: &[Rack], device: DeviceId) -> Vec<Rack> {
    let mut left = racks.to_vec();
    for chain in left.iter_mut().flat_map(|rack| &mut rack.chains) {
        chain.devices.retain(|own| *own != device);
    }
    left
}

/// ラック `own` の、チェーン `chain` (0 始まり) より前のデバイスの数。
fn ahead_of(own: &Rack, chain: usize) -> usize {
    let ahead = own.chains.iter().take(chain);
    ahead.map(|own| own.devices.len()).sum()
}

/// ラックのチェーン 1 本と、そこへ新しいデバイスを挿せる位置 (1 始まり、両端とも)。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Room {
    pub rack: RackId,
    pub chain: RackChainId,
    pub first: usize,
    pub last: usize,
}

/// `own` のチェーン `chain` (0 始まり) の [`Room`]。
pub(crate) fn room(devices: &[Device], own: &Rack, chain: usize) -> Option<Room> {
    let begins = own.devices().next()?;
    let begins = devices.iter().position(|own| own.id == begins)?;
    let first = begins + 1 + ahead_of(own, chain);
    let lane = own.chains.get(chain)?;
    Some(Room {
        rack: own.id,
        chain: lane.id,
        first,
        last: first + lane.devices.len(),
    })
}

/// `device` を、ラック `rack` のチェーン `chain` (0 始まり) の、位置 `to` (1 始まり。入れたあとの番号) に入れた表。`others` は、`device` の
/// ほかのデバイス。`from` は、`device` のいた場所 (0 始まり。新しいものなら `None`)。
///
/// # Errors
///
/// `to` がそのチェーンの範囲にないとき。別のラックの、最後の 1 つだったとき。
pub(crate) fn entered(
    others: &[Device],
    racks: &[Rack],
    device: (DeviceId, Option<usize>),
    (rack, chain): (usize, usize),
    to: usize,
) -> Result<Vec<Rack>, RackError> {
    let (device, from) = device;
    let mut after = lifted(racks, device);
    let place = |id: DeviceId| others.iter().position(|own| own.id == id);
    if let Some(own) = after.get_mut(rack) {
        // 空になったラックは、デバイスのいた場所から始まる。
        let begins = own.devices().next().and_then(place).or(from);
        let first = begins.unwrap_or(0) + 1 + ahead_of(own, chain);
        if let Some(own) = own.chains.get_mut(chain) {
            let last = first + own.devices.len();
            if !(first..=last).contains(&to) {
                let (chain, position) = (own.id, to);
                return Err(RackError::Beyond {
                    chain,
                    position,
                    first,
                    last,
                });
            }
            own.devices.insert(to - first, device);
        }
    }
    check_none_emptied(&after, device)?;
    Ok(after)
}

/// `device` を、どのラックからも出した表。
///
/// # Errors
///
/// ラックの、最後の 1 つだったとき。
pub(crate) fn left(racks: &[Rack], device: DeviceId) -> Result<Vec<Rack>, RackError> {
    let after = lifted(racks, device);
    check_none_emptied(&after, device)?;
    Ok(after)
}

fn check_none_emptied(racks: &[Rack], device: DeviceId) -> Result<(), RackError> {
    let empty = racks.iter().find(|own| own.devices().next().is_none());
    empty.map_or(Ok(()), |own| {
        let rack = own.id;
        Err(RackError::LastOut { rack, device })
    })
}

/// `devices` の `first` 番めから `last` 番めまで (0 始まり、両端とも) を、1 本のチェーンのラックにした表。ラックは、チェーンの順に並ぶ。
///
/// # Errors
///
/// 入れられないデバイスがあるとき。数の上限は [`check_racks`] が見る。
pub(crate) fn grouped(
    devices: &[Device],
    racks: &[Rack],
    (first, last): (usize, usize),
    ids: &mut IdAllocator,
) -> Result<Vec<Rack>, CommandError> {
    if first > last {
        return Err(RackError::Backwards.into());
    }
    let members = devices.get(first..=last).unwrap_or_default();
    for own in members {
        let device = own.id;
        if own.kind().part() != ChainPart::Audio {
            return Err(RackError::NotGrouped { device }.into());
        }
        if let Some((rack, _)) = rack_with(racks, device) {
            let rack = rack.id;
            return Err(RackError::Grouped { rack, device }.into());
        }
        if own.settings.key().is_some() {
            return Err(RackError::KeyedAlready { device }.into());
        }
    }
    let rack = Rack {
        id: ids.allocate()?,
        chains: vec![RackChain {
            id: ids.allocate()?,
            name: String::new(),
            gain_db: 0.0,
            muted: false,
            devices: members.iter().map(|own| own.id).collect(),
        }],
        bypassed: false,
        macros: Vec::new(),
    };
    let before = devices.get(..first).unwrap_or_default();
    let ahead = |own: &&Rack| {
        own.devices()
            .any(|id| before.iter().any(|own| own.id == id))
    };
    let place = racks.iter().filter(ahead).count();
    let mut after = racks.to_vec();
    after.insert(place, rack);
    check_racks(devices, &after)?;
    Ok(after)
}

/// ほどいても、音が変わらないか。
pub(crate) fn check_loose(own: &Rack) -> Result<(), RackError> {
    let rack = own.id;
    let [chain] = own.chains.as_slice() else {
        let chains = own.chains.len();
        return Err(RackError::Parallel { rack, chains });
    };
    if chain.gain_db != 0.0 {
        return Err(RackError::NotAtUnity { rack });
    }
    if chain.muted {
        return Err(RackError::Silenced { rack });
    }
    if own.bypassed {
        return Err(RackError::Bypassed { rack });
    }
    Ok(())
}

/// チェーン `chain` を、中のデバイスごと消してよいか。
pub(crate) fn check_spare(own: &Rack, chain: &RackChain) -> Result<(), RackError> {
    let (rack, own_id) = (own.id, chain.id);
    if own.chains.len() == 1 {
        return Err(RackError::OnlyChain {
            rack,
            chain: own_id,
        });
    }
    if own.devices().count() == chain.devices.len() {
        return Err(RackError::LastDevices {
            rack,
            chain: own_id,
        });
    }
    Ok(())
}

/// `before` から `after` で、チェーン 1 本の音量だけが変わったなら、そのチェーン。
pub(crate) fn gain_moved<'a>(before: &'a [Rack], after: &'a [Rack]) -> Option<RackChainId> {
    let same = |(own, new): (&Rack, &Rack)| {
        (own.id, own.chains.len(), own.bypassed) == (new.id, new.chains.len(), new.bypassed)
            && own.macros == new.macros
    };
    if before.len() != after.len() || !before.iter().zip(after).all(same) {
        return None;
    }
    let chains = |racks: &'a [Rack]| racks.iter().flat_map(|own| &own.chains);
    let mut changed = chains(before)
        .zip(chains(after))
        .filter(|(own, new)| own != new);
    let (own, new) = changed.next()?;
    let louder = RackChain {
        gain_db: new.gain_db,
        ..own.clone()
    };
    (changed.next().is_none() && louder == *new).then_some(own.id)
}

impl Project {
    /// すべてのラックの表と、その持ち主 ([`Project::chains`] と同じ順)。
    pub fn racks(&self) -> impl Iterator<Item = (Host<usize>, &[Rack])> {
        let tracks = (1..).zip(&self.tracks);
        let tracks = tracks.map(|(track, own)| (Host::Track(track), own.racks.as_slice()));
        tracks.chain([(Host::Master, self.master.racks.as_slice())])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ids::{Raw, TrackId};
    use crate::{DeviceKind, DeviceSettings};

    /// ID が 1 から並ぶチェーン: アルペジエーター、音源、エフェクト 5 つ (3 から 7。5 はコンプレッサー)。
    fn chain() -> Vec<Device> {
        let kinds = [
            DeviceKind::Arpeggiator,
            DeviceKind::Instrument,
            DeviceKind::Eq,
            DeviceKind::Saturator,
            DeviceKind::Compressor,
            DeviceKind::Reverb,
            DeviceKind::Gain,
        ];
        let own = (1..).zip(kinds);
        own.map(|(id, kind)| Device::new(DeviceId::from_raw(id), kind))
            .collect()
    }

    /// ID が `id` のラック。チェーンの ID は、その 10 倍から。
    fn rack(id: u64, chains: &[&[u64]]) -> Rack {
        let own = (id * 10..).zip(chains);
        Rack {
            id: RackId::from_raw(id),
            chains: own
                .map(|(id, devices)| RackChain {
                    id: RackChainId::from_raw(id),
                    name: String::new(),
                    gain_db: 0.0,
                    muted: false,
                    devices: devices.iter().map(|id| DeviceId::from_raw(*id)).collect(),
                })
                .collect(),
            bypassed: false,
            macros: Vec::new(),
        }
    }

    fn at(rack: u64, device: u64) -> (RackId, DeviceId) {
        (RackId::from_raw(rack), DeviceId::from_raw(device))
    }

    fn check(racks: &[Rack]) -> Result<(), RackError> {
        check_racks(&chain(), racks)
    }

    #[test]
    fn a_table_that_follows_the_chain_is_accepted() {
        assert_eq!(check(&[]), Ok(()));
        assert_eq!(check(&[rack(20, &[&[3, 4, 5, 6, 7]])]), Ok(()));
        assert_eq!(check(&[rack(20, &[&[], &[4], &[], &[5, 6]])]), Ok(()));
        // 隣り合う 2 つのラック。ID の順には、よらない。
        let two = [rack(21, &[&[3, 4]]), rack(20, &[&[5], &[6]])];
        assert_eq!(check(&two), Ok(()));
    }

    #[test]
    fn racks_are_listed_in_the_order_of_the_chain() {
        let disordered = |id| {
            let rack = RackId::from_raw(id);
            Err(RackError::Disordered { rack })
        };
        let two = [rack(20, &[&[5], &[6]]), rack(21, &[&[3, 4]])];
        assert_eq!(check(&two), disordered(21));
        let three = [rack(20, &[&[3]]), rack(21, &[&[7]]), rack(22, &[&[], &[5]])];
        assert_eq!(check(&three), disordered(22));
    }

    #[test]
    fn a_device_with_a_key_is_refused() {
        let mut devices = chain();
        let DeviceSettings::Compressor { key, .. } = &mut devices[4].settings else {
            panic!("a compressor");
        };
        *key = Some(TrackId::from_raw(1));
        let (rack_id, device) = at(20, 5);
        assert_eq!(
            check_racks(&devices, &[rack(20, &[&[4, 5]])]),
            Err(RackError::Keyed {
                rack: rack_id,
                device
            })
        );
        assert_eq!(check_racks(&devices, &[rack(20, &[&[3, 4]])]), Ok(()));
    }

    #[test]
    fn only_effects_are_in_a_rack() {
        for (racks, found) in [(rack(20, &[&[1]]), 1), (rack(20, &[&[2, 3]]), 2)] {
            let (rack, device) = at(20, found);
            assert_eq!(
                check(&[racks]),
                Err(RackError::NotAnEffect { rack, device })
            );
        }
    }

    #[test]
    fn the_devices_follow_each_other_and_are_in_one_place_only() {
        let apart = |device| {
            let (rack, device) = at(20, device);
            Err(RackError::Apart { rack, device })
        };
        assert_eq!(check(&[rack(20, &[&[3], &[5]])]), apart(5), "隙間");
        assert_eq!(check(&[rack(20, &[&[4, 3]])]), apart(3), "違う順");
        assert_eq!(check(&[rack(20, &[&[5], &[4]])]), apart(4), "チェーンの順");
        let (rack_id, device) = at(20, 99);
        assert_eq!(
            check(&[rack(20, &[&[3, 99]])]),
            Err(RackError::NoSuchDevice {
                rack: rack_id,
                device
            })
        );
        let twice = |rack, device| {
            let (rack, device) = at(rack, device);
            Err(RackError::Twice { rack, device })
        };
        assert_eq!(check(&[rack(20, &[&[3], &[3]])]), twice(20, 3));
        // 入れ子も、ID で書けば同じこと: 1 つのデバイスが 2 つのラックにいる。
        let nested = [rack(20, &[&[3, 4, 5]]), rack(21, &[&[4]])];
        assert_eq!(check(&nested), twice(21, 4));
    }

    #[test]
    fn a_rack_without_a_device_is_refused() {
        let empty = Err(RackError::Empty {
            rack: RackId::from_raw(20),
        });
        assert_eq!(check(&[rack(20, &[])]), empty);
        assert_eq!(check(&[rack(20, &[&[], &[]])]), empty);
    }

    #[test]
    fn the_gain_of_a_chain_is_finite_and_within_the_range_of_the_mixer() {
        let chain = RackChainId::from_raw(201);
        for (gain_db, fine) in [
            (-70.0, true),
            (6.0, true),
            (-0.0, true),
            (-70.1, false),
            (6.1, false),
            (f32::INFINITY, false),
            (f32::NEG_INFINITY, false),
            (f32::NAN, false),
        ] {
            let mut own = rack(20, &[&[3], &[4]]);
            own.chains[1].gain_db = gain_db;
            let expected = if fine {
                Ok(())
            } else {
                Err(RackError::Gain { chain })
            };
            assert_eq!(check(&[own]), expected, "{gain_db}");
        }
    }

    #[test]
    fn the_numbers_and_the_names_have_limits() {
        // 実在するデバイスより先に、数を見る。
        let racks = |count: u64| -> Vec<Rack> {
            let own = (0..count).map(|own| rack(20 + own, &[&[3 + own]]));
            own.collect()
        };
        assert_eq!(check(&racks(4)), Ok(()));
        assert_eq!(check(&racks(5)), Err(RackError::TooManyRacks));
        assert_eq!(check(&[rack(20, &[&[3], &[4], &[5], &[6]])]), Ok(()));
        assert_eq!(
            check(&[rack(20, &[&[3], &[4], &[5], &[6], &[]])]),
            Err(RackError::TooManyChains {
                rack: RackId::from_raw(20)
            })
        );
        let mut named = rack(20, &[&[3]]);
        named.chains[0].name = "x".repeat(MAX_CHAIN_NAME_BYTES);
        assert_eq!(check(std::slice::from_ref(&named)), Ok(()));
        named.chains[0].name.push('x');
        assert_eq!(
            check(&[named]),
            Err(RackError::LongName {
                chain: RackChainId::from_raw(200)
            })
        );
    }

    #[test]
    fn two_tables_are_equal_only_to_the_bit() {
        let own = rack(20, &[&[3]]);
        let mut other = own.clone();
        assert_eq!(own, other);
        other.chains[0].gain_db = -0.0;
        assert_ne!(own, other);
    }

    /// 音量と一緒にマクロも変わった表は、音量だけの変更ではない (続けて動かした音量の段に、まとめない)。
    #[test]
    fn a_gain_that_moves_with_a_macro_is_not_a_gain_alone() {
        let turn = |value| Macro {
            id: MacroId::from_raw(300),
            name: String::new(),
            value,
            targets: Vec::new(),
        };
        let table = |gain_db, value| {
            let mut own = rack(20, &[&[3], &[4]]);
            own.chains[1].gain_db = gain_db;
            own.macros = vec![turn(value)];
            [own]
        };
        let chain = Some(RackChainId::from_raw(201));
        assert_eq!(gain_moved(&table(0.0, 0.5), &table(1.0, 0.5)), chain);
        assert_eq!(gain_moved(&table(0.0, 0.5), &table(1.0, 0.6)), None);
        assert_eq!(gain_moved(&table(0.0, 0.0), &table(1.0, -0.0)), None);
        assert_eq!(gain_moved(&table(0.0, 0.5), &table(0.0, 0.6)), None);
    }

    /// ID も数も合わせた、いちばん大きい表でも、仕事はチェーンの長さで決まる: 同じ ID を並べた表は、2 つめで断る。
    #[test]
    fn a_huge_list_of_one_device_is_refused_at_the_second() {
        let own = rack(20, &[&vec![3; 1_000_000]]);
        let (rack, device) = at(20, 3);
        assert_eq!(check(&[own]), Err(RackError::Twice { rack, device }));
    }
}
