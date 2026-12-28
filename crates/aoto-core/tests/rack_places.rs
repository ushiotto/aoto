//! デバイスを、ラックのチェーンへ挿す・入れる・またぐ・出す (#40): `device-insert` と `device-move` の `--chain`。

#![cfg(test)]

use aoto_core::strategies::RackSeed;
use aoto_core::{
    ChainPlace, Command, DeviceKind, Host, HostRef, LfoRate, LfoShape, Project, Session, TrackRef,
};

const HOST: HostRef = Host::Track(TrackRef::Position(1));

fn run(session: &mut Session, command: &Command) {
    let done = session.dispatch(command);
    done.unwrap_or_else(|error| panic!("{command:?}: {error}"));
}

fn refused(session: &mut Session, command: &Command) -> String {
    let before = session.clone();
    let error = session.dispatch(command).expect_err("refused");
    assert_eq!(*session, before, "{command:?}");
    error.to_string()
}

fn insert(position: usize, kind: DeviceKind, chain: Option<&str>) -> Command {
    let chain = chain.map(|chain| chain.parse().expect("a chain"));
    Command::DeviceInsert {
        track: HOST,
        position,
        kind,
        chain,
    }
}

fn shift(device: usize, position: usize, chain: Option<&str>) -> Command {
    let chain = chain.map(|chain| chain.parse().expect("a chain"));
    Command::DeviceMove {
        track: HOST,
        device: device.into(),
        position,
        chain,
    }
}

/// トラック 1: 音源 (1) と、ゲイン 7 つ (2 から 8)。ラック 1 は 3 本: 3 と 4、空、5。ラック 2 は 1 本: 7。
fn stage() -> Session {
    let mut session = Session::default();
    run(
        &mut session,
        &Command::TrackAdd {
            name: "A".to_owned(),
        },
    );
    for _ in 0..4 {
        run(
            &mut session,
            &Command::DeviceRemove {
                track: HOST,
                device: 2.into(),
            },
        );
    }
    for _ in 0..7 {
        run(&mut session, &insert(2, DeviceKind::Gain, None));
    }
    for (first, chains) in [(1, &[2, 0, 1][..]), (5, &[1])] {
        RackSeed::of(0, first, chains)
            .place(&mut session)
            .expect("a rack");
    }
    session
}

/// ラックごと、チェーンごとの、中のデバイスの番号 (1 始まり)。
fn lanes(project: &Project) -> Vec<Vec<Vec<usize>>> {
    let own = &project.tracks[0];
    let place = |id| {
        own.devices
            .iter()
            .position(|it| it.id == id)
            .expect("there")
            + 1
    };
    let of = |rack: &aoto_core::Rack| {
        let chains = rack.chains.iter();
        chains
            .map(|own| own.devices.iter().map(|id| place(*id)).collect())
            .collect()
    };
    own.racks.iter().map(of).collect()
}

#[test]
fn a_device_is_inserted_at_every_place_of_a_chain_and_nowhere_else() {
    let session = stage();
    assert_eq!(
        lanes(session.project()),
        [vec![vec![3, 4], vec![], vec![5]], vec![vec![7]]]
    );
    // チェーンごとの、挿せる位置。空のチェーンには 1 つ。
    let rooms = [
        ("1.1", 3..=5),
        ("1.2", 5..=5),
        ("1.3", 5..=6),
        ("2.1", 7..=8),
    ];
    for (at, room) in rooms {
        for position in 2..=9 {
            let command = insert(position, DeviceKind::Eq, Some(at));
            let mut session = session.clone();
            if !room.contains(&position) {
                let error = refused(&mut session, &command);
                let (first, last) = (room.start(), room.end());
                let span = if first == last {
                    format!("use position {first}")
                } else {
                    format!("use a position from {first} to {last}")
                };
                assert!(error.ends_with(&span), "{error}");
                continue;
            }
            run(&mut session, &command);
            let project = session.project();
            let new = project.tracks[0].devices[position - 1];
            assert_eq!(new.kind(), DeviceKind::Eq);
            let home = aoto_core::rack_with(&project.tracks[0].racks, new.id);
            let home = home.expect("in a rack").1.id;
            let ChainPlace::Within { rack, chain } = at.parse().expect("a chain") else {
                panic!("a chain")
            };
            let asked = project.room_in_rack(HOST, rack, chain).expect("there");
            assert_eq!(home, asked.chain, "{at} {position}");
        }
    }
    // 端では、書かなければ外、書けば中。
    for (position, chain, inside) in [
        (3, None, false),
        (3, Some("none"), false),
        (3, Some("1.1"), true),
    ] {
        let mut session = session.clone();
        run(&mut session, &insert(position, DeviceKind::Eq, chain));
        let own = &session.project().tracks[0];
        assert_eq!(
            aoto_core::rack_with(&own.racks, own.devices[2].id).is_some(),
            inside
        );
    }
}

