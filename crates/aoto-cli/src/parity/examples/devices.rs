//! デバイスと、ミキサー。

use super::*;

pub(crate) fn devices() -> Vec<(Request, bool)> {
    let track: TrackRef = 1.into();
    vec![
        ok(Command::DeviceInsert {
            track: track.into(),
            position: 2,
            kind: DeviceKind::Filter,
            chain: None,
        }),
        ok(Command::DeviceMove {
            track: track.into(),
            device: 2.into(),
            position: 6,
            chain: None,
        }),
        ok(Command::DeviceSetBypass {
            track: track.into(),
            device: 6.into(),
            bypassed: true,
        }),
        ok(Command::DeviceRemove {
            track: track.into(),
            device: 6.into(),
        }),
        ok(Command::DeviceInsert {
            track: track.into(),
            position: 2,
            kind: DeviceKind::Eq,
            chain: None,
        }),
        ok(Command::DeviceSetParam {
            track: track.into(),
            device: 2.into(),
            param: ParamId::EqLowCut,
            value: BandSwitch::Enabled.into(),
        }),
        ok(Command::DeviceSetParam {
            track: track.into(),
            device: 2.into(),
            param: ParamId::EqBell1Db,
            value: (-7.5).into(),
        }),
        ok(Command::DeviceRemove {
            track: track.into(),
            device: 2.into(),
        }),
        ok(Command::DeviceInsert {
            track: track.into(),
            position: 2,
            kind: DeviceKind::Saturator,
            chain: None,
        }),
        ok(Command::DeviceSetParam {
            track: track.into(),
            device: 2.into(),
            param: ParamId::SatShape,
            value: SatShape::Diode.into(),
        }),
        ok(Command::DeviceRemove {
            track: track.into(),
            device: 2.into(),
        }),
        no(Command::DeviceRemove {
            track: track.into(),
            device: 1.into(),
        }),
        // 音源の前だけに入る、ノートのデバイス。
        no(Command::DeviceInsert {
            track: track.into(),
            position: 2,
            kind: DeviceKind::Chord,
            chain: None,
        }),
        ok(Command::DeviceInsert {
            track: track.into(),
            position: 1,
            kind: DeviceKind::Arpeggiator,
            chain: None,
        }),
        ok(Command::DeviceSetParam {
            track: track.into(),
            device: 1.into(),
            param: ParamId::ArpStyle,
            value: ArpStyle::Random.into(),
        }),
        ok(Command::DeviceInsert {
            track: track.into(),
            position: 1,
            kind: DeviceKind::Scale,
            chain: None,
        }),
        ok(Command::DeviceSetParam {
            track: track.into(),
            device: 1.into(),
            param: ParamId::ScaleRoot,
            value: ScaleRoot::FSharp.into(),
        }),
        ok(Command::DeviceSetParam {
            track: track.into(),
            device: 1.into(),
            param: ParamId::ScaleType,
            value: ScaleType::WholeTone.into(),
        }),
        ok(Command::DeviceMove {
            track: track.into(),
            device: 1.into(),
            position: 2,
            chain: None,
        }),
        no(Command::DeviceMove {
            track: track.into(),
            device: 1.into(),
            position: 3,
            chain: None,
        }),
        ok(Command::DeviceRemove {
            track: track.into(),
            device: 1.into(),
        }),
        ok(Command::DeviceRemove {
            track: track.into(),
            device: 1.into(),
        }),
        no(Command::DeviceInsert {
            track: Host::Master,
            position: 1,
            kind: DeviceKind::Scale,
            chain: None,
        }),
    ]
}

pub(crate) fn mixing() -> Vec<(Request, bool)> {
    let track: TrackRef = 1.into();
    vec![
        ok(Command::TrackSetMix {
            track,
            param: MixParam::VolumeDb,
            value: -6.0,
        }),
        ok(Command::TrackSetMix {
            track,
            param: MixParam::Pan,
            value: -0.5,
        }),
        no(Command::TrackSetMix {
            track,
            param: MixParam::Pan,
            value: 1.5,
        }),
        ok(Command::TrackSetMute { track, muted: true }),
        ok(Command::TrackSetOff { track, off: true }),
        ok(Command::TrackSetOff { track, off: false }),
        ok(Command::TrackSetSolo {
            track,
            soloed: true,
        }),
        ok(Command::TrackSetArm { track, armed: true }),
        no(Command::TrackSetMonitor {
            track,
            monitor: aoto_core::Monitor::In,
        }),
        ok(Command::ReturnAdd {
            name: "Room".to_owned(),
        }),
        ok(Command::GroupAdd {
            name: "Drums".to_owned(),
        }),
        ok(Command::TrackSetOutput {
            track,
            group: Some(3.into()),
        }),
        no(Command::TrackSetOutput {
            track: 3.into(),
            group: Some(3.into()),
        }),
        ok(Command::DeviceInsert {
            track: track.into(),
            position: 2,
            kind: DeviceKind::Compressor,
            chain: None,
        }),
        no(Command::DeviceSetKey {
            track: track.into(),
            device: 2.into(),
            source: Some(track),
        }),
        ok(Command::DeviceSetKey {
            track: track.into(),
            device: 2.into(),
            source: Some(2.into()),
        }),
        ok(Command::DeviceSetKey {
            track: track.into(),
            device: 2.into(),
            source: None,
        }),
        ok(Command::DeviceRemove {
            track: track.into(),
            device: 2.into(),
        }),
        ok(Command::SendSet {
            track,
            to: 2.into(),
            level_db: -6.0,
        }),
        ok(Command::SendSetPre {
            track,
            to: 2.into(),
            pre: true,
        }),
        no(Command::SendSet {
            track,
            to: 3.into(),
            level_db: 0.0,
        }),
        ok(Command::SendRemove {
            track,
            to: 2.into(),
        }),
        ok(Command::TrackSetOutput { track, group: None }),
        ok(Command::MasterSetVolume { volume_db: -3.0 }),
        no(Command::MasterSetVolume { volume_db: 7.0 }),
    ]
}

pub(crate) fn master_devices() -> Vec<(Request, bool)> {
    let track: TrackRef = 1.into();
    vec![
        ok(Command::DeviceInsert {
            track: Host::Master,
            position: 1,
            kind: DeviceKind::Limiter,
            chain: None,
        }),
        ok(Command::DeviceInsert {
            track: Host::Master,
            position: 1,
            kind: DeviceKind::Compressor,
            chain: None,
        }),
        no(Command::DeviceInsert {
            track: Host::Master,
            position: 1,
            kind: DeviceKind::Instrument,
            chain: None,
        }),
        ok(Command::DeviceSetParam {
            track: Host::Master,
            device: 2.into(),
            param: ParamId::LimCeilingDb,
            value: (-1.0).into(),
        }),
        ok(Command::DeviceSetKey {
            track: Host::Master,
            device: 1.into(),
            source: Some(track),
        }),
        ok(Command::DeviceMove {
            track: Host::Master,
            device: 1.into(),
            position: 2,
            chain: None,
        }),
        ok(Command::DeviceSetBypass {
            track: Host::Master,
            device: 2.into(),
            bypassed: true,
        }),
        ok(Command::DeviceRemove {
            track: Host::Master,
            device: 2.into(),
        }),
        no(Command::DeviceRemove {
            track: Host::Master,
            device: 2.into(),
        }),
    ]
}
