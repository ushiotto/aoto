//! ラックまるごとを、チェーンの中で動かす (`rack-move`)。

#![cfg(test)]

use std::cell::Cell;

use aoto_core::strategies::{rack_turn, RackSeed};
use aoto_core::{
    Command, Device, DeviceId, DeviceKind, Host, HostRef, Project, Rack, Session, TrackRef,
};
use proptest::prelude::*;
use proptest::test_runner::TestRunner;

const TRACK: HostRef = Host::Track(TrackRef::Position(1));

fn insert(track: HostRef, position: usize) -> Command {
    Command::DeviceInsert {
        track,
        position,
        kind: DeviceKind::Gain,
        chain: None,
    }
}

/// トラック 1: 音源 (1) と、ゲイン 9 つ (2 から 10)。ラックは 3 つ: 3 から 5 (2 つと空と 1 つ)、7 と 8、9。
/// マスター: ゲイン 4 つ、2 と 3 がラック。
fn stage() -> Session {
    let mut session = Session::default();
    let name = "A".to_owned();
    session
        .dispatch(&Command::TrackAdd { name })
        .expect("a track");
    for _ in 0..4 {
        let device = 2.into();
        let gone = Command::DeviceRemove {
            track: TRACK,
            device,
        };
        session.dispatch(&gone).expect("remove");
    }
    for _ in 0..9 {
        session.dispatch(&insert(TRACK, 2)).expect("insert");
    }
    for (first, chains) in [(1, &[2, 0, 1][..]), (5, &[2]), (7, &[1])] {
        let rack = RackSeed::of(0, first, chains);
        rack.place(&mut session).expect("a rack");
    }
    let master = Host::Master;
    for _ in 0..4 {
        session.dispatch(&insert(master, 1)).expect("insert");
    }
    let (first, last) = (2.into(), 3.into());
    let group = Command::RackGroup {
        track: master,
        first,
        last,
    };
    session.dispatch(&group).expect("a rack");
    session
}

/// 保存する形から、通った依頼を数えるだけの `revision` を除いたもの。履歴は入る。
fn saved(session: &Session) -> String {
    let mut whole = serde_json::to_value(session).expect("json");
    let own = whole.as_object_mut().expect("an object");
    own.remove("revision").expect("a revision");
    whole.to_string()
}

/// `host` は、番号で指したトラックか、マスター。
fn chain_of(project: &Project, host: HostRef) -> (Vec<Device>, Vec<Rack>) {
    if let Host::Track(TrackRef::Position(track)) = host {
        let own = &project.tracks[track - 1];
        (own.devices.clone(), own.racks.clone())
    } else {
        (project.master.devices.clone(), project.master.racks.clone())
    }
}

/// `project` の、`host` のチェーンだけを替えたもの。
fn with_chain(
    project: &Project,
    host: HostRef,
    (devices, racks): (Vec<Device>, Vec<Rack>),
) -> Project {
    let mut project = project.clone();
    if let Host::Track(TrackRef::Position(track)) = host {
        let own = &mut project.tracks[track - 1];
        (own.devices, own.racks) = (devices, racks);
    } else {
        (project.master.devices, project.master.racks) = (devices, racks);
    }
    project
}

/// 手で書いたモデル: 中のデバイスを抜いて、`position` にまとめて入れ、ラックを前からの順に並べる。
fn model(
    (devices, racks): &(Vec<Device>, Vec<Rack>),
    rack: usize,
    position: usize,
) -> (Vec<Device>, Vec<Rack>) {
    let inside: Vec<DeviceId> = racks[rack - 1].devices().collect();
    let (block, mut after): (Vec<Device>, Vec<Device>) =
        devices.iter().partition(|own| inside.contains(&own.id));
    let tail = after.split_off(position - 1);
    after.extend(block);
    after.extend(tail);
    let mut order = Vec::new();
    for device in &after {
        let own = racks
            .iter()
            .find(|own| own.devices().next() == Some(device.id));
        order.extend(own.cloned());
    }
    (after, order)
}