#[test]
fn a_device_goes_in_across_and_out_and_stays_the_same_device() {
    let mut session = stage();
    let ids = |session: &Session| {
        let own = session.project().tracks[0].devices.iter();
        own.map(|own| own.id).collect::<Vec<_>>()
    };
    let start = ids(&session);
    let depth = session.undo_depth();
    let before = session.project().clone();
    // 外から空のチェーンへ、並びはそのままチェーンだけ替える、別のラックへ、外へ。
    run(&mut session, &shift(2, 4, Some("1.2")));
    assert_eq!(
        lanes(session.project()),
        [vec![vec![2, 3], vec![4], vec![5]], vec![vec![7]]]
    );
    assert_eq!(ids(&session)[3], start[1]);
    let order = ids(&session);
    run(&mut session, &shift(4, 4, Some("1.3")));
    assert_eq!(
        lanes(session.project()),
        [vec![vec![2, 3], vec![], vec![4, 5]], vec![vec![7]]]
    );
    assert_eq!(ids(&session), order);
    run(&mut session, &shift(4, 7, Some("2.1")));
    assert_eq!(
        lanes(session.project()),
        [vec![vec![2, 3], vec![], vec![4]], vec![vec![6, 7]]]
    );
    run(&mut session, &shift(7, 7, Some("none")));
    assert_eq!(
        lanes(session.project()),
        [vec![vec![2, 3], vec![], vec![4]], vec![vec![6]]]
    );
    assert_eq!(ids(&session)[6], start[1]);
    // 1 手が 1 段。
    assert_eq!(session.undo_depth(), depth + 4);
    for _ in 0..4 {
        run(&mut session, &Command::Undo);
    }
    assert_eq!(*session.project(), before);
}

/// 外へ出すのも、ラックのあいだには置けない: 自分のいたラックでも、ほかのラックでも。すぐ前とすぐ後ろには置ける。
#[test]
fn a_device_never_goes_out_into_the_middle_of_a_rack() {
    let start = stage();
    for (position, allowed) in [(2, true), (3, true), (4, false), (5, true), (6, true)] {
        let mut session = start.clone();
        let command = shift(3, position, Some("none"));
        if allowed {
            run(&mut session, &command);
            let own = &session.project().tracks[0];
            let moved = own.devices[position - 1].id;
            assert_eq!(moved, start.project().tracks[0].devices[2].id);
            assert!(aoto_core::rack_with(&own.racks, moved).is_none());
        } else {
            let error = refused(&mut session, &command);
            assert!(
                error.contains("inside rack") && error.contains("--chain"),
                "{error}"
            );
        }
    }
}

/// ラックにただ 1 つのデバイスは、同じラックの別のチェーンへは移れるが、ラックからは出せない。
#[test]
fn the_last_device_changes_its_chain_but_does_not_leave_the_rack() {
    let mut session = stage();
    let add = Command::RackChainAdd {
        track: HOST,
        rack: 2.into(),
        name: None,
    };
    run(&mut session, &add);
    for (chain, position) in [("none", 7), ("none", 2), ("1.1", 3)] {
        let error = refused(&mut session, &shift(7, position, Some(chain)));
        assert!(error.contains("the only one of rack"), "{error}");
        assert!(
            error.contains("rack-ungroup") && error.contains("rack-remove"),
            "{error}"
        );
    }
    let error = refused(&mut session, &shift(7, 8, Some("2.2")));
    assert!(error.ends_with("use position 7"), "{error}");
    run(&mut session, &shift(7, 7, Some("2.2")));
    assert_eq!(lanes(session.project())[1], [vec![], vec![7]]);
}

#[test]
fn what_cannot_be_in_a_rack_does_not_get_in() {
    let mut session = stage();
    run(
        &mut session,
        &Command::TrackAdd {
            name: "B".to_owned(),
        },
    );
    run(&mut session, &insert(2, DeviceKind::Compressor, None));
    let key = |source: Option<usize>| Command::DeviceSetKey {
        track: HOST,
        device: 2.into(),
        source: source.map(Into::into),
    };
    run(&mut session, &key(Some(2)));
    let error = refused(&mut session, &shift(2, 4, Some("1.1")));
    assert!(error.contains("device-set-key"), "{error}");
    run(&mut session, &key(None));
    run(&mut session, &shift(2, 4, Some("1.1")));
    refused(&mut session, &insert(4, DeviceKind::Chord, Some("1.1")));
    refused(
        &mut session,
        &insert(4, DeviceKind::Instrument, Some("1.1")),
    );
    refused(&mut session, &shift(1, 4, Some("1.1")));
    for at in ["3.1", "1.4", "0.1", "1.0"] {
        let error = refused(&mut session, &insert(4, DeviceKind::Eq, Some(at)));
        assert!(error.contains("has no"), "{at}: {error}");
    }
}

