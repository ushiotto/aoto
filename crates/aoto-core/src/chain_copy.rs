//! ラックのチェーンを、同じラックの中に複製する (`rack-chain-duplicate`)。
//!
//! 写すのは、ラックの中にあるもの: デバイスと値、チェーンの名前と音量、マクロの先。マクロの先も写すのは、同じつまみで両方が動くように。
//! 複製のデバイスは新しいので、「1 つのパラメータを回すマクロは 1 つまで」は、破れない。
//!
//! ラックの外から来るもの (クリップのエンベロープ、LFO、MIDI の割り当て) は、もとのチェーンに残る。数を [`StayedTargets`] で言う。
//!
//! 複製は、ミュートして足す: 同じ 2 本が並んで鳴ると、いきなり 6 dB 大きくなる。

use serde::{Deserialize, Serialize};

use crate::command::{Command, CommandError};
use crate::devices::{check_room_for, keep_few_histories, Device};
use crate::envelope::Automated;
use crate::history::Change;
use crate::ids::{
    DeviceId, Host, HostRef, IdAllocator, RackChainId, RackChainRef, RackId, RackRef, TrackId,
};
use crate::macros::MacroTarget;
use crate::mapping::MapTarget;
use crate::project::{Project, Track};
use crate::racks::{check_racks, Rack, RackChain, RackError, MAX_CHAINS_PER_RACK};

/// 複製したチェーン 1 本について、もとのチェーンのデバイスを動かしていて、そちらに残ったものの数。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct StayedTargets {
    pub track: Host<TrackId>,
    pub rack: RackId,
    /// 複製してできたチェーン。
    pub chain: RackChainId,
    /// エンベロープ (クリップのものと、曲に沿うもの)。1 つのクリップか曲の、1 つのパラメータで 1。
    pub envelopes: usize,
    /// LFO の先。
    pub lfo_targets: usize,
    /// MIDI の割り当て。
    pub mappings: usize,
}

impl Project {
    /// いま通した `command` がチェーンの複製なら、もとのチェーンに残ったもの。1 つもなければ `None`。
    pub(crate) fn stayed(&self, command: &Command) -> Option<StayedTargets> {
        let Command::RackChainDuplicate { track, rack, chain } = command else {
            return None;
        };
        // 複製はうしろに入るので、もとのチェーンは、いまも同じ番号。
        let (own, index, at) = self.rack_chain_position(*track, *rack, *chain).ok()?;
        let rack = own.racks.get(index)?;
        let (original, copy) = (rack.chains.get(at)?, rack.chains.get(at + 1)?);
        let devices = &original.devices;
        let inside = |target: Automated| matches!(target, Automated::DeviceParam { device, .. } if devices.contains(&device));
        let host = self
            .tracks
            .iter()
            .find(|track| Host::Track(track.id) == own.id);
        let clips = host.into_iter().flat_map(Track::every_clip);
        let song = host.into_iter().flat_map(|own| &own.lines);
        let envelopes = clips.flat_map(|clip| &clip.envelopes).chain(song);
        let lfos = host.into_iter().flat_map(|own| &own.lfos);
        let targets = lfos.flat_map(|lfo| &lfo.targets);
        let mapped = self.mappings.iter().filter(
            |own| matches!(own.target, MapTarget::DeviceParam { device, .. } if devices.contains(&device)),
        );
        let stayed = StayedTargets {
            track: own.id,
            rack: rack.id,
            chain: copy.id,
            envelopes: envelopes.filter(|own| inside(own.target)).count(),
            lfo_targets: targets.filter(|own| inside(own.target)).count(),
            mappings: mapped.count(),
        };
        (stayed.envelopes + stayed.lfo_targets + stayed.mappings > 0).then_some(stayed)
    }

    /// チェーンを、すぐうしろに複製する変更。
    pub(crate) fn duplicate_chain(
        &self,
        track: HostRef,
        rack: RackRef,
        chain: RackChainRef,
        ids: &mut IdAllocator,
    ) -> Result<Vec<Change>, CommandError> {
        let (own, index, at) = self.rack_chain_position(track, rack, chain)?;
        let mut after = own.racks.to_vec();
        let Some(within) = after.get_mut(index) else {
            return Ok(Vec::new());
        };
        let Some(original) = within.chains.get(at).cloned() else {
            return Ok(Vec::new());
        };
        if within.chains.len() >= MAX_CHAINS_PER_RACK {
            return Err(RackError::TooManyChains { rack: within.id }.into());
        }
        let inside = |device: &&Device| original.devices.contains(&device.id);
        let sources: Vec<Device> = own.devices.iter().filter(inside).copied().collect();
        check_room_for(own.devices, sources.len())?;
        keep_few_histories(self.chains().flat_map(|(_, devices)| devices), &sources)?;

        let id = ids.allocate()?;
        let mut copies = Vec::with_capacity(sources.len());
        for source in &sources {
            copies.push((
                source.id,
                Device {
                    id: ids.allocate()?,
                    ..*source
                },
            ));
        }
        within.chains.insert(
            at + 1,
            RackChain {
                id,
                muted: true,
                devices: copies.iter().map(|(_, copy)| copy.id).collect(),
                ..original
            },
        );
        aim(within, &copies);

        // もとのチェーンの、いちばんうしろのデバイスのうしろ。空のチェーンには、入れるデバイスもない。
        let last = own
            .devices
            .iter()
            .rposition(|own| copies.iter().any(|(from, _)| *from == own.id));
        let place = last.map_or(0, |last| last + 1);
        let mut devices = own.devices.to_vec();
        devices.splice(place..place, copies.iter().map(|(_, copy)| *copy));
        check_racks(&devices, &after)?;

        let added = (place + 1..).zip(&copies);
        let added = added.map(|(device, (_, value))| Change::DeviceAdded {
            track: own.place,
            device,
            value: *value,
        });
        Ok(added.chain(own.rerack(after)).collect())
    }
}

/// `rack` のマクロが、`copies` のもとのデバイスを回していれば、複製のほうも、同じ範囲で回すようにする。
fn aim(rack: &mut Rack, copies: &[(DeviceId, Device)]) {
    for own in &mut rack.macros {
        let twin = |target: &MacroTarget| {
            let (_, copy) = copies.iter().find(|(from, _)| *from == target.device)?;
            Some(MacroTarget {
                device: copy.id,
                ..*target
            })
        };
        let new: Vec<MacroTarget> = own.targets.iter().filter_map(twin).collect();
        own.targets.extend(new);
        own.targets.sort_by_key(MacroTarget::order);
    }
}
