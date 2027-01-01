//! ラックとマクロ。

use super::*;

pub(crate) fn racks() -> Vec<(Request, bool)> {
    vec![
        // ラック: 作り、チェーンを足し、混ぜ方を変え、ほどけないうちは断り、ほどく。もう 1 度作って、デバイスごと消す。
        ok(Command::DeviceInsert {
            track: Host::Master,
            position: 1,
            kind: DeviceKind::Gain,
            chain: None,
        }),
        ok(Command::RackGroup {
            track: Host::Master,
            first: 1.into(),
            last: 1.into(),
        }),
        ok(Command::RackChainAdd {
            track: Host::Master,
            rack: 1.into(),
            name: Some("Wet side".to_owned()),
        }),
        ok(Command::RackChainAdd {
            track: Host::Master,
            rack: 1.into(),
            name: None,
        }),
        ok(Command::RackChainRename {
            track: Host::Master,
            rack: 1.into(),
            chain: 3.into(),
            name: "Dry".to_owned(),
        }),
        ok(Command::RackChainSetGain {
            track: Host::Master,
            rack: 1.into(),
            chain: 2.into(),
            gain_db: -6.5,
        }),
        ok(Command::RackChainSetMute {
            track: Host::Master,
            rack: 1.into(),
            chain: 2.into(),
            muted: false,
        }),
        // ラックごとのバイパス: 切って、戻す。
        ok(Command::RackSetBypass {
            track: Host::Master,
            rack: 1.into(),
            bypassed: true,
        }),
        ok(Command::RackSetBypass {
            track: Host::Master,
            rack: 1.into(),
            bypassed: false,
        }),
        // マクロ: 足し、名前を変え、先を足し、範囲を替え、外し、消す。
        ok(Command::MacroAdd {
            track: Host::Master,
            rack: 1.into(),
            name: Some("Wet side".to_owned()),
        }),
        ok(Command::MacroAdd {
            track: Host::Master,
            rack: 1.into(),
            name: None,
        }),
        ok(Command::MacroRename {
            track: Host::Master,
            r#macro: "1.1".parse().expect("macro"),
            name: "Push".to_owned(),
        }),
        ok(Command::MacroMap {
            track: Host::Master,
            r#macro: "1.1".parse().expect("macro"),
            device: 1.into(),
            param: ParamId::GainDb,
            from: Some(-12.5),
            to: Some(6.0),
        }),
        ok(Command::MacroMap {
            track: Host::Master,
            r#macro: "1.1".parse().expect("macro"),
            device: 1.into(),
            param: ParamId::GainDb,
            from: None,
            to: Some(-20.0),
        }),
        no(Command::MacroMap {
            track: Host::Master,
            r#macro: "1.2".parse().expect("macro"),
            device: 1.into(),
            param: ParamId::GainDb,
            from: None,
            to: None,
        }),
        no(Command::MacroMap {
            track: Host::Master,
            r#macro: "id:1".parse().expect("macro"),
            device: 1.into(),
            param: ParamId::GainDb,
            from: None,
            to: None,
        }),
        ok(Command::MacroSet {
            track: Host::Master,
            r#macro: "1.1".parse().expect("macro"),
            value: 0.25,
        }),
        no(Command::MacroSet {
            track: Host::Master,
            r#macro: "1.1".parse().expect("macro"),
            value: -0.5,
        }),
        ok(Command::MacroUnmap {
            track: Host::Master,
            r#macro: "1.1".parse().expect("macro"),
            device: 1.into(),
            param: ParamId::GainDb,
        }),
        no(Command::MacroUnmap {
            track: Host::Master,
            r#macro: "1.1".parse().expect("macro"),
            device: 1.into(),
            param: ParamId::GainDb,
        }),
        ok(Command::MacroRemove {
            track: Host::Master,
            r#macro: "1.2".parse().expect("macro"),
        }),
        no(Command::RackUngroup {
            track: Host::Master,
            rack: 1.into(),
        }),
    ]
}

