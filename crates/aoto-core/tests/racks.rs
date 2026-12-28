//! ラック (#40): 今のデバイスのコマンドが表を守ること、取り消し、履歴の大きさ。
//!
//! ラックのコマンドそのものは、`tests/rack_commands.rs`。ここでは [`RackSeed`] が、コマンドだけでは作れない形 (デバイスのある 2 本めの
//! チェーン) も、Undo できる 1 段として置く。

#![cfg(test)]

use aoto_core::strategies::{chain_edit, rack_turn, RackSeed, RackTurn};
use aoto_core::{
    check_racks, rack_with, Command, CommandError, DeviceId, DeviceKind, Host, HostRef, Project,
    Rack, RackError, RoutingError, Session,
};
use proptest::prelude::*;

const TRACK: usize = 1;

fn insert(track: HostRef, position: usize, kind: DeviceKind) -> Command {
    Command::DeviceInsert {
        track,
        position,
        kind,
        chain: None,
    }
}

fn remove(position: usize) -> Command {
    Command::DeviceRemove {
        track: TRACK.into(),
        device: position.into(),
    }
}

fn shift(from: usize, to: usize) -> Command {
    Command::DeviceMove {
        track: TRACK.into(),
        device: from.into(),
        position: to,
        chain: None,
    }
}

/// トラック 1: 音源と、エフェクト 7 つ (2 から 8。8 はコンプレッサー)。トラック 2。
fn stage() -> Session {
    let mut session = Session::default();
    for name in ["A", "B"] {
        let name = name.to_owned();
        session
            .dispatch(&Command::TrackAdd { name })
            .expect("track");
    }
    for (position, kind) in [
        (6, DeviceKind::Eq),
        (7, DeviceKind::Reverb),
        (8, DeviceKind::Compressor),
    ] {
        let command = insert(TRACK.into(), position, kind);
        session.dispatch(&command).expect("insert");
    }
    session
}

/// [`stage`] の 3 から 6 が、1 つのラック: チェーン 1 が 3 と 4、2 が空、3 が 5 と 6。
fn racked() -> Session {
    let mut session = stage();
    let seed = RackSeed::of(0, 1, &[2, 0, 2]);
    seed.place(&mut session).expect("rack");
    session
}

/// [`racked`] と同じラックと、7 と 8 (コンプレッサー) のラック。どちらにもマクロがある。
fn crowded() -> Session {
    let mut session = stage();
    for (first, devices) in [(1, &[2, 0, 2][..]), (5, &[1, 1])] {
        let seed = RackSeed::of(0, first, devices).turned(&[3, 2, 0]);
        seed.place(&mut session).expect("rack");
    }
    session
}

fn devices(session: &Session) -> Vec<DeviceId> {
    let own = session.project().tracks[0].devices.iter();
    own.map(|own| own.id).collect()
}

fn racks(session: &Session) -> &[Rack] {
    &session.project().tracks[0].racks
}

/// ラックのチェーンごとの、中のデバイスの番号 (1 始まり)。
fn lanes(session: &Session) -> Vec<Vec<Vec<usize>>> {
    let order = devices(session);
    let place = |id: &DeviceId| order.iter().position(|own| own == id).expect("there") + 1;
    let chains = |rack: &Rack| {
        let chains = rack.chains.iter();
        chains
            .map(|own| own.devices.iter().map(place).collect())
            .collect()
    };
    racks(session).iter().map(chains).collect()
}

fn json(session: &Session) -> String {
    serde_json::to_string(session.project()).expect("json")
}

fn assert_racks_fit(project: &Project) {
    for ((_, devices), (host, racks)) in project.chains().zip(project.racks()) {
        assert_eq!(check_racks(devices, racks), Ok(()), "{host:?}");
    }
    project.validate().expect("valid");
}

/// `command` を断り、何も変えない。
fn refused(session: &mut Session, command: &Command) -> CommandError {
    let before = serde_json::to_string(&*session).expect("json");
    let error = session.dispatch(command).expect_err("refused");
    let after = serde_json::to_string(&*session).expect("json");
    assert_eq!(before, after, "{command:?}");
    error
}

#[test]
fn a_project_without_racks_does_not_mention_them() {
    let mut session = stage();
    assert!(!json(&session).contains("\"racks\""));
    RackSeed::of(0, 0, &[1]).place(&mut session).expect("rack");
    assert!(json(&session).contains("\"racks\""));
}

