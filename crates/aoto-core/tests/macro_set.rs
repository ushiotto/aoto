//! マクロを回すコマンド (`macro-set`) の約束: 先を 1 つずつ手で回したのと同じで、どう回しても、書いた線と合わせて Undo の 1 段になる。
#![cfg(test)]

use std::collections::BTreeMap;

use aoto_core::strategies::RackSeed;
use aoto_core::{
    Command, DeviceKind, Drawn, EnvelopeTarget, Macro, MacroRef, MacroTarget, MixParam, ParamValue,
    Position, Project, Ref, Session,
};
use proptest::prelude::*;
use proptest::strategy::ValueTree;

fn run(session: &mut Session, command: &Command) {
    let done = session.dispatch(command);
    assert!(done.is_ok(), "{command:?}: {done:?}");
}

/// クリップが 1 つあるトラックの、2 本のチェーンのラック。`targets` の数だけのマクロに、その数の先がある (範囲は、行きと帰りが交互)。
fn stage(targets: &[usize]) -> Session {
    let mut session = Session::default();
    for command in [
        Command::SceneAdd { name: "A".into() },
        Command::TrackAdd { name: "T".into() },
        Command::ClipSet {
            track: 1.into(),
            scene: 1.into(),
            name: "c".into(),
        },
        Command::DeviceInsert {
            track: 1.into(),
            position: 2,
            kind: DeviceKind::Eq,
            chain: None,
        },
    ] {
        run(&mut session, &command);
    }
    let rack = RackSeed::of(0, 0, &[3, 2]).turned(targets);
    let placed = rack.place(&mut session);
    assert!(placed.is_ok(), "{placed:?}");
    session
}

fn macros(project: &Project) -> &[Macro] {
    &project.tracks[0].racks[0].macros
}

fn set(own: &Macro, value: f32) -> Command {
    Command::MacroSet {
        track: 1.into(),
        r#macro: MacroRef::Id { id: own.id },
        value,
    }
}

fn turn(target: &MacroTarget, value: f32) -> Command {
    Command::DeviceSetParam {
        track: 1.into(),
        device: target.device.into(),
        param: target.param,
        value: ParamValue::Number(target.at(value)),
    }
}

/// `beat` を替えれば、いつも違う線になる: 前と同じ線を書いた段は、残らないことがある。
fn line(target: &MacroTarget, beat: usize) -> Command {
    Command::EnvelopeSet {
        track: 1.into(),
        scene: 1.into(),
        target: EnvelopeTarget::DeviceParam {
            device: Ref::Id { id: target.device },
            param: target.param,
        },
        points: vec![format!("{}:{}", beat as f64 / 8.0, target.at(0.5))
            .parse()
            .expect("point")],
    }
}

fn json(project: &Project) -> String {
    serde_json::to_string(project).expect("json")
}

/// 先の、いまの値のビット。
fn sounds(project: &Project, target: &MacroTarget) -> u32 {
    let mut devices = project.tracks[0].devices.iter();
    let device = devices.find(|own| own.id == target.device).expect("device");
    match device.settings.get(target.param) {
        Some(ParamValue::Number(value)) => value.to_bits(),
        own => panic!("{own:?}"),
    }
}

/// マクロの位置を忘れた表。
fn table(project: &Project) -> String {
    let mut racks = project.tracks[0].racks.clone();
    for own in racks.iter_mut().flat_map(|own| &mut own.macros) {
        own.value = 0.0;
    }
    serde_json::to_string(&racks).expect("json")
}

#[derive(Debug, Clone)]
enum Step {
    /// マクロ、位置、合言葉。
    Set(usize, f32, Option<u8>),
    /// 先を直に。
    Direct(usize, usize, f32),
    Pan(f32),
    Gain(f32),
    Rename(u8),
    /// マクロの先の線を、何段か前の位置から。2 つめは、書く先の選び方 (ビット)。
    Draw(usize, u8, usize),
}

