//! デバイスの変更。

use crate::assets::AssetSlot;
use crate::change::bit;
use crate::change::checks::{
    check_master_targets, check_slot_asset, check_track_targets, keep_histories, keep_mapped,
    keep_routed,
};
use crate::change::family::Devices;
use crate::change::find::{broken, insertion, position, track_at, track_by_id};
use crate::change::{Change, Direction};
use crate::command::CommandError;
use crate::devices::{check_place, check_room, ChainError, Device, DeviceKind};
use crate::ids::{AssetId, DeviceId, Host, TrackId};
use crate::parameters::ParamError;
use crate::project::{Project, SameBits};

impl Devices<'_> {
    /// [`Change::apply`]
    pub(super) fn apply(
        self,
        project: &mut Project,
        direction: Direction,
    ) -> Result<(), CommandError> {
        use Direction::{Back, Forward};
        match (self, direction) {
            (
                Self::DeviceAdded {
                    track,
                    device,
                    value,
                },
                Forward,
            )
            | (
                Self::DeviceRemoved {
                    track,
                    device,
                    value,
                },
                Back,
            ) => insert_device(project, *track, *device, value),
            (
                Self::DeviceAdded {
                    track,
                    device,
                    value,
                },
                Back,
            )
            | (
                Self::DeviceRemoved {
                    track,
                    device,
                    value,
                },
                Forward,
            ) => remove_device(project, *track, *device, value),
            (Self::DeviceMoved { track, from, to }, _) => {
                let (from, to) = direction.pick(from, to);
                move_device(project, *track, *from, *to)
            }
            (
                Self::DeviceBypass {
                    track_id,
                    device_id,
                    before,
                    after,
                },
                _,
            ) => {
                let (from, to) = direction.pick(before, after);
                let target = device_by_id(project, *track_id, *device_id)?;
                if target.kind() == DeviceKind::Instrument {
                    return Err(ChainError::InstrumentIsFixed.into());
                }
                if target.bypassed != *from {
                    return Err(broken(format!(
                        "the bypass of device {device_id} of {} is not the one that was recorded",
                        track_id.named()
                    )));
                }
                target.bypassed = *to;
                Ok(())
            }
            (
                Self::Param {
                    track_id,
                    device_id,
                    param,
                    before,
                    after,
                },
                _,
            ) => {
                let (from, to) = direction.pick(before, after);
                let target = device_by_id(project, *track_id, *device_id)?;
                let missing = ParamError::NoSuchParam {
                    device: target.kind(),
                    param: *param,
                };
                let current = target.settings.get(*param).ok_or(missing)?;
                if !current.same_bits(from) {
                    return Err(broken(format!(
                        "{param} of device {device_id} of {} is not {from}",
                        track_id.named()
                    )));
                }
                target.settings.set(*param, *to)?;
                Ok(())
            }
            (
                Self::Sample {
                    track_id,
                    device_id,
                    before,
                    after,
                },
                _,
            ) => {
                let step = direction.pick(before, after);
                put_asset(project, (*track_id, *device_id), AssetSlot::Sample, step)
            }
            (
                Self::Table {
                    track_id,
                    device_id,
                    before,
                    after,
                },
                _,
            ) => {
                let step = direction.pick(before, after);
                put_asset(project, (*track_id, *device_id), AssetSlot::Table, step)
            }
            (
                Self::Key {
                    track_id,
                    device_id,
                    before,
                    after,
                },
                _,
            ) => {
                let (from, to) = direction.pick(before, after);
                let target = device_by_id(project, *track_id, *device_id)?;
                match target.settings.key_mut() {
                    Some(key) if key == from => *key = *to,
                    _ => {
                        return Err(broken(format!(
                            "the key of device {device_id} of {} is not the one that was recorded",
                            track_id.named()
                        )));
                    }
                }
                keep_routed(project, |project| {
                    let target = device_by_id(project, *track_id, *device_id);
                    if let Some(key) = target.ok().and_then(|device| device.settings.key_mut()) {
                        *key = *from;
                    }
                })
            }
        }
    }

    /// [`Change::changes_nothing`]
    pub(super) fn changes_nothing(self) -> bool {
        match self {
            Self::Param { before, after, .. } => before.same_bits(after),
            Self::DeviceMoved { from, to, .. } => from == to,
            Self::DeviceBypass { before, after, .. } => before == after,
            Self::Sample { before, after, .. } | Self::Table { before, after, .. } => {
                before == after
            }
            Self::Key { before, after, .. } => before == after,
            Self::DeviceAdded { .. } | Self::DeviceRemoved { .. } => false,
        }
    }

    /// [`Change::touched`]
    pub(super) fn touched(self) -> Option<u16> {
        match self {
            Self::DeviceBypass { before, after, .. } => Some(bit(before != after, 0)),
            Self::Param { before, after, .. } => Some(bit(!before.same_bits(after), 0)),
            Self::Key { before, after, .. } => Some(bit(before != after, 0)),
            Self::Sample { before, after, .. } | Self::Table { before, after, .. } => {
                Some(bit(before != after, 0))
            }
            Self::DeviceAdded { .. } | Self::DeviceRemoved { .. } | Self::DeviceMoved { .. } => {
                None
            }
        }
    }

    /// [`Change::followed_by`]
    pub(super) fn followed_by(self, next: Self) -> Option<Change> {
        match (self, next) {
            (
                Self::DeviceBypass {
                    track_id,
                    device_id,
                    before,
                    after,
                },
                Self::DeviceBypass {
                    track_id: same_track,
                    device_id: same_device,
                    before: joint,
                    after: newer,
                },
            ) if (track_id, device_id) == (same_track, same_device) && after == joint => {
                Some(Change::DeviceBypass {
                    track_id: *track_id,
                    device_id: *device_id,
                    before: *before,
                    after: *newer,
                })
            }
            // 同じデバイス (ID が同じ) の、同じ名前のパラメータだけ。同じ位置にいる別のデバイスとは、まとめない。
            // 値を変えなかった変更でも、別のパラメータとはまとめない。
            (
                Self::Param {
                    track_id,
                    device_id,
                    param,
                    before,
                    after,
                },
                Self::Param {
                    track_id: same_track,
                    device_id: same_device,
                    param: same_param,
                    before: joint,
                    after: newer,
                },
            ) if (track_id, device_id, param) == (same_track, same_device, same_param)
                && after.same_bits(joint) =>
            {
                Some(Change::Param {
                    track_id: *track_id,
                    device_id: *device_id,
                    param: *param,
                    before: *before,
                    after: *newer,
                })
            }
            _ => None,
        }
    }

    /// [`Change::bytes`] のうち、ヒープのぶん。
    pub(super) fn heap_bytes(self) -> usize {
        match self {
            Self::DeviceMoved { .. }
            | Self::DeviceBypass { .. }
            | Self::Param { .. }
            | Self::Sample { .. }
            | Self::Table { .. }
            | Self::Key { .. } => 0,
            Self::DeviceAdded { .. } | Self::DeviceRemoved { .. } => size_of::<Device>(),
        }
    }
}

