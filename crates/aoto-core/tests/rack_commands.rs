//! ラックのコマンド (#40): 何を作り、何を断り、なぜ断るか。Undo の 1 段になる単位。
//!
//! どの手のあとも表が並びに合うことと、Undo で 1 バイトも違わずに戻ることは、`tests/racks.rs` の性質テストが見る。

#![cfg(test)]

use aoto_core::{
    Command, CommandError, DeviceKind, EnvelopePoint, Host, HostRef, LfoRate, LfoShape, PointShape,
    Rack, Session, TrackRef,
};

const HOST: HostRef = Host::Track(TrackRef::Position(1));

fn run(session: &mut Session, command: &Command) {
    session
        .dispatch(command)
        .unwrap_or_else(|error| panic!("{command:?}: {error}"));
}

/// `command` を断り、何も変えない。返すのは、断った文。
fn refused(session: &mut Session, command: &Command) -> String {
    let before = session.clone();
    let error = session.dispatch(command).expect_err("refused");
    assert_eq!(*session, before, "{command:?}");
    error.to_string()
}

/// トラック 1: 音源と、エフェクト 8 つ (2 から 9)。
fn stage() -> Session {
    let mut session = Session::default();
    run(
        &mut session,
        &Command::TrackAdd {
            name: "A".to_owned(),
        },
    );
    for _ in 0..4 {
        let command = Command::DeviceInsert {
            track: HOST,
            position: 6,
            kind: DeviceKind::Gain,
            chain: None,
        };
        run(&mut session, &command);
    }
    session
}

fn group(first: usize, last: usize) -> Command {
    Command::RackGroup {
        track: HOST,
        first: first.into(),
        last: last.into(),
    }
}
fn add(rack: usize, name: Option<&str>) -> Command {
    Command::RackChainAdd {
        track: HOST,
        rack: rack.into(),
        name: name.map(str::to_owned),
    }
}
fn gain(rack: usize, chain: usize, gain_db: f32) -> Command {
    Command::RackChainSetGain {
        track: HOST,
        rack: rack.into(),
        chain: chain.into(),
        gain_db,
    }
}
fn mute(rack: usize, chain: usize, muted: bool) -> Command {
    Command::RackChainSetMute {
        track: HOST,
        rack: rack.into(),
        chain: chain.into(),
        muted,
    }
}
fn bypass(rack: usize, bypassed: bool) -> Command {
    Command::RackSetBypass {
        track: HOST,
        rack: rack.into(),
        bypassed,
    }
}
fn rename(rack: usize, chain: usize, name: &str) -> Command {
    let name = name.to_owned();
    Command::RackChainRename {
        track: HOST,
        rack: rack.into(),
        chain: chain.into(),
        name,
    }
}
fn drop_chain(rack: usize, chain: usize) -> Command {
    Command::RackChainRemove {
        track: HOST,
        rack: rack.into(),
        chain: chain.into(),
    }
}
fn ungroup(rack: usize) -> Command {
    Command::RackUngroup {
        track: HOST,
        rack: rack.into(),
    }
}
fn remove(rack: usize) -> Command {
    Command::RackRemove {
        track: HOST,
        rack: rack.into(),
    }
}

fn racks(session: &Session) -> &[Rack] {
    &session.project().tracks[0].racks
}

/// ラックごとの、中のデバイスの番号 (1 始まり)。
fn places(session: &Session) -> Vec<Vec<usize>> {
    let devices = &session.project().tracks[0].devices;
    let place = |id| devices.iter().position(|own| own.id == id).expect("there") + 1;
    racks(session)
        .iter()
        .map(|own| own.devices().map(place).collect())
        .collect()
}

#[test]
fn neighbours_become_a_rack_with_one_open_chain_and_the_devices_stay_where_they_are() {
    let mut session = stage();
    let before = session.project().tracks[0].devices.clone();
    run(&mut session, &group(3, 5));
    assert_eq!(session.project().tracks[0].devices, before);
    assert_eq!(places(&session), [vec![3, 4, 5]]);
    let [own] = racks(&session)[0].chains.as_slice() else {
        panic!("one chain")
    };
    assert_eq!(
        (own.name.as_str(), own.gain_db, own.muted),
        ("", 0.0, false)
    );
}