fn step() -> impl Strategy<Value = Step> {
    let share = || prop_oneof![4 => 0.0f32..=1.0, 1 => Just(0.0f32), 1 => Just(1.0f32)];
    let mask = prop_oneof![2 => Just(u8::MAX), 1 => any::<u8>()];
    prop_oneof![
        8 => (0usize..3, share(), prop::option::of(0u8..2)).prop_map(|(a, b, c)| Step::Set(a, b, c)),
        2 => (0usize..3, 0usize..8, share()).prop_map(|(a, b, c)| Step::Direct(a, b, c)),
        1 => (-1.0f32..=1.0).prop_map(Step::Pan),
        1 => (-20.0f32..=6.0).prop_map(Step::Gain),
        1 => (0u8..3).prop_map(Step::Rename),
        3 => (0usize..3, mask, 0usize..6).prop_map(|(a, b, c)| Step::Draw(a, b, c)),
    ]
}

fn number(position: Position) -> u64 {
    let json = serde_json::to_value(position).expect("json");
    json.as_u64().expect("a number")
}

/// 線を書く前の `session` を、`since` まで戻したもの。ラックの表が変わった段があれば、その段のあとまで。あったかも返す。
fn start(session: &Session, since: Position) -> (Project, bool) {
    let mut own = session.clone();
    while number(own.position()) > number(since) && own.undo_depth() > 0 {
        let now = own.project().clone();
        run(&mut own, &Command::Undo);
        if table(own.project()) != table(&now) {
            return (now, true);
        }
    }
    (own.project().clone(), false)
}

/// いちばん古い段まで 1 つずつ戻り、1 つずつやり直す。どの段でも、行きと帰りがビットまで同じ。
fn walks_back_and_forth(session: &Session) {
    let mut own = session.clone();
    let mut states = Vec::new();
    while own.undo_depth() > 0 {
        states.push(json(own.project()));
        run(&mut own, &Command::Undo);
        assert_eq!(own.project().validate().map_err(|e| e.to_string()), Ok(()));
    }
    while let Some(state) = states.pop() {
        run(&mut own, &Command::Redo);
        assert_eq!(json(own.project()), state);
    }
    assert_eq!(own.position(), session.position());
}

