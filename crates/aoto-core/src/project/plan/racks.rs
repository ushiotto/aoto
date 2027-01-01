//! ラックとチェーンの編集。

use crate::change::Change;
use crate::command::family::Racks;
use crate::command::CommandError;
use crate::devices::{check_place, Device};
use crate::ids::{DeviceId, HostRef, IdAllocator, RackChainRef, RackRef};
use crate::project::{Chain, Project};
use crate::racks;
use crate::racks::{Rack, RackChain};

impl Project {
    pub(super) fn plan_racks(
        &self,
        command: Racks<'_>,
        ids: &mut IdAllocator,
    ) -> Result<Vec<Change>, CommandError> {
        match command {
            Racks::RackGroup { track, first, last } => {
                let (chain, first, _) = self.device_position(*track, *first)?;
                let (_, last, _) = self.device_position(*track, *last)?;
                let after = racks::grouped(chain.devices, chain.racks, (first, last), ids)?;
                Ok(self.rerack(&chain, after))
            }
            Racks::RackUngroup { track, rack } => {
                let (chain, index) = self.rack_position(*track, *rack)?;
                let mut after = chain.racks.to_vec();
                let gone = after.remove(index);
                racks::check_loose(&gone)?;
                let opened = self.written_out(chain.id, &gone)?;
                let mut changes = self.rerack(&chain, after);
                changes.extend(opened);
                Ok(changes)
            }
            Racks::RackRemove { track, rack } => {
                let (chain, index) = self.rack_position(*track, *rack)?;
                let mut after = chain.racks.to_vec();
                let gone: Vec<DeviceId> = after.remove(index).devices().collect();
                Ok(self.emptied(&chain, &gone, after))
            }
            Racks::RackMove {
                track,
                rack,
                position,
            } => {
                let (chain, index) = self.rack_position(*track, *rack)?;
                self.move_rack(&chain, index, *position)
            }
            Racks::RackSetBypass {
                track,
                rack,
                bypassed,
            } => self.rechain(*track, *rack, |own| {
                own.bypassed = *bypassed;
                Ok(())
            }),
            Racks::RackChainAdd { track, rack, name } => {
                self.rechain(*track, *rack, |own| {
                    own.chains.push(RackChain {
                        id: ids.allocate()?,
                        name: name.clone().unwrap_or_default(),
                        gain_db: 0.0,
                        // 空のチェーンは、入った音をそのまま出す。開いて足すと、元の音が重なる。
                        muted: true,
                        devices: Vec::new(),
                    });
                    Ok(())
                })
            }
            Racks::RackChainDuplicate { track, rack, chain } => {
                self.duplicate_chain(*track, *rack, *chain, ids)
            }
            Racks::RackChainRemove { track, rack, chain } => {
                let (own, index, at) = self.rack_chain_position(*track, *rack, *chain)?;
                let mut after = own.racks.to_vec();
                let Some(within) = after.get_mut(index) else {
                    return Ok(Vec::new());
                };
                let gone = within.chains.get(at).cloned();
                let Some(gone) = gone else {
                    return Ok(Vec::new());
                };
                racks::check_spare(within, &gone)?;
                within.chains.remove(at);
                Ok(self.emptied(&own, &gone.devices, after))
            }
            Racks::RackChainRename {
                track,
                rack,
                chain,
                name,
            } => self.remix(*track, *rack, *chain, |own| own.name.clone_from(name)),
            Racks::RackChainSetGain {
                track,
                rack,
                chain,
                gain_db,
            } => self.remix(*track, *rack, *chain, |own| {
                // -0.0 は 0.0 にする (`crate::ParamDescriptor::canonical` と同じ理由)。
                own.gain_db = gain_db + 0.0;
            }),
            Racks::RackChainSetMute {
                track,
                rack,
                chain,
                muted,
            } => self.remix(*track, *rack, *chain, |own| own.muted = *muted),
        }
    }

    /// ラックのチェーン 1 本の、名前・音量・ミュートを `edit` で書き換える変更。
    fn remix(
        &self,
        track: HostRef,
        rack: RackRef,
        chain: RackChainRef,
        edit: impl FnOnce(&mut RackChain),
    ) -> Result<Vec<Change>, CommandError> {
        let (_, _, at) = self.rack_chain_position(track, rack, chain)?;
        self.rechain(track, rack, |own| {
            own.chains.get_mut(at).map(edit);
            Ok(())
        })
    }

    /// `chain` のラック `index` (0 始まり) を、いちばん前のデバイスが `position` (1 始まり) に来るように、中の並びのまま動かす変更。
    fn move_rack(
        &self,
        chain: &Chain<'_>,
        index: usize,
        position: usize,
    ) -> Result<Vec<Change>, CommandError> {
        let inside: Vec<DeviceId> = chain
            .racks
            .get(index)
            .into_iter()
            .flat_map(Rack::devices)
            .collect();
        let own = |device: &Device| inside.contains(&device.id);
        let (block, others): (Vec<Device>, Vec<Device>) =
            chain.devices.iter().partition(|one| own(one));
        let from = chain.devices.iter().position(own);
        let (Some(from), Some(lead)) = (from.map(|at| at + 1), block.first()) else {
            return Ok(Vec::new());
        };
        check_place(chain.plays, &others, lead.kind(), position)?;
        racks::check_rack_outside(&others, chain.racks, position)?;
        let last = block.len() - 1;
        // うしろへは、いつも先頭のものを、入る範囲の末尾へ。前へは、順に 1 つずつ。どちらも、中の並びは変わらない。
        let steps = (0..block.len()).map(|step| {
            if position > from {
                (from, position + last)
            } else {
                (from + step, position + step)
            }
        });
        let mut changes: Vec<Change> = steps
            .map(|(from, to)| Change::DeviceMoved {
                track: chain.place,
                from,
                to,
            })
            .collect();
        let ahead = position - 1;
        let order: Vec<DeviceId> = (others.iter().take(ahead))
            .chain(&block)
            .chain(others.iter().skip(ahead))
            .map(|own| own.id)
            .collect();
        changes.extend(self.rerack(chain, racks::in_order(chain.racks, &order)));
        Ok(changes)
    }
}