#[test]
fn racks_are_numbered_along_the_chain_not_by_age() {
    let mut session = stage();
    for (first, last) in [(8, 9), (2, 3), (5, 5)] {
        run(&mut session, &group(first, last));
    }
    assert_eq!(places(&session), [vec![2, 3], vec![5], vec![8, 9]]);
    // 並びの違う表は、ファイルから来ても通らない。
    let mut project = serde_json::to_value(session.project()).expect("json");
    project["tracks"][0]["racks"]
        .as_array_mut()
        .expect("racks")
        .swap(0, 1);
    let project: aoto_core::Project = serde_json::from_value(project).expect("project");
    let error = project.validate().expect_err("out of order").to_string();
    assert!(error.contains("in the order of the chain"), "{error}");
}

#[test]
fn what_cannot_be_grouped_is_refused_with_the_reason() {
    let mut session = stage();
    run(&mut session, &group(4, 5));
    for (first, last, why) in [
        (1, 2, "only effects can be in a rack"),
        (3, 2, "behind the last one"),
        (3, 4, "already in rack"),
        (5, 5, "already in rack"),
        (2, 10, "no device 10"),
        (0, 2, "no device 0"),
    ] {
        let error = refused(&mut session, &group(first, last));
        assert!(error.contains(why), "{first}-{last}: {error}");
    }
    // 鍵のあるコンプレッサーは入れない。鍵を外せば入る。
    run(
        &mut session,
        &Command::TrackAdd {
            name: "B".to_owned(),
        },
    );
    let insert = Command::DeviceInsert {
        track: HOST,
        position: 2,
        kind: DeviceKind::Compressor,
        chain: None,
    };
    run(&mut session, &insert);
    let key = |source: Option<usize>| Command::DeviceSetKey {
        track: HOST,
        device: 2.into(),
        source: source.map(Into::into),
    };
    run(&mut session, &key(Some(2)));
    let error = refused(&mut session, &group(2, 3));
    assert!(error.contains("device-set-key"), "{error}");
    run(&mut session, &key(None));
    run(&mut session, &group(2, 3));
}

#[test]
fn a_host_holds_four_racks_and_a_rack_four_chains() {
    let mut session = stage();
    for at in [2, 4, 6, 8] {
        run(&mut session, &group(at, at));
    }
    let error = refused(&mut session, &group(9, 9));
    assert!(error.contains("at most 4 racks"), "{error}");
    for name in [Some("Wet"), None, Some("")] {
        run(&mut session, &add(2, name));
    }
    let error = refused(&mut session, &add(2, None));
    assert!(error.contains("at most 4"), "{error}");
}

/// 空のチェーンは、入った音をそのまま出す。開いて足すと、音が大きくなる。
#[test]
fn a_new_chain_is_empty_and_muted() {
    let mut session = stage();
    run(&mut session, &group(2, 3));
    run(&mut session, &add(1, Some("Dry")));
    let own = &racks(&session)[0].chains[1];
    assert_eq!(
        (own.name.as_str(), own.gain_db, own.muted),
        ("Dry", 0.0, true)
    );
    assert_eq!(own.devices, []);
}

#[test]
fn ungrouping_leaves_the_devices_and_is_refused_while_it_would_change_the_sound() {
    let mut session = stage();
    let flat = session.project().clone();
    run(&mut session, &group(2, 4));
    run(&mut session, &add(1, None));
    run(&mut session, &gain(1, 1, -3.0));
    run(&mut session, &mute(1, 1, true));
    run(&mut session, &bypass(1, true));
    // 断る文が言うコマンドを、そのまま順に実行すれば、ほどける。
    for (named, way) in [
        ("rack-chain-remove", drop_chain(1, 2)),
        ("rack-chain-set-gain", gain(1, 1, 0.0)),
        ("rack-chain-set-mute", mute(1, 1, false)),
        ("rack-set-bypass with false", bypass(1, false)),
    ] {
        let error = refused(&mut session, &ungroup(1));
        assert!(error.contains(named), "{error}");
        run(&mut session, &way);
    }
    run(&mut session, &ungroup(1));
    assert_eq!(*session.project(), flat);
}

#[test]
fn the_last_chain_and_the_last_devices_go_only_with_the_rack() {
    let mut session = stage();
    run(&mut session, &group(2, 3));
    let error = refused(&mut session, &drop_chain(1, 1));
    assert!(
        error.contains("the only one of rack") && error.contains("rack-remove"),
        "{error}"
    );
    run(&mut session, &add(1, None));
    let error = refused(&mut session, &drop_chain(1, 1));
    assert!(
        error.contains("every device of rack") && error.contains("rack-remove"),
        "{error}"
    );
    run(&mut session, &drop_chain(1, 2));
}

