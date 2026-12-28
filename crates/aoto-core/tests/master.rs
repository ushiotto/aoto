//! マスターのデバイスチェーン: トラックのチェーンと同じコマンドで動き、音源を持たず、鍵の出どころにならない。

#![cfg(test)]

use std::collections::BTreeSet;

use aoto_core::{
    ChainError, Command, CommandError, Device, DeviceKind, Host, HostRef, MapControl, MapSource,
    MapTarget, ParamId, ParamValue, Session, MAX_EFFECTS_PER_TRACK, MAX_HISTORY_DEVICES,
};

const MASTER: HostRef = Host::Master;

fn insert(track: impl Into<HostRef>, position: usize, kind: DeviceKind) -> Command {
    Command::DeviceInsert {
        track: track.into(),
        position,
        kind,
        chain: None,
    }
}

fn set(device: usize, param: ParamId, value: impl Into<ParamValue>) -> Command {
    Command::DeviceSetParam {
        track: MASTER,
        device: device.into(),
        param,
        value: value.into(),
    }
}

fn key(track: HostRef, device: usize, source: usize) -> Command {
    Command::DeviceSetKey {
        track,
        device: device.into(),
        source: Some(source.into()),
    }
}

/// トラックとリターンとグループが 1 本ずつ (この順) の曲に、`commands` を当てたもの。
fn song(commands: &[Command]) -> Session {
    let mut s = Session::default();
    let name = || "x".to_owned();
    let strips = [
        Command::TrackAdd { name: name() },
        Command::ReturnAdd { name: name() },
        Command::GroupAdd { name: name() },
    ];
    for command in strips.iter().chain(commands) {
        s.dispatch(command).expect("command");
    }
    s
}

fn chain(s: &Session) -> &[Device] {
    &s.project().master.devices
}

fn kinds(s: &Session) -> Vec<DeviceKind> {
    chain(s).iter().map(Device::kind).collect()
}

fn json(s: &Session) -> String {
    serde_json::to_string(s).expect("json")
}

/// `command` は断られ、何も変えない。
fn refused(s: &mut Session, command: &Command) -> CommandError {
    let before = json(s);
    let error = s.dispatch(command).expect_err("refused");
    assert_eq!(json(s), before, "{command:?}");
    error
}

#[test]
fn a_new_project_has_nothing_on_the_master() {
    assert_eq!(chain(&Session::default()), []);
    assert_eq!(chain(&Session::demo()), []);
}

#[test]
fn every_device_command_works_on_the_master_and_undo_and_redo_restore_the_same_state() {
    let mut s = song(&[]);
    let mut states = vec![json(&s)];
    let commands = [
        insert(MASTER, 1, DeviceKind::Limiter),
        insert(MASTER, 1, DeviceKind::Compressor),
        insert(MASTER, 2, DeviceKind::Eq),
        set(3, ParamId::LimCeilingDb, -1.0),
        key(MASTER, 1, 1),
        Command::DeviceSetBypass {
            track: MASTER,
            device: 2.into(),
            bypassed: true,
        },
        Command::DeviceMove {
            track: MASTER,
            device: 1.into(),
            position: 2,
            chain: None,
        },
        Command::DeviceRemove {
            track: MASTER,
            device: 1.into(),
        },
    ];
    let project = |s: &Session| serde_json::to_string(s.project()).expect("json");
    states[0] = project(&s);
    for command in &commands {
        s.dispatch(command).expect("command");
        states.push(project(&s));
    }
    assert_eq!(kinds(&s), [DeviceKind::Compressor, DeviceKind::Limiter]);
    assert_eq!(chain(&s)[0].settings.key(), Some(s.project().tracks[0].id));
    for state in states.iter().rev().skip(1) {
        s.dispatch(&Command::Undo).expect("undo");
        assert_eq!(&project(&s), state);
    }
    for state in &states[1..] {
        s.dispatch(&Command::Redo).expect("redo");
        assert_eq!(&project(&s), state);
    }
}

#[test]
fn the_master_holds_no_instrument_and_a_bounded_number_of_devices() {
    let mut s = song(&[]);
    refused(&mut s, &insert(MASTER, 1, DeviceKind::Instrument));
    for _ in 0..MAX_EFFECTS_PER_TRACK {
        s.dispatch(&insert(MASTER, 1, DeviceKind::Gain))
            .expect("room");
    }
    let error = refused(&mut s, &insert(MASTER, 1, DeviceKind::Gain));
    assert!(
        matches!(error, CommandError::Chain(ChainError::Full)),
        "{error:?}"
    );
}