#[test]
fn a_removed_device_leaves_its_chain_and_the_last_one_takes_the_rack_along() {
    let mut session = racked();
    let states: Vec<String> = [3, 3, 4, 3]
        .into_iter()
        .zip([
            vec![vec![vec![3], vec![], vec![4, 5]]],
            vec![vec![vec![], vec![], vec![3, 4]]],
            vec![vec![vec![], vec![], vec![3]]],
            vec![],
        ])
        .map(|(position, expected)| {
            let before = json(&session);
            session.dispatch(&remove(position)).expect("remove");
            assert_eq!(lanes(&session), expected);
            before
        })
        .collect();
    let last = json(&session);
    // 1 回の Undo で、デバイスもラックも、ID ごと戻る。
    for before in states.iter().rev() {
        session.dispatch(&Command::Undo).expect("undo");
        assert_eq!(json(&session), *before);
    }
    for _ in &states {
        session.dispatch(&Command::Redo).expect("redo");
    }
    assert_eq!(json(&session), last);
}

#[test]
fn a_device_goes_next_to_a_rack_but_not_into_it() {
    let mut session = racked();
    let rack = racks(&session)[0].id;
    for position in 4..=6 {
        let command = insert(TRACK.into(), position, DeviceKind::Gain);
        let error = refused(&mut session, &command);
        let inside = RackError::Inside {
            rack,
            position,
            before: 3,
            after: 7,
        };
        assert_eq!(error, CommandError::Rack(inside));
    }
    // 断る文が言う 2 つの位置には、挿せる。
    for (position, expected) in [
        (7, vec![vec![vec![3, 4], vec![], vec![5, 6]]]),
        (3, vec![vec![vec![4, 5], vec![], vec![6, 7]]]),
    ] {
        let command = insert(TRACK.into(), position, DeviceKind::Gain);
        session.dispatch(&command).expect("insert");
        assert_eq!(lanes(&session), expected);
    }
}

#[test]
fn between_two_racks_there_is_an_outside() {
    let mut session = stage();
    for seed in [RackSeed::of(0, 0, &[1, 1]), RackSeed::of(0, 2, &[1, 1])] {
        seed.place(&mut session).expect("rack");
    }
    let command = insert(TRACK.into(), 4, DeviceKind::Gain);
    session.dispatch(&command).expect("insert");
    let expected = vec![vec![vec![2], vec![3]], vec![vec![5], vec![6]]];
    assert_eq!(lanes(&session), expected);
}

#[test]
fn a_device_moves_around_a_rack_or_within_its_chain_only() {
    let mut session = racked();
    let rack = racks(&session)[0].id;
    let device = devices(&session)[2];
    for to in [2, 5, 6, 7] {
        let error = refused(&mut session, &shift(3, to));
        let leaves = RackError::Leaves {
            rack,
            device,
            first: 3,
            last: 4,
        };
        assert_eq!(error, CommandError::Rack(leaves));
    }
    // チェーンの中なら、表の順も一緒に変わる。
    let before = json(&session);
    session.dispatch(&shift(3, 4)).expect("move");
    assert_eq!(lanes(&session), [[vec![3, 4], vec![], vec![5, 6]]]);
    assert_eq!(devices(&session)[3], device);
    session.dispatch(&Command::Undo).expect("undo");
    assert_eq!(json(&session), before);

    // 外から: 2 を抜いた並びでは、ラックは 2 から 5。3 から 5 は、その中。
    for to in 3..=5 {
        let error = refused(&mut session, &shift(2, to));
        let inside = RackError::Inside {
            rack,
            position: to,
            before: 2,
            after: 6,
        };
        assert_eq!(error, CommandError::Rack(inside));
    }
    session.dispatch(&shift(2, 6)).expect("past the rack");
    assert_eq!(lanes(&session), [[vec![2, 3], vec![], vec![4, 5]]]);
}

#[test]
fn a_compressor_in_a_rack_gets_no_key_and_the_window_is_told() {
    let mut session = stage();
    RackSeed::of(0, 5, &[2]).place(&mut session).expect("rack");
    let key = |source: Option<usize>| Command::DeviceSetKey {
        track: TRACK.into(),
        device: 8.into(),
        source: source.map(Into::into),
    };
    let keyed = RackError::Keyed {
        rack: racks(&session)[0].id,
        device: devices(&session)[7],
    };
    let error = refused(&mut session, &key(Some(2)));
    assert_eq!(error, CommandError::Routing(RoutingError::Rack(keyed)));
    let refused = session.project().refused_keys();
    assert_eq!(refused.len(), 1);
    let sources = &refused[0].sources;
    assert_eq!(sources.len(), 1, "どのトラックも、同じ理由");
    assert_eq!(sources[0].to.len(), 2);
    assert_eq!(sources[0].reason, keyed.to_string());
    session.dispatch(&key(None)).expect("no key is fine");

    // 鍵のあるコンプレッサーは、ラックに入らない。
    let mut session = stage();
    session.dispatch(&key(Some(2))).expect("key");
    let seed = RackSeed::of(0, 5, &[2]);
    assert!(seed.place(&mut session).is_err());
    assert_eq!(racks(&session), []);
}

