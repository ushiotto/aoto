//! デバイスの編集。

use crate::command::family::Devices;
use crate::command::CommandError;
use crate::devices::{
    check_place, check_room, places, ChainError, Device, DeviceKind, MAX_HISTORY_DEVICES,
};
use crate::history::Change;
use crate::ids::{ChainPlace, DeviceRef, HostRef, IdAllocator, ParamHome};
use crate::project::{Chain, Project};
use crate::racks;
use crate::racks::{check_outside, RackError};

impl Project {
    pub(super) fn plan_devices(
        &self,
        command: Devices<'_>,
        ids: &mut IdAllocator,
    ) -> Result<Vec<Change>, CommandError> {
        match command {
            Devices::DeviceInsert {
                track,
                position,
                kind,
                chain: into,
            } => {
                let chain = self.chain(*track)?;
                places(chain.plays, chain.devices, kind.part())?;
                check_room(chain.devices)?;
                let devices = self.chains().flat_map(|(_, chain)| chain);
                let histories = devices.filter(|device| device.kind().keeps_history());
                if kind.keeps_history() && histories.count() >= MAX_HISTORY_DEVICES {
                    return Err(ChainError::TooManyHistories.into());
                }
                check_place(chain.plays, chain.devices, *kind, *position)?;
                let id = ids.allocate()?;
                let after = match into {
                    Some(ChainPlace::Within { rack, chain: lane }) => {
                        let (_, rack, lane) = self.rack_chain_position(*track, *rack, *lane)?;
                        let new = (id, None);
                        racks::entered(chain.devices, chain.racks, new, (rack, lane), *position)?
                    }
                    Some(ChainPlace::Outside(_)) | None => {
                        check_outside(chain.devices, chain.racks, *position)?;
                        chain.racks.to_vec()
                    }
                };
                let added = Change::DeviceAdded {
                    track: chain.place,
                    device: *position,
                    value: Box::new(Device::new(id, *kind)),
                };
                let changes = self.rerack(&chain, after);
                Ok([added].into_iter().chain(changes).collect())
            }
            Devices::DeviceRemove { track, device } => {
                let (chain, _, value) = self.effect_position(*track, *device)?;
                let after = racks::without(chain.racks, value.id);
                Ok(self.emptied(&chain, &[value.id], after))
            }
            Devices::DeviceMove {
                track,
                device,
                position,
                chain: into,
            } => {
                let (chain, index, moved) = self.effect_position(*track, *device)?;
                let mut others = chain.devices.to_vec();
                others.retain(|own| own.id != moved.id);
                check_place(chain.plays, &others, moved.kind(), *position)?;
                let racks = match into {
                    Some(ChainPlace::Within { rack, chain: lane }) => {
                        let (_, rack, lane) = self.rack_chain_position(*track, *rack, *lane)?;
                        if moved.settings.key().is_some() {
                            return Err(RackError::KeyedAlready { device: moved.id }.into());
                        }
                        let own = (moved.id, Some(index));
                        let into = (rack, lane);
                        Some(racks::entered(&others, chain.racks, own, into, *position)?)
                    }
                    Some(ChainPlace::Outside(_)) => {
                        let after = racks::left(chain.racks, moved.id)?;
                        check_outside(&others, &after, *position)?;
                        Some(after)
                    }
                    None => {
                        let after = racks::moved(chain.devices, chain.racks, moved.id, *position)?;
                        if after.is_none() {
                            check_outside(&others, chain.racks, *position)?;
                        }
                        after
                    }
                };
                let mut changes = vec![Change::DeviceMoved {
                    track: chain.place,
                    from: index + 1,
                    to: *position,
                }];
                changes.extend(
                    racks
                        .into_iter()
                        .flat_map(|after| self.rerack(&chain, after)),
                );
                Ok(changes)
            }
            Devices::DeviceSetBypass {
                track,
                device,
                bypassed,
            } => {
                let (chain, _, found) = self.effect_position(*track, *device)?;
                Ok(vec![Change::DeviceBypass {
                    track_id: chain.id,
                    device_id: found.id,
                    before: found.bypassed,
                    after: *bypassed,
                }])
            }
            Devices::DeviceSetParam {
                track,
                device,
                param,
                value,
            } => match device {
                ParamHome::Device(device) => self.turn_param(*track, *device, *param, *value),
                ParamHome::Pad { pad } => self.turn_pad(*track, *pad, *param, *value),
            },
            Devices::DeviceSetKey {
                track,
                device,
                source,
            } => {
                let (chain, _, found) = self.device_position(*track, *device)?;
                let source = source.map(|source| self.track(source)).transpose()?;
                let after = source.map(|source| source.id);
                self.check_key(chain.id, found, after)?;
                Ok(vec![Change::Key {
                    track_id: chain.id,
                    device_id: found.id,
                    before: found.settings.key(),
                    after,
                }])
            }
        }
    }

    /// エフェクトのデバイス (音源ではないもの) の位置。音源を指していたら断る。
    fn effect_position(
        &self,
        host: HostRef,
        device: DeviceRef,
    ) -> Result<(Chain<'_>, usize, &Device), CommandError> {
        let found = self.device_position(host, device)?;
        if found.2.kind() == DeviceKind::Instrument {
            return Err(ChainError::InstrumentIsFixed.into());
        }
        Ok(found)
    }
}