/// どんなプロジェクトの、どのラックも、どの位置へでも: 受け付けるのは、ラックがなければエフェクトをラックの外に挿せるところ。動くのはラックだけで、
/// ID は変わらず、Undo 1 回で戻る。いまのところへなら、段は増えない。
#[test]
fn a_rack_goes_where_an_effect_could_and_nothing_else_changes() {
    // 動いた、同じところ、断られた、ほかのラックを越えた、マスター、マクロのあるラック。
    let met = Cell::new([0_usize; 6]);
    let mut runner = TestRunner::new(aoto_cases::usual(150));
    let turns = prop::collection::vec(rack_turn(), 0..25);
    let done = runner.run(&turns, |turns| {
        let mut session = stage();
        for turn in &turns {
            let _ = turn.take(&mut session);
        }
        let project = session.project().clone();
        let tracks = (1..=project.tracks.len()).map(HostRef::from);
        for host in tracks.chain([Host::Master]) {
            let own = chain_of(&project, host);
            for (rack, position) in
                (1..=own.1.len()).flat_map(|rack| (0..=own.0.len() + 2).map(move |to| (rack, to)))
            {
                let mut without = session.clone();
                let gone = Command::RackRemove {
                    track: host,
                    rack: rack.into(),
                };
                without.dispatch(&gone).expect("remove");
                let fits = without.dispatch(&insert(host, position)).is_ok();
                let mut now = session.clone();
                let command = Command::RackMove {
                    track: host,
                    rack: rack.into(),
                    position,
                };
                let went = now.dispatch(&command);
                prop_assert_eq!(went.is_ok(), fits, "{:?}: {:?}", command, went);
                let mut met_now = met.get();
                if went.is_err() {
                    prop_assert_eq!(&now, &session);
                    met_now[2] += 1;
                } else {
                    let after = model(&own, rack, position);
                    prop_assert_eq!(now.project(), &with_chain(&project, host, after.clone()));
                    now.validate_history().expect("history");
                    let same = after == own;
                    met_now[usize::from(same)] += 1;
                    let ids = |racks: &[Rack]| racks.iter().map(|own| own.id).collect::<Vec<_>>();
                    met_now[3] += usize::from(ids(&after.1) != ids(&own.1));
                    met_now[4] += usize::from(host == Host::Master);
                    met_now[5] += usize::from(!own.1[rack - 1].macros.is_empty());
                    if same {
                        prop_assert_eq!(saved(&now), saved(&session));
                    } else {
                        let done = saved(&now);
                        now.dispatch(&Command::Undo).expect("undo");
                        prop_assert_eq!(now.project(), &project);
                        now.dispatch(&Command::Redo).expect("redo");
                        prop_assert_eq!(saved(&now), done);
                    }
                }
                met.set(met_now);
            }
        }
        Ok(())
    });
    done.unwrap_or_else(|error| panic!("{error}"));
    let names = [
        "moved",
        "same",
        "refused",
        "past a rack",
        "master",
        "macros",
    ];
    aoto_cases::met(
        names
            .into_iter()
            .zip(met.get())
            .map(|(name, met)| (name, met, 11)),
    );
}

/// 隣のデバイス 1 つを越えるのは、そのデバイスがラックを越えるのと、同じこと (`device-move`)。鳴らしながらでも、同じ音になる。
#[test]
fn a_rack_passing_a_device_is_the_device_passing_the_rack() {
    let session = stage();
    // ラック 1 は 3 から 5。前の 2 と、うしろの 6。
    for (position, device, to) in [(2, 2, 5), (4, 6, 3)] {
        let (mut racks, mut devices) = (session.clone(), session.clone());
        let rack = 1.into();
        let whole = Command::RackMove {
            track: TRACK,
            rack,
            position,
        };
        racks.dispatch(&whole).expect("the rack");
        let one = Command::DeviceMove {
            track: TRACK,
            device: device.into(),
            position: to,
            chain: None,
        };
        devices.dispatch(&one).expect("the device");
        assert_eq!(racks.project(), devices.project());
        assert_ne!(racks.project(), session.project());
    }
}

/// 断るときは、置ける位置を言う。言われた位置には、置ける。
#[test]
fn a_refusal_says_where_the_rack_could_go() {
    let mut session = stage();
    let mut told = |position: usize| {
        let command = Command::RackMove {
            track: TRACK,
            rack: 1.into(),
            position,
        };
        session.dispatch(&command).expect_err("refused").to_string()
    };
    // ラック 1 を抜くと、ラック 2 は 4 と 5。
    let inside = told(5);
    assert!(inside.contains("use position 4 or 6"), "{inside}");
    assert!(!inside.contains("--chain"), "{inside}");
    for position in [0, 1, 9, usize::MAX] {
        let edge = told(position);
        assert!(edge.contains("position 2 to 8"), "{edge}");
    }
    for position in [2, 4, 6, 8] {
        let command = Command::RackMove {
            track: TRACK,
            rack: 1.into(),
            position,
        };
        stage().dispatch(&command).expect("allowed");
    }
}

/// 履歴に残る大きさ: 場所だけが変わるなら、動いたデバイスの番号だけで、ラックの表は写さない。
#[test]
fn a_move_costs_the_history_a_few_numbers_per_device() {
    let mut session = Session::default();
    let name = "A".to_owned();
    session
        .dispatch(&Command::TrackAdd { name })
        .expect("a track");
    while session.dispatch(&insert(TRACK, 2)).is_ok() {}
    let many = session.project().tracks[0].devices.len();
    let widest = [4, 4, 4, 2];
    RackSeed::of(0, 0, &widest)
        .place(&mut session)
        .expect("a rack");
    let size = |session: &Session| saved(session).len();
    let before = size(&session);
    let command = Command::RackMove {
        track: TRACK,
        rack: 1.into(),
        position: 3,
    };
    session.dispatch(&command).expect("move");
    let cost = size(&session) - before;
    println!(
        "{many} devices, a rack of {}: {cost} bytes of JSON",
        widest.iter().sum::<usize>()
    );
    let text = serde_json::to_string(&session).expect("json");
    // 最後の段の、最後のラックの表 (`racks`) は、はじめの移動より前にある。
    let table = text.rfind("\"type\":\"racks\"").expect("the rack was made");
    let moved = text.find("\"type\":\"device_moved\"").expect("a move");
    assert!(table < moved, "{table} {moved}");
    assert!(cost < 100 * widest.iter().sum::<usize>(), "{cost}");
}