#[test]
fn the_master_and_a_removed_track_keep_their_racks_through_undo() {
    let mut session = racked();
    for position in 1..=3 {
        let command = insert(Host::Master, position, DeviceKind::Gain);
        session.dispatch(&command).expect("insert");
    }
    // 2 で割り切れない余り: トラックは 2 本なので、3 番めの持ち主がマスター。
    RackSeed::of(2, 0, &[1, 2])
        .place(&mut session)
        .expect("rack");
    assert_eq!(session.project().master.racks.len(), 1);
    let before = json(&session);
    for command in [
        Command::TrackRemove {
            track: TRACK.into(),
        },
        Command::DeviceRemove {
            track: Host::Master,
            device: 1.into(),
        },
    ] {
        session.dispatch(&command).expect("remove");
        assert_racks_fit(session.project());
    }
    assert_eq!(session.project().master.racks[0].devices().count(), 2);
    for _ in 0..2 {
        session.dispatch(&Command::Undo).expect("undo");
    }
    assert_eq!(json(&session), before);
}

/// まとめて実行した段は、表を持ち主ごとに 1 つだけ覚える。コマンドの数だけ表が並ぶと、段がファイルに入らないほど大きくなる。
#[test]
fn a_batch_keeps_one_table_and_none_if_it_ends_where_it_began() {
    let named = || {
        let mut session = stage();
        let seed = RackSeed::of(0, 0, &[2, 2, 2, 1]).named(&"n".repeat(255));
        seed.place(&mut session).expect("rack");
        session
    };
    let tables = |session: &Session| {
        let history = serde_json::to_value(session).expect("json")["history"].clone();
        let step = history["undo"].as_array().expect("undo").last().cloned();
        let changes = step.expect("a step")["changes"].clone();
        let changes = changes.as_array().expect("changes").clone();
        let own = changes.iter().filter(|own| own["type"] == "racks");
        own.count()
    };

    // 往復 500 回: 並びは戻り、表は残らない。
    let mut session = named();
    let before = json(&session);
    let there_and_back = vec![shift(2, 3); 1000];
    let size = session.history_bytes();
    session
        .transact(&there_and_back, None, None)
        .expect("batch");
    assert_eq!(json(&session), before);
    assert_eq!(tables(&session), 0);
    let grown = session.history_bytes() - size;
    assert!(grown < 100, "{grown}");
    session.dispatch(&Command::Undo).expect("undo");
    assert_eq!(json(&session), before);

    // 1 回多ければ、表は 1 つ。
    let mut session = named();
    let size = session.history_bytes();
    let odd = [there_and_back, vec![shift(2, 3)]].concat();
    session.transact(&odd, None, None).expect("batch");
    assert_eq!(tables(&session), 1);
    assert_racks_fit(session.project());
    let one = session.history_bytes() - size;
    assert!(one - grown < 8 * 1024, "{one} - {grown}");
    let after = json(&session);
    session.dispatch(&Command::Undo).expect("undo");
    assert_eq!(json(&session), before);
    session.dispatch(&Command::Redo).expect("redo");
    assert_eq!(json(&session), after);

    // 抜いてからトラックごと消しても、戻る。はじめの表は、消えるトラックが持っている。
    let mut session = named();
    let track = Command::TrackRemove {
        track: TRACK.into(),
    };
    let batch = [remove(2), remove(2), track];
    session.transact(&batch, None, None).expect("batch");
    assert_eq!(tables(&session), 0);
    session.dispatch(&Command::Undo).expect("undo");
    assert_eq!(json(&session), before);
}

/// `turns` をすべて試す。通っても断られても、表は並びに合っていて、断られたものは何も変えない。履歴も、そのたびに検査を通る。
fn walk(session: &mut Session, turns: &[RackTurn]) {
    for turn in turns {
        let before = serde_json::to_string(&*session).expect("json");
        let done = turn.take(session);
        if let Err(error) = done {
            // 検査が、当て終えてから見つけるのは、ファイルの履歴だけ。コマンドは、前もって理由を言って断る。
            let broken = matches!(error, CommandError::BrokenHistory(_));
            assert!(
                !broken || matches!(turn, RackTurn::Rack(_)),
                "{turn:?}: {error}"
            );
            let after = serde_json::to_string(&*session).expect("json");
            assert_eq!(before, after, "{turn:?}");
        }
        assert_racks_fit(session.project());
    }
}