pub(crate) fn moved_racks() -> Vec<(Request, bool)> {
    let track: TrackRef = 1.into();
    vec![
        // まるごと動かす。
        ok(Command::RackMove {
            track: Host::Master,
            rack: 1.into(),
            position: 1,
        }),
        no(Command::RackMove {
            track: Host::Master,
            rack: 1.into(),
            position: 20,
        }),
        // 挿す、チェーンをまたぐ、外へ出す。最後の 1 つは出せない。書かなければ、いまのチェーンから出ない。
        ok(Command::DeviceInsert {
            track: Host::Master,
            position: 2,
            kind: DeviceKind::Gain,
            chain: Some(within(1, 2)),
        }),
        ok(Command::DeviceMove {
            track: Host::Master,
            device: 2.into(),
            position: 2,
            chain: Some(within(1, 3)),
        }),
        no(Command::DeviceMove {
            track: Host::Master,
            device: 2.into(),
            position: 1,
            chain: None,
        }),
        ok(Command::DeviceMove {
            track: Host::Master,
            device: 2.into(),
            position: 2,
            chain: Some(ChainPlace::OUTSIDE),
        }),
        no(Command::DeviceMove {
            track: Host::Master,
            device: 1.into(),
            position: 1,
            chain: Some(ChainPlace::OUTSIDE),
        }),
        ok(Command::DeviceRemove {
            track: Host::Master,
            device: 2.into(),
        }),
        ok(Command::RackChainDuplicate {
            track: Host::Master,
            rack: 1.into(),
            chain: 1.into(),
        }),
        no(Command::RackChainDuplicate {
            track: Host::Master,
            rack: 1.into(),
            chain: 9.into(),
        }),
        ok(Command::RackChainRemove {
            track: Host::Master,
            rack: 1.into(),
            chain: 2.into(),
        }),
        ok(Command::RackChainRemove {
            track: Host::Master,
            rack: 1.into(),
            chain: 2.into(),
        }),
        no(Command::RackChainRemove {
            track: Host::Master,
            rack: 1.into(),
            chain: 1.into(),
        }),
        ok(Command::RackChainRemove {
            track: Host::Master,
            rack: 1.into(),
            chain: 2.into(),
        }),
        ok(Command::RackUngroup {
            track: Host::Master,
            rack: 1.into(),
        }),
        ok(Command::RackGroup {
            track: Host::Master,
            first: 1.into(),
            last: 1.into(),
        }),
        ok(Command::RackRemove {
            track: Host::Master,
            rack: 1.into(),
        }),
        ok(Command::Undo),
        ok(Command::Undo),
        ok(Command::LfoSetShape {
            track: Host::Track(track),
            lfo: 1.into(),
            shape: aoto_core::LfoShape::SampleHold,
        }),
        ok(Command::LfoSetRate {
            track: Host::Track(track),
            lfo: 1.into(),
            rate: aoto_core::LfoRate::Hz(0.5),
        }),
        ok(Command::LfoSetPhase {
            track: Host::Track(track),
            lfo: 1.into(),
            phase: 0.25,
        }),
        ok(Command::LfoSetSeed {
            track: Host::Track(track),
            lfo: 1.into(),
            seed: 7,
        }),
        ok(Command::LfoSetDepth {
            track: Host::Track(track),
            lfo: 1.into(),
            target: "track_mix/pan".parse().expect("target"),
            depth: -0.5,
        }),
        no(Command::LfoSetDepth {
            track: Host::Track(track),
            lfo: 1.into(),
            target: "device_param/1/instrument".parse().expect("target"),
            depth: 0.5,
        }),
        ok(Command::LfoClearTarget {
            track: Host::Track(track),
            lfo: 1.into(),
            target: "track_mix/pan".parse().expect("target"),
        }),
        ok(Command::LfoRemove {
            track: Host::Track(track),
            lfo: 1.into(),
        }),
    ]
}
