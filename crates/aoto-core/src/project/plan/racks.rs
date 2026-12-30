//! ラックとチェーンの編集。

use crate::command::family::Racks;
use crate::command::CommandError;
use crate::history::Change;
use crate::ids::{DeviceId, IdAllocator};
use crate::project::Project;
use crate::racks;
use crate::racks::RackChain;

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
                racks::check_loose(&after.remove(index))?;
                Ok(self.rerack(&chain, after))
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
}
