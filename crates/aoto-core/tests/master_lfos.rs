//! マスターの LFO (#351)。形・速さ・量の決まりはトラックのものと同じ (`lfos.rs`) なので、ここで見るのは、持ち主がマスターであることだけ。

#![cfg(test)]

use aoto_core::{
    Automated, Command, CommandError, DeviceKind, Host, LfoError, LfoRate, LfoShape, MixParam,
    ParamId, Session, MAX_LFOS_PER_TRACK,
};

fn run(session: &mut Session, commands: &[Command]) {
    for command in commands {
        let done = session.dispatch(command);
        done.unwrap_or_else(|error| panic!("{command:?}: {error}"));
    }
}

const ADD: Command = Command::LfoAdd {
    track: Host::Master,
    shape: LfoShape::Sine,
    rate: LfoRate::Beats(4.0),
};

fn aim(target: &str, depth: f32) -> Command {
    Command::LfoSetDepth {
        track: Host::Master,
        lfo: 1.into(),
        target: target.parse().expect("a target"),
        depth,
    }
}

/// トラック 1 つと、マスターのゲイン 1 つと、その両方と音量を動かす LFO。
fn swayed() -> Session {
    let mut session = Session::default();
    run(
        &mut session,
        &[
            Command::TrackAdd { name: "t".into() },
            Command::DeviceInsert {
                track: Host::Master,
                position: 1,
                kind: DeviceKind::Gain,
                chain: None,
            },
            ADD,
            aim("device_param/1/gain_db", 0.25),
            aim("track_mix/volume_db", -0.5),
        ],
    );
    session
}

fn targets(session: &Session) -> Vec<Automated> {
    let lfos = &session.project().master.lfos;
    let targets = lfos.iter().flat_map(|own| &own.targets);
    targets.map(|own| own.target).collect()
}

const VOLUME: Automated = Automated::TrackMix {
    param: MixParam::VolumeDb,
};

/// 動かせるのは、音量と、自分のデバイスだけ。断ったものは、何も変えない。トラックのものとは混ざらない。
#[test]
fn an_lfo_of_the_master_moves_its_volume_and_its_own_devices() {
    let mut session = swayed();
    let project = session.project();
    let gain = Automated::DeviceParam {
        device: project.master.devices[0].id,
        param: ParamId::GainDb,
    };
    // 並びは、いつも先の順。
    assert_eq!(targets(&session), [gain, VOLUME]);
    assert!(project.tracks[0].lfos.is_empty());

    let before = session.clone();
    for target in [
        "track_mix/pan",
        "send_level/1",
        "device_param/2/gain_db",
        "device_param/1/cutoff_hz",
    ] {
        session.dispatch(&aim(target, 0.5)).expect_err(target);
        assert_eq!(session, before, "{target}");
    }
    // 番号で指しても、ID で指しても、トラックの LFO には届かない。
    let own = session.project().master.lfos[0].id;
    for lfo in [1.into(), aoto_core::Ref::Id { id: own }] {
        let remove = Command::LfoRemove {
            track: 1.into(),
            lfo,
        };
        let error = session.dispatch(&remove).expect_err("not of the track");
        assert!(matches!(error, CommandError::NoSuchLfo { .. }), "{error}");
        assert_eq!(session, before);
    }
}

#[test]
fn the_master_holds_as_many_lfos_as_a_track() {
    let mut session = Session::default();
    for _ in 0..MAX_LFOS_PER_TRACK {
        run(&mut session, &[ADD]);
    }
    let before = session.clone();
    let error = session.dispatch(&ADD).expect_err("full");
    assert!(
        matches!(error, CommandError::Lfo(LfoError::TooMany { .. })),
        "{error}"
    );
    assert_eq!(session, before);
}

/// 先のデバイスを消すと、それを指す量も消え、Undo 1 回で、どちらも ID まで戻る。
#[test]
fn removing_a_device_of_the_master_lets_go_of_it_and_undo_brings_both_back() {
    let mut session = swayed();
    let before = session.project().clone();
    let remove = Command::DeviceRemove {
        track: Host::Master,
        device: 1.into(),
    };
    run(&mut session, &[remove]);
    assert_eq!(targets(&session), [VOLUME]);
    let after = session.project().clone();
    run(&mut session, &[Command::Undo]);
    assert_eq!(*session.project(), before);
    run(&mut session, &[Command::Redo]);
    assert_eq!(*session.project(), after);
}