/// いつも同じ乱数の手で、回し方と、線と、ラックの表の変更が、どう混ざっても。
#[test]
#[expect(clippy::too_many_lines, reason = "1 つの性質を確かめる、続きの手順")]
fn a_turn_is_its_targets_turned_by_hand_and_one_step_with_its_lines() {
    let mut runner = proptest::test_runner::TestRunner::deterministic();
    let walks = (
        prop::collection::vec(0usize..=8, 3),
        prop::collection::vec(step(), 1..25),
    );
    let mut seen: BTreeMap<&str, usize> = BTreeMap::new();
    for round in 0..1_500 {
        let (targets, steps) = walks.new_tree(&mut runner).expect("walk").current();
        let mut session = stage(&targets);
        // 2 回に 1 回は、1 つめのマクロの範囲を 1 点にする: 回すと、位置だけが動く。
        let flat = macros(session.project())[0].clone();
        for target in flat.targets.iter().filter(|_| round % 2 == 0) {
            let map = Command::MacroMap {
                track: 1.into(),
                r#macro: MacroRef::Id { id: flat.id },
                device: Ref::Id { id: target.device },
                param: target.param,
                from: None,
                to: Some(target.from),
            };
            run(&mut session, &map);
        }
        let setup = session.undo_depth();
        let mut positions = vec![session.position()];
        for step in &steps {
            let mut add = |what| *seen.entry(what).or_default() += 1;
            let before = session.project().clone();
            let own = |at: usize| macros(&before)[at % macros(&before).len()].clone();
            match *step {
                Step::Set(at, value, key) => {
                    let own = own(at);
                    let key = key.map(|own| own.to_string());
                    let depth = session.undo_depth();
                    let mut by_hand = session.clone();
                    let done = session.transact(&[set(&own, value)], None, key.as_deref());
                    assert!(done.is_ok(), "{done:?}");
                    add(if json(session.project()) == json(&before) {
                        "nothing changed"
                    } else if session.undo_depth() == depth {
                        "joined the turn before"
                    } else {
                        "a step of its own"
                    });
                    // 手で 1 つずつ回したものと、位置のほかは同じ。
                    for target in &own.targets {
                        run(&mut by_hand, &turn(target, value));
                    }
                    let mut by_hand = by_hand.project().clone();
                    let turned = &mut by_hand.tracks[0].racks[0].macros;
                    let turned = turned.iter_mut().find(|other| other.id == own.id);
                    turned.expect("macro").value = value;
                    assert_eq!(json(session.project()), json(&by_hand));
                    if own.targets.is_empty() {
                        add("no target");
                    } else if own.targets.len() == 8 {
                        add("8 targets");
                    }
                }
                Step::Direct(at, target, value) => {
                    let own = own(at);
                    if let Some(target) = own.targets.get(target) {
                        run(&mut session, &turn(target, value));
                    }
                }
                Step::Pan(value) => run(
                    &mut session,
                    &Command::TrackSetMix {
                        track: 1.into(),
                        param: MixParam::Pan,
                        value,
                    },
                ),
                Step::Gain(gain_db) => run(
                    &mut session,
                    &Command::RackChainSetGain {
                        track: 1.into(),
                        rack: 1.into(),
                        chain: 1.into(),
                        gain_db,
                    },
                ),
                Step::Rename(name) => {
                    // 同じ名前にしても段にならないので、いつも違う名前にする。
                    let name = format!("{name} {}", positions.len());
                    let r#macro = MacroRef::Id { id: own(0).id };
                    let track = 1.into();
                    run(
                        &mut session,
                        &Command::MacroRename {
                            track,
                            r#macro,
                            name,
                        },
                    );
                }
                Step::Draw(at, mask, ago) => {
                    let own = own(at);
                    let drawn = own.targets.iter().enumerate();
                    let drawn: Vec<_> = drawn.filter(|(bit, _)| mask >> bit & 1 == 1).collect();
                    let drawn: Vec<MacroTarget> = drawn.into_iter().map(|own| *own.1).collect();
                    if drawn.is_empty() {
                        continue;
                    }
                    let since = positions[positions.len().saturating_sub(1 + ago)];
                    let (from, stopped) = start(&session, since);
                    let lines = drawn.iter().map(|target| Drawn {
                        command: line(target, positions.len()),
                        since,
                    });
                    let done = session.draw(&lines.collect::<Vec<_>>());
                    assert!(done.is_ok(), "{done:?}");
                    let mut undone = session.clone();
                    run(&mut undone, &Command::Undo);
                    let position = |project: &Project| {
                        let mut all = macros(project).iter();
                        all.find(|other| other.id == own.id).expect("macro").value
                    };
                    // 線を書いた先と、そのマクロの位置は、触る前へ。ほかは、いまのまま。
                    let now = undone.project();
                    assert_eq!(position(now).to_bits(), position(&from).to_bits());
                    for other in macros(&before) {
                        for target in &other.targets {
                            let is_drawn = other.id == own.id && drawn.contains(target);
                            let expected = if is_drawn { &from } else { &before };
                            assert_eq!(sounds(now, target), sounds(expected, target));
                        }
                    }
                    let moved = position(&from).to_bits() != position(&before).to_bits();
                    let still =
                        |target: &MacroTarget| sounds(&from, target) == sounds(&before, target);
                    if moved {
                        add("the macro went back with its lines");
                        if drawn.iter().all(still) {
                            add("only the macro went back");
                        }
                    }
                    if stopped {
                        add("the table changed in between");
                        // 表の段より前にも、このマクロを回していた: 越えていたら、違う位置に戻る。
                        let mut far = session.clone();
                        while number(far.position()) > number(since) && far.undo_depth() > setup {
                            run(&mut far, &Command::Undo);
                        }
                        if position(far.project()).to_bits() != position(&from).to_bits() {
                            add("the macro was turned before the table changed");
                        }
                    }
                    walks_back_and_forth(&session);
                }
            }
            positions.push(session.position());
        }
        walks_back_and_forth(&session);
    }
    println!("{seen:#?}");
    for what in [
        "a step of its own",
        "joined the turn before",
        "nothing changed",
        "no target",
        "8 targets",
        "the macro went back with its lines",
        "only the macro went back",
        "the table changed in between",
        "the macro was turned before the table changed",
    ] {
        assert!(seen.get(what).is_some_and(|own| *own >= 50), "{what}");
    }
}