/// デバイスを指していた LFO の先は、ラックを出入りしても残る。
#[test]
fn what_pointed_at_a_device_follows_it_through_the_racks() {
    let mut session = stage();
    let lfo = Command::LfoAdd {
        track: 1.into(),
        shape: LfoShape::Sine,
        rate: LfoRate::Beats(4.0),
    };
    run(&mut session, &lfo);
    let target = "device_param/2/gain_db".parse().expect("a target");
    run(
        &mut session,
        &Command::LfoSetDepth {
            track: 1.into(),
            lfo: 1.into(),
            target,
            depth: 0.5,
        },
    );
    let own = |session: &Session| session.project().tracks[0].lfos.clone();
    let before = own(&session);
    for command in [
        shift(2, 3, Some("1.1")),
        shift(3, 4, Some("1.2")),
        shift(4, 2, Some("none")),
    ] {
        run(&mut session, &command);
        assert_eq!(own(&session), before, "{command:?}");
    }
}

/// いまの画面のドラッグと矢印は、行き先のチェーンを書かずに送る (apps/desktop/src/logic/devices.ts)。どのデバイスをどこへ動かしても、
/// ラックの中のものは自分のチェーンに残り、外のものは外に残る。断られたら、何も変わらない。
#[test]
fn a_move_that_names_no_chain_never_crosses_the_edge_of_a_rack() {
    let start = stage();
    let homes = |project: &Project| -> Vec<_> {
        let own = &project.tracks[0];
        let home = |id| aoto_core::rack_with(&own.racks, id).map(|(_, chain)| chain.id);
        let mut homes: Vec<_> = own
            .devices
            .iter()
            .map(|own| (own.id, home(own.id)))
            .collect();
        homes.sort();
        homes
    };
    let shape = |project: &Project| -> Vec<_> {
        let racks = project.tracks[0].racks.iter();
        racks.map(|own| (own.id, own.devices().count())).collect()
    };
    let (mut done, mut within) = (0, 0);
    for device in 1..=8 {
        for position in 0..=9 {
            let mut session = start.clone();
            let command = shift(device, position, None);
            if session.dispatch(&command).is_err() {
                assert_eq!(session, start, "{command:?}");
                continue;
            }
            done += 1;
            assert_eq!(
                homes(session.project()),
                homes(start.project()),
                "{command:?}"
            );
            assert_eq!(
                shape(session.project()),
                shape(start.project()),
                "{command:?}"
            );
            let own = start.project().tracks[0].devices[device - 1].id;
            if aoto_core::rack_with(racks(&start), own).is_some() {
                within += 1;
                // 中で動いたなら、ラックの外の並びは変わらない。
                let outside = |session: &Session| -> Vec<_> {
                    let own = session.project().tracks[0].devices.iter().enumerate();
                    own.filter(|(_, own)| aoto_core::rack_with(racks(&start), own.id).is_none())
                        .map(|(at, own)| (at, own.id))
                        .collect()
                };
                assert_eq!(outside(&session), outside(&start), "{command:?}");
            }
        }
    }
    assert!(done > 15 && within == 6, "{done} {within}");
}

fn racks(session: &Session) -> &[aoto_core::Rack] {
    &session.project().tracks[0].racks
}

/// 「書かない」「外へ」「このチェーンへ」は、JSON を往復しても 3 つのまま。`null` は、どれとも読まずに断る。
#[test]
fn no_chain_none_and_a_chain_stay_three_things_in_json() {
    let bare = [
        r#"{"type":"device_insert","track":1,"position":3,"kind":"eq"}"#,
        r#"{"type":"device_move","track":1,"device":3,"position":4}"#,
    ];
    let places = [
        ("", None),
        (r#","chain":"none""#, Some("none")),
        (r#","chain":{"rack":1,"chain":2}"#, Some("1.2")),
        (
            r#","chain":{"rack":{"id":30},"chain":{"id":31}}"#,
            Some("id:30.id:31"),
        ),
    ];
    for bare in bare {
        let open = bare.strip_suffix('}').expect("an object");
        for (field, wanted) in places {
            let json = format!("{open}{field}}}");
            let command: Command = serde_json::from_str(&json).expect("a command");
            let (Command::DeviceInsert { chain, .. } | Command::DeviceMove { chain, .. }) =
                &command
            else {
                panic!("{command:?}")
            };
            assert_eq!(chain.map(|own| own.to_string()).as_deref(), wanted);
            assert_eq!(serde_json::to_string(&command).expect("json"), json);
            let read = wanted.map(|own| own.parse::<ChainPlace>().expect("a chain"));
            assert_eq!(*chain, read);
        }
        for wrong in [
            "null",
            "\"out\"",
            "{\"rack\":1}",
            "{}",
            "3",
            "{\"rack\":1,\"chain\":2,\"x\":1}",
        ] {
            let json = format!("{open},\"chain\":{wrong}}}");
            let read = serde_json::from_str::<Command>(&json);
            assert!(read.is_err(), "{json}: {read:?}");
        }
    }
    for wrong in ["", "1", "1.", ".1", "1.2.3", "None", "id:1", "a.b"] {
        assert!(wrong.parse::<ChainPlace>().is_err(), "{wrong}");
    }
}