/// 長い履歴を持つデバイスの上限と、新しい ID は、マスターのものも数える。
#[test]
fn the_limits_and_the_ids_of_a_project_count_the_devices_on_the_master() {
    let more = (0..4).map(|_| Command::GroupAdd {
        name: "x".to_owned(),
    });
    let mut s = song(&more.collect::<Vec<_>>());
    let strips = (2..=7usize).map(HostRef::from);
    let mut held = 0;
    for host in [MASTER].into_iter().chain(strips) {
        while held < MAX_HISTORY_DEVICES && s.dispatch(&insert(host, 1, DeviceKind::Reverb)).is_ok()
        {
            held += 1;
        }
    }
    assert_eq!(held, MAX_HISTORY_DEVICES);
    let error = refused(&mut s, &insert(7usize, 1, DeviceKind::Reverb));
    assert!(
        matches!(error, CommandError::Chain(ChainError::TooManyHistories)),
        "{error:?}"
    );
    let tracks = s.project().tracks.iter().flat_map(|track| &track.devices);
    let ids: BTreeSet<_> = chain(&s).iter().chain(tracks).map(|own| own.id).collect();
    let on_tracks: usize = s.project().tracks.iter().map(|own| own.devices.len()).sum();
    assert_eq!(ids.len(), on_tracks + MAX_EFFECTS_PER_TRACK);
}

#[test]
fn a_missing_device_on_the_master_is_refused_by_name() {
    let mut s = song(&[insert(MASTER, 1, DeviceKind::Limiter)]);
    let error = refused(&mut s, &set(2, ParamId::LimCeilingDb, -1.0));
    assert!(error.to_string().contains("the master"), "{error}");
    // 端の外へは動かせず、よそのトラックのデバイスは、ID でも指せない。
    refused(
        &mut s,
        &Command::DeviceMove {
            track: MASTER,
            device: 1.into(),
            position: 2,
            chain: None,
        },
    );
    let stranger = s.project().tracks[0].devices[1].id;
    refused(
        &mut s,
        &Command::DeviceRemove {
            track: MASTER,
            device: stranger.into(),
        },
    );
}

#[test]
fn any_strip_can_be_the_key_on_the_master_and_removing_it_gives_the_input_back() {
    for source in 1..=3 {
        let mut s = song(&[
            insert(MASTER, 1, DeviceKind::Compressor),
            key(MASTER, 1, source),
        ]);
        let before = serde_json::to_string(s.project()).expect("json");
        s.dispatch(&Command::TrackRemove {
            track: source.into(),
        })
        .expect("remove");
        assert_eq!(chain(&s)[0].settings.key(), None);
        s.dispatch(&Command::Undo).expect("undo");
        assert_eq!(serde_json::to_string(s.project()).expect("json"), before);
    }
}

#[test]
fn the_master_is_written_as_a_word_and_tracks_as_before() {
    for (text, command) in [
        (
            r#"{"type":"device_insert","track":"master","position":1,"kind":"limiter"}"#,
            insert(MASTER, 1, DeviceKind::Limiter),
        ),
        (
            r#"{"type":"device_insert","track":3,"position":1,"kind":"limiter"}"#,
            insert(3, 1, DeviceKind::Limiter),
        ),
    ] {
        assert_eq!(serde_json::to_string(&command).expect("json"), text);
        assert_eq!(
            serde_json::from_str::<Command>(text).expect("read"),
            command
        );
    }
    for (text, host) in [("master", MASTER), ("3", 3.into())] {
        assert_eq!(text.parse::<HostRef>().expect("parse"), host);
        assert_eq!(host.to_string(), text);
    }
    assert_eq!("id:17".parse::<HostRef>().expect("id").to_string(), "id:17");
    for wrong in ["Master", "main", "", "0x1", "id:"] {
        assert!(wrong.parse::<HostRef>().is_err(), "{wrong}");
        let json = format!(r#"{{"type":"device_remove","track":"{wrong}","device":1}}"#);
        assert!(serde_json::from_str::<Command>(&json).is_err(), "{wrong}");
    }
    // 綴りは 1 つだけ。
    for other in [r#"{"master":null}"#, r#"["master"]"#, r#""Master""#, "null"] {
        assert!(serde_json::from_str::<HostRef>(other).is_err(), "{other}");
    }
    // マスターを指せるのは、デバイスのコマンドだけ。
    let mute = r#"{"type":"track_set_mute","track":"master","muted":true}"#;
    assert!(serde_json::from_str::<Command>(mute).is_err());
}

#[test]
fn a_control_mapped_to_a_device_on_the_master_goes_with_the_device() {
    let map = Command::MappingAdd {
        source: MapSource {
            input: None,
            channel: 1,
            control: MapControl::Cc(7),
        },
        target: MapTarget::DeviceParam {
            track: MASTER,
            device: 1.into(),
            param: ParamId::LimCeilingDb,
        },
    };
    let mut s = song(&[insert(MASTER, 1, DeviceKind::Limiter), map]);
    let mapped = s.project().mappings.clone();
    assert_eq!(mapped.len(), 1);
    let turned = mapped[0].set(ParamValue::Number(-20.0)).expect("a value");
    s.dispatch(&turned).expect("turn");
    let lowest = chain(&s)[0].settings.get(ParamId::LimCeilingDb);
    let Some(ParamValue::Number(lowest)) = lowest else {
        panic!("{lowest:?}")
    };
    assert!(lowest < -1.0, "{lowest}");
    let turned_to = mapped[0].current(s.project());
    s.dispatch(&Command::DeviceRemove {
        track: MASTER,
        device: 1.into(),
    })
    .expect("remove");
    assert_eq!(s.project().mappings, []);
    assert_eq!(turned_to, Some(ParamValue::Number(lowest)));
    s.dispatch(&Command::Undo).expect("undo");
    assert_eq!(s.project().mappings, mapped);
}