#[test]
fn a_value_outside_the_macro_changes_nothing() {
    let mut session = stage(&[2]);
    let own = macros(session.project())[0].clone();
    let before = serde_json::to_string(&session).expect("json");
    for value in [
        1.000_1,
        -0.000_1,
        f32::NAN,
        f32::INFINITY,
        f32::NEG_INFINITY,
    ] {
        assert!(session.dispatch(&set(&own, value)).is_err(), "{value}");
        assert_eq!(serde_json::to_string(&session).expect("json"), before);
    }
    run(&mut session, &set(&own, -0.0));
    let value = macros(session.project())[0].value;
    assert_eq!(value.to_bits(), 0.0f32.to_bits());
}

/// 手は、先の数だけある。同じ先を、別のコマンドでも回す並びは、断る。
#[test]
fn a_turn_is_one_hand_for_each_target() {
    let session = stage(&[3, 2]);
    let [first, second] = [0, 1].map(|at| macros(session.project())[at].clone());
    let both = [set(&first, 0.5), set(&second, 0.5)];
    let hands: Vec<_> = session.hands_of(&both).collect();
    let commands: Vec<usize> = hands.iter().map(|own| own.command).collect();
    assert_eq!(commands, [0, 0, 0, 1, 1]);
    let through = hands.iter().filter_map(|own| own.through);
    let through: Vec<_> = through.map(|own| own.target).collect();
    let all: Vec<_> = [first.clone(), second].into_iter().collect();
    let all: Vec<_> = all.into_iter().flat_map(|own| own.targets).collect();
    assert_eq!(through, all);
    assert_eq!(session.check_hands(&both), Ok(()));
    let twice = [set(&first, 0.5), turn(&first.targets[1], 0.5)];
    let error = session.check_hands(&twice).expect_err("refused");
    assert!(error.to_string().contains("the same knob"), "{error}");

    let share = |value| both[0].check_move(ParamValue::Number(value));
    assert_eq!(share(1.0), Ok(()));
    assert!(share(1.5).is_err());
    assert!(share(f32::NAN).is_err());
}

/// まとめて実行した中で、同じマクロを 2 度回しても、残るのは位置と値の違いだけ (表を丸ごと覚えない)。表も変えたなら、表だけ。
#[test]
fn a_batch_of_turns_keeps_no_table() {
    let mut session = stage(&[2, 1]);
    let [first, second] = [0, 1].map(|at| macros(session.project())[at].clone());
    let kinds = |session: &Session| -> Vec<String> {
        let json = serde_json::to_value(session).expect("json");
        let steps = json["history"]["undo"].as_array().expect("steps");
        let changes = steps.last().expect("a step")["changes"].as_array();
        let changes = changes.expect("changes").iter();
        let kind = changes.map(|own| own["type"].as_str().expect("type").to_owned());
        let mut kinds: Vec<_> = kind.collect();
        kinds.sort();
        kinds
    };
    let turns = [set(&first, 0.1), set(&second, 0.2), set(&first, 0.9)];
    let done = session.transact(&turns, None, None);
    assert!(done.is_ok(), "{done:?}");
    let values = ["macro_value", "macro_value", "param", "param", "param"];
    assert_eq!(kinds(&session), values);
    let name = Command::MacroRename {
        track: 1.into(),
        r#macro: MacroRef::Id { id: first.id },
        name: "Push".to_owned(),
    };
    let done = session.transact(&[set(&first, 0.2), name, set(&first, 0.3)], None, None);
    assert!(done.is_ok(), "{done:?}");
    assert_eq!(kinds(&session), ["param", "param", "racks"]);
    walks_back_and_forth(&session);
}
