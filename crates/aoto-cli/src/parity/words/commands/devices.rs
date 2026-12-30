//! デバイスのコマンドの、CLI での書き方。

use super::*;

use aoto_core::family::Devices;

pub(crate) fn devices(command: Devices<'_>) -> Line {
    match command {
        Devices::DeviceInsert {
            track,
            position,
            kind,
            chain: _,
        } => ("device-insert", vec![s(track), s(position), value(kind)]),
        Devices::DeviceRemove { track, device } => ("device-remove", vec![s(track), s(device)]),
        Devices::DeviceMove {
            track,
            device,
            position,
            chain: _,
        } => ("device-move", vec![s(track), s(device), s(position)]),
        Devices::DeviceSetBypass {
            track,
            device,
            bypassed,
        } => ("device-set-bypass", vec![s(track), s(device), s(bypassed)]),
        Devices::DeviceSetParam {
            track,
            device,
            param,
            value: to,
        } => (
            "device-set-param",
            vec![s(track), s(device), s(param), s(to)],
        ),
        Devices::DeviceSetKey {
            track,
            device,
            source,
        } => (
            "device-set-key",
            [s(track), s(device)]
                .into_iter()
                .chain(source.iter().map(s))
                .collect(),
        ),
    }
}