/// デバイスの `slot` を `from` から `to` にする。
fn put_asset(
    project: &mut Project,
    (track_id, device_id): (Host<TrackId>, DeviceId),
    slot: AssetSlot,
    (from, to): (&Option<AssetId>, &Option<AssetId>),
) -> Result<(), CommandError> {
    if let Some(asset) = to {
        check_slot_asset(project, slot, *asset)?;
    }
    let target = device_by_id(project, track_id, device_id)?;
    match target.settings.asset_mut(slot) {
        Some(own) if own == from => {
            *own = *to;
            Ok(())
        }
        _ => Err(broken(format!(
            "the {} of {} is not the one that was recorded",
            slot.called(),
            track_id.named()
        ))),
    }
}

/// `host` のチェーンと、その最初のエフェクトの位置 (0 始まり)。
fn chain_at(
    project: &mut Project,
    host: Host<usize>,
) -> Result<(bool, &mut Vec<Device>), CommandError> {
    let Host::Track(track) = host else {
        return Ok((false, &mut project.master.devices));
    };
    let track = track_at(project, track)?;
    Ok((track.role.has_instrument(), &mut track.devices))
}

/// エフェクト (音源ではないデバイス) の、チェーンの中の位置 (0 始まり)。音源の位置 (1) は断る。
fn effect_at(chain: &[Device], host: Host<usize>, device: usize) -> Result<usize, CommandError> {
    let index = position(device, chain.len(), &format!("device of {},", host.named()))?;
    if chain.get(index).map(Device::kind) == Some(DeviceKind::Instrument) {
        return Err(ChainError::InstrumentIsFixed.into());
    }
    Ok(index)
}

fn insert_device(
    project: &mut Project,
    host: Host<usize>,
    device: usize,
    value: &Device,
) -> Result<(), CommandError> {
    let (plays, chain) = chain_at(project, host)?;
    let index = insertion(device, chain.len(), "device")?;
    check_place(plays, chain, value.kind(), device)?;
    check_room(chain)?;
    value.settings.check()?;
    chain.insert(index, *value);
    let remove = |project: &mut Project| {
        if let Ok((_, chain)) = chain_at(project, host) {
            chain.remove(index);
        }
    };
    keep_histories(project, remove)?;
    if value.settings.key().is_none() {
        return Ok(());
    }
    keep_routed(project, remove)
}

fn remove_device(
    project: &mut Project,
    host: Host<usize>,
    device: usize,
    value: &Device,
) -> Result<(), CommandError> {
    let (_, chain) = chain_at(project, host)?;
    let index = effect_at(chain, host, device)?;
    if chain.get(index) != Some(value) {
        return Err(broken(format!(
            "device {device} of {} is not the one that was recorded",
            host.named()
        )));
    }
    chain.remove(index);
    let revert = |project: &mut Project| {
        if let Ok((_, chain)) = chain_at(project, host) {
            chain.insert(index, *value);
        }
    };
    let checked = match host {
        Host::Master => check_master_targets(&project.master),
        Host::Track(track) => check_track_targets(track_at(project, track)?),
    };
    if let Err(error) = checked {
        revert(project);
        return Err(error);
    }
    keep_mapped(project, revert)
}

/// チェーンの中のデバイスを、位置 `from` から位置 `to` へ動かす。
fn move_device(
    project: &mut Project,
    host: Host<usize>,
    from: usize,
    to: usize,
) -> Result<(), CommandError> {
    let (plays, chain) = chain_at(project, host)?;
    let from = effect_at(chain, host, from)?;
    let index = position(to, chain.len(), &format!("device of {},", host.named()))?;
    let moved = chain.remove(from);
    if let Err(error) = check_place(plays, chain, moved.kind(), to) {
        chain.insert(from, moved);
        return Err(error.into());
    }
    chain.insert(index, moved);
    Ok(())
}

/// `host` のチェーンの、ID が `device_id` のデバイス。
fn device_by_id(
    project: &mut Project,
    host: Host<TrackId>,
    device_id: DeviceId,
) -> Result<&mut Device, CommandError> {
    let chain = match host {
        Host::Master => &mut project.master.devices,
        Host::Track(track_id) => &mut track_by_id(project, track_id)?.devices,
    };
    let mut chain = chain.iter_mut();
    chain
        .find(|device| device.id == device_id)
        .ok_or_else(|| broken(format!("{} has no device {device_id}", host.named())))
}