/// ラックを消すと、中を指していた線・LFO の先・MIDI の割り当ても、同じ段で消え、Undo で全部、同じ ID で戻る。
#[test]
fn a_removed_rack_takes_what_pointed_into_it_along_in_one_step() {
    let mut session = stage();
    run(&mut session, &group(3, 4));
    let clip = Command::ClipSet {
        track: 1.into(),
        scene: 1.into(),
        name: "C".to_owned(),
    };
    run(
        &mut session,
        &Command::SceneAdd {
            name: "S".to_owned(),
        },
    );
    run(&mut session, &clip);
    let point = EnvelopePoint {
        beat: 0.0,
        value: 20.0.into(),
        shape: PointShape::default(),
    };
    let lfo = Command::LfoAdd {
        track: 1.into(),
        shape: LfoShape::Sine,
        rate: LfoRate::Beats(4.0),
    };
    run(&mut session, &lfo);
    // 4 は中、2 は外。
    for target in ["device_param/4/cutoff_hz", "device_param/2/drive_db"] {
        let target: aoto_core::EnvelopeTargetRef = target.parse().expect("target");
        let line = Command::EnvelopeSet {
            track: 1.into(),
            scene: 1.into(),
            target: target.into(),
            points: vec![point],
        };
        run(&mut session, &line);
        run(
            &mut session,
            &Command::LfoSetDepth {
                track: 1.into(),
                lfo: 1.into(),
                target,
                depth: 0.5,
            },
        );
    }
    for (number, target) in [
        (1, "device_param/1/4/cutoff_hz"),
        (2, "device_param/1/2/drive_db"),
    ] {
        let command = Command::MappingAdd {
            source: format!("1/cc/{number}").parse().expect("source"),
            target: target.parse().expect("target"),
        };
        run(&mut session, &command);
    }
    let count = |session: &Session| {
        let track = &session.project().tracks[0];
        let lines = track.clips[0].as_ref().expect("clip").envelopes.len();
        (
            lines,
            track.lfos[0].targets.len(),
            track.devices.len(),
            track.racks.len(),
            session.project().mappings.len(),
        )
    };
    assert_eq!(count(&session), (2, 2, 9, 1, 2));
    let full = session.project().clone();
    let depth = session.undo_depth();
    run(&mut session, &remove(1));
    assert_eq!(count(&session), (1, 1, 7, 0, 1));
    assert_eq!(session.undo_depth(), depth + 1);
    run(&mut session, &Command::Undo);
    assert_eq!(*session.project(), full);
}

#[test]
fn values_out_of_range_and_things_that_are_not_there_are_refused() {
    let mut session = stage();
    run(&mut session, &group(2, 3));
    for db in [6.1, -70.1, f32::NAN, f32::INFINITY] {
        let error = refused(&mut session, &gain(1, 1, db));
        assert!(error.contains("out of range"), "{db}: {error}");
    }
    let error = refused(&mut session, &rename(1, 1, &"n".repeat(256)));
    assert!(error.contains("too long"), "{error}");
    run(&mut session, &rename(1, 1, &"n".repeat(255)));
    for command in [
        ungroup(2),
        remove(0),
        add(2, None),
        gain(2, 1, 0.0),
        bypass(2, true),
    ] {
        let error = refused(&mut session, &command);
        assert!(error.contains("has no rack"), "{error}");
    }
    let error = refused(&mut session, &mute(1, 2, true));
    assert!(error.contains("has no chain 2"), "{error}");
    // -0.0 は、0.0 として入る。
    run(&mut session, &gain(1, 1, -0.0));
    assert!(racks(&session)[0].chains[0].gain_db.is_sign_positive());
}