/// ラックとチェーンの ID も、プロジェクトの中で 1 つだけのもの: 履歴がなくても、プロジェクトの検査が見る。
#[test]
fn the_id_of_a_rack_or_a_chain_is_nobody_elses() {
    let session = crowded();
    let whole = serde_json::to_value(session.project()).expect("json");
    let taken = whole["tracks"][0]["devices"][0]["id"].clone();
    for own in ["/tracks/0/racks/0/id", "/tracks/0/racks/1/chains/0/id"] {
        let mut project = whole.clone();
        *project.pointer_mut(own).expect("an id") = taken.clone();
        let project: Project = serde_json::from_value(project).expect("a project");
        let error = project.validate().expect_err(own);
        assert!(error.to_string().contains("more than once"), "{error}");
    }
}

/// 手の列が、ラックのあるところを本当に通っていること。
#[test]
fn the_walks_meet_racks() {
    use proptest::strategy::ValueTree;
    let mut runner = proptest::test_runner::TestRunner::deterministic();
    let turns = prop::collection::vec(rack_turn(), 40);
    let (mut held, mut most, mut inside, mut leaves, mut keyed, mut gone) = (0, 0, 0, 0, 0, 0);
    for _ in 0..600 {
        let turns = turns.new_tree(&mut runner).expect("turns").current();
        let mut session = crowded();
        for turn in &turns {
            let count = |session: &Session| {
                let racks = session.project().racks();
                racks.map(|(_, own)| own.len()).sum::<usize>()
            };
            let before = count(&session);
            if let RackTurn::Edit(command) = turn {
                match session.dispatch(command) {
                    Err(CommandError::Rack(RackError::Inside { .. })) => inside += 1,
                    Err(CommandError::Rack(RackError::Leaves { .. })) => leaves += 1,
                    Err(CommandError::Routing(RoutingError::Rack(_))) => keyed += 1,
                    Ok(()) if matches!(command, Command::DeviceRemove { .. }) => {
                        gone += usize::from(count(&session) < before);
                    }
                    _ => {}
                }
            } else {
                walk(&mut session, std::slice::from_ref(turn));
            }
            held += usize::from(before > 0);
            most = most.max(before);
        }
    }
    assert!(held > 15_000 && most >= 4, "{held} {most}");
    let seen = [inside, leaves, keyed, gone];
    assert!(seen.iter().all(|own| *own >= 5), "{seen:?}");
}

proptest! {
    /// ラックのあるプロジェクトに何をしても、表は並びに合い、断られたものは何も変えず、履歴は検査を通る。
    #[test]
    fn every_command_leaves_the_racks_fitting(turns in prop::collection::vec(rack_turn(), 1..40)) {
        let mut session = crowded();
        walk(&mut session, &turns);
        session.validate_history().expect("history");
    }

    /// 端まで取り消して、端までやり直すと、同じ状態を 1 バイトも違わずに通る。
    #[test]
    fn undo_and_redo_walk_the_same_bytes(turns in prop::collection::vec(rack_turn(), 1..40)) {
        let mut session = crowded();
        walk(&mut session, &turns);
        while session.dispatch(&Command::Redo).is_ok() {}
        let mut states = vec![json(&session)];
        while session.dispatch(&Command::Undo).is_ok() {
            assert_racks_fit(session.project());
            states.push(json(&session));
        }
        for expected in states.iter().rev().skip(1) {
            session.dispatch(&Command::Redo).expect("redo");
            prop_assert_eq!(&json(&session), expected);
        }
    }

    /// ラックの中のデバイスは、いるチェーンを変えない: 抜けるか、残るか。
    #[test]
    fn no_command_changes_the_chain_of_a_device(commands in prop::collection::vec(chain_edit(), 1..30)) {
        let mut session = crowded();
        for command in &commands {
            let before = session.project().clone();
            let _ = session.dispatch(command);
            let after = session.project();
            for ((_, devices), (_, racks)) in after.chains().zip(after.racks()) {
                for own in devices {
                    let mut was = before.racks().filter_map(|(_, racks)| rack_with(racks, own.id));
                    let was = was.next().map(|(_, chain)| chain.id);
                    prop_assert_eq!(rack_with(racks, own.id).map(|(_, chain)| chain.id), was);
                }
            }
        }
    }
}