#[test]
fn a_drag_of_one_chain_gain_is_one_step_and_nothing_else_joins_it() {
    let mut session = stage();
    run(&mut session, &group(2, 3));
    run(&mut session, &add(1, None));
    let start = session.project().clone();
    let depth = session.undo_depth();
    let turn = |session: &mut Session, commands: &[Command], key: &str| {
        session.transact(commands, None, Some(key)).expect("turn");
    };
    // はじめの値を通って、反対側へ抜ける。同じ値が続くこともある。
    for db in [-1.0, -2.0, -2.0, 0.0, 1.0, 2.0, 2.0] {
        turn(&mut session, &[gain(1, 1, db)], "drag");
    }
    assert_eq!(session.undo_depth(), depth + 1);
    run(&mut session, &Command::Undo);
    assert_eq!(*session.project(), start);
    run(&mut session, &Command::Redo);
    assert_eq!(racks(&session)[0].chains[0].gain_db, 2.0);
    // 別のチェーン、ミュート、名前は、合言葉が同じでも別の段。別の合言葉も。
    turn(&mut session, &[gain(1, 1, 3.0)], "again");
    for (steps, command) in (2..).zip([
        gain(1, 2, 1.0),
        mute(1, 2, false),
        gain(1, 2, 2.0),
        rename(1, 2, "Dry"),
        gain(1, 2, 3.0),
        add(1, None),
        bypass(1, true),
        gain(1, 2, 4.0),
    ]) {
        turn(&mut session, std::slice::from_ref(&command), "again");
        assert_eq!(session.undo_depth(), depth + 1 + steps, "{command:?}");
    }
    // 音量と一緒にバイパスも替えたものは、音量だけを動かした段に混ざらない。
    let steps = session.undo_depth();
    turn(&mut session, &[gain(1, 2, 5.0), bypass(1, false)], "again");
    assert_eq!(session.undo_depth(), steps + 1);
}

/// 2 本の音量を一緒に動かすと、どちらを動かしているのかを言えない: まとめて実行した 1 回ごとに 1 段。どの段も、Undo で戻る。
#[test]
fn two_chains_moved_together_are_a_step_each_time() {
    let mut session = stage();
    run(&mut session, &group(2, 3));
    run(&mut session, &add(1, None));
    let depth = session.undo_depth();
    let mut states = Vec::new();
    for db in [-1.0, -2.0, -3.0] {
        states.push(session.project().clone());
        let both = [gain(1, 1, db), gain(1, 2, db)];
        session.transact(&both, None, Some("both")).expect("both");
    }
    assert_eq!(session.undo_depth(), depth + 3);
    for state in states.iter().rev() {
        run(&mut session, &Command::Undo);
        assert_eq!(session.project(), state);
    }
}

#[test]
fn the_racks_of_the_master_take_the_same_commands() {
    let mut session = stage();
    let track = Host::Master;
    run(
        &mut session,
        &Command::DeviceInsert {
            track,
            position: 1,
            kind: DeviceKind::Gain,
            chain: None,
        },
    );
    let count = session.project().master.devices.len();
    run(
        &mut session,
        &Command::RackGroup {
            track,
            first: 1.into(),
            last: 1.into(),
        },
    );
    assert_eq!(session.project().master.racks.len(), 1);
    let error = session.dispatch(&Command::RackUngroup {
        track,
        rack: 2.into(),
    });
    assert_eq!(
        error,
        Err(CommandError::NoSuchRack {
            track,
            rack: 2.into()
        })
    );
    run(
        &mut session,
        &Command::RackRemove {
            track,
            rack: 1.into(),
        },
    );
    assert_eq!(session.project().master.racks.len(), 0);
    assert_eq!(session.project().master.devices.len(), count - 1);
}

/// 切っても、変わるのはラックの 1 項目だけ。切ってあるあいだの編集は、切っていないときと同じに入り、戻せば、切らなかったのと同じ中身になる。
#[test]
fn a_bypass_changes_nothing_else_and_lets_every_edit_through() {
    let mut session = stage();
    run(&mut session, &group(2, 4));
    run(&mut session, &add(1, None));
    run(&mut session, &mute(1, 1, true));
    let before = session.project().clone();
    let depth = session.undo_depth();
    run(&mut session, &bypass(1, true));
    run(&mut session, &bypass(1, true));
    assert_eq!(session.undo_depth(), depth + 1, "同じ値は、段にならない");
    assert!(racks(&session)[0].bypassed);
    assert_eq!(
        session.project().tracks[0].devices,
        before.tracks[0].devices
    );
    assert_eq!(racks(&session)[0].chains, before.tracks[0].racks[0].chains);
    run(&mut session, &Command::Undo);
    assert_eq!(*session.project(), before);

    let edits = [
        gain(1, 2, -6.0),
        mute(1, 1, false),
        rename(1, 2, "Dry"),
        Command::DeviceSetBypass {
            track: HOST,
            device: 3.into(),
            bypassed: true,
        },
        Command::RackMove {
            track: HOST,
            rack: 1.into(),
            position: 4,
        },
        drop_chain(1, 2),
    ];
    let mut plain = session.clone();
    run(&mut session, &bypass(1, true));
    for edit in &edits {
        run(&mut session, edit);
        run(&mut plain, edit);
        assert!(racks(&session)[0].bypassed, "{edit:?}");
    }
    run(&mut session, &bypass(1, false));
    assert_eq!(session.project(), plain.project());
}
