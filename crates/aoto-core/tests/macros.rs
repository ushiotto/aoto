//! ラックのマクロ (#40): 表の決まり、値の決まり、いまのコマンドがマクロにすること。
//!
//! マクロを作るコマンドはまだないので、[`RackSeed`] が置く。Undo・Redo と、断られたものが何も変えないことは、`tests/racks.rs` の性質テストが、
//! マクロのあるラックで見る。

#![cfg(test)]

use std::collections::{BTreeMap, BTreeSet};

use aoto_core::strategies::{rack_turn, MacroFlaw, RackSeed, RackTurn};
use aoto_core::{
    rack_with, Automation, ChainPart, ChainPlace, Command, DeviceId, DeviceKind, HostRef, Macro,
    MacroTarget, ParamId, ParamValue, Project, Rack, Range, Session, MAX_MACRO_TARGETS,
};
use proptest::prelude::*;

const TRACK: usize = 1;

fn run(session: &mut Session, command: &Command) {
    let done = session.dispatch(command);
    done.unwrap_or_else(|error| panic!("{command:?}: {error}"));
}

fn json(session: &Session) -> String {
    serde_json::to_string(session.project()).expect("json")
}

/// トラック 1: 音源と、エフェクト 4 つと、EQ 4 つ (2 から 9)。
fn stage() -> Session {
    let mut session = Session::default();
    let name = "A".to_owned();
    run(&mut session, &Command::TrackAdd { name });
    for position in 6..=9 {
        let command = Command::DeviceInsert {
            track: TRACK.into(),
            position,
            kind: DeviceKind::Eq,
            chain: None,
        };
        run(&mut session, &command);
    }
    session
}

/// [`stage`] の 6 と 7 が 1 つめのラックの、1 本めと 2 本めのチェーン。8 と 9 が 2 つめのラック。どちらにも、マクロが 2 つ。
fn wired() -> Session {
    let mut session = stage();
    for first in [4, 6] {
        let seed = RackSeed::of(0, first, &[1, 1, 0]).turned(&[8, 3]);
        seed.place(&mut session).expect("a rack");
    }
    session
}

fn racks(project: &Project) -> &[Rack] {
    &project.tracks[0].racks
}

fn macros(project: &Project) -> impl Iterator<Item = (&Rack, &Macro)> {
    let racks = project.racks().flat_map(|(_, racks)| racks);
    racks.flat_map(|rack| rack.macros.iter().map(move |own| (rack, own)))
}

/// マクロごとの、先のデバイスとパラメータ。
fn aims(rack: &Rack) -> Vec<Vec<(DeviceId, ParamId)>> {
    let own = |own: &Macro| {
        let own = own.targets.iter();
        own.map(|own| (own.device, own.param)).collect()
    };
    rack.macros.iter().map(own).collect()
}

/// マクロの先にできる値。音源は、ラックに入らない。
fn linear() -> impl Iterator<Item = ParamId> {
    ParamId::all()
        .filter(|own| own.descriptor().automation == Automation::Linear)
        .filter(|own| own.device() != DeviceKind::Instrument)
}

/// 決まりを 1 つだけ破った表は、その決まりの文で断られ、何も変わらない。
#[test]
fn each_rule_refuses_the_table_that_breaks_it() {
    for flaw in MacroFlaw::all() {
        let says = match flaw {
            MacroFlaw::TooManyMacros => "a rack holds at most 8",
            MacroFlaw::TooManyTargets => "a macro turns at most 8 parameters",
            MacroFlaw::LongName => "it can be at most 255 bytes",
            MacroFlaw::Value(_) => "must be between 0 and 1",
            MacroFlaw::Outside => "a macro turns only what is in its own rack",
            MacroFlaw::OtherParam => "that device has no such parameter",
            MacroFlaw::NotLinear => "it has no values in between",
            MacroFlaw::Range(_) => "must stay between",
            MacroFlaw::Unsorted | MacroFlaw::Twice => "are not in order",
            MacroFlaw::Contested => "is turned by two macros",
        };
        let mut session = stage();
        let whole = serde_json::to_string(&session).expect("json");
        let seed = RackSeed::of(0, 4, &[1, 1]);
        let error = seed.clone().marred(flaw).place(&mut session);
        let error = error.expect_err("a broken rule").to_string();
        assert!(error.contains(says), "{flaw:?}: {error}");
        let after = serde_json::to_string(&session).expect("json");
        assert_eq!(whole, after, "{flaw:?}");
        seed.turned(&[8, 8, 8, 8]).place(&mut session).expect("ok");
    }
}

/// 「オフ」は取れる値だが、範囲の端にはできない。上の端より大きい・下の端より小さいのと同じに断る。
#[test]
fn every_full_range_is_accepted_and_no_off_value_is() {
    let mut offs = 0;
    for param in linear() {
        let descriptor = param.descriptor();
        let Range::Number { min, max, off, .. } = descriptor.range else {
            panic!("{param} is a number");
        };
        let mut session = Session::default();
        let insert = Command::DeviceInsert {
            track: HostRef::Master,
            position: 1,
            kind: descriptor.device,
            chain: None,
        };
        run(&mut session, &insert);
        RackSeed::of(0, 0, &[1])
            .turned(&[1])
            .place(&mut session)
            .expect("a rack");
        let fits = |from: f32, to: f32| {
            let mut project = session.project().clone();
            let own = &mut project.master.racks[0].macros[0].targets[0];
            (own.param, own.from, own.to) = (param, from, to);
            project.validate()
        };
        for (from, to) in [(min, max), (max, min), (min, min), (max, max)] {
            assert_eq!(fits(from, to), Ok(()), "{param}");
        }
        if let Some(off) = off {
            assert!(
                fits(off, max).is_err() && fits(min, off).is_err(),
                "{param}"
            );
            offs += 1;
        }
    }
    assert_eq!(offs, 2, "オフのある、線の引けるパラメータ");
}

/// 線の引けないパラメータは、数 (ディレイの時間、コーラスの声の数) でも、選択肢でも、先にできない。
#[test]
fn no_parameter_without_a_line_can_be_a_target() {
    let (mut numbers, mut choices) = (0, 0);
    for param in ParamId::all() {
        let descriptor = param.descriptor();
        let kind = descriptor.device;
        if kind.part() != ChainPart::Audio || descriptor.automation == Automation::Linear {
            continue;
        }
        let mut session = Session::default();
        let insert = Command::DeviceInsert {
            track: HostRef::Master,
            position: 1,
            kind,
            chain: None,
        };
        run(&mut session, &insert);
        let seed = RackSeed::of(0, 0, &[1]).turned(&[1]);
        seed.place(&mut session).expect("a rack");
        let mut project = session.project().clone();
        let own = &mut project.master.racks[0].macros[0].targets[0];
        own.param = param;
        match descriptor.range {
            Range::Number { min, max, .. } => {
                (own.from, own.to) = (min, max);
                numbers += 1;
            }
            Range::Choice { .. } => choices += 1,
        }
        let error = project.validate().expect_err("no line").to_string();
        assert!(error.contains("no values in between"), "{param}: {error}");
    }
    assert!(numbers >= 3 && choices >= 3, "{numbers} {choices}");
}

proptest! {
    #![proptest_config(aoto_cases::usual(256))]

    /// マクロは、先が断る値を決して書かない: どのパラメータの、どの範囲 (逆向きも) の、どの位置でも、値は範囲の中にあり、先の検査を通る。
    /// 端は、書いてある値そのもの。向きは、範囲の向きのまま。
    #[test]
    fn a_macro_never_leaves_what_its_target_accepts(
        ends in (0.0f32..=1.0, 0.0f32..=1.0),
        places in (0.0f32..=1.0, 0.0f32..=1.0),
    ) {
        let mut seen = 0;
        for param in linear() {
            let Range::Number { min, max, .. } = param.descriptor().range else {
                panic!("{param} is a number");
            };
            let within = |share: f32| (min + (max - min) * share).clamp(min, max);
            for (from, to) in [(within(ends.0), within(ends.1)), (min, max), (max, min)] {
                let device = Session::demo().project().tracks[0].devices[0].id;
                let target = MacroTarget { device, param, from, to };
                let (low, high) = (from.min(to), from.max(to));
                for place in [places.0, places.1, 0.0, -0.0, 1.0, f32::MIN_POSITIVE, 1.0 - f32::EPSILON] {
                    let value = target.at(place);
                    prop_assert!((low..=high).contains(&value), "{param} {place}: {value}");
                    prop_assert_eq!(param.check(ParamValue::Number(value)), Ok(()));
                }
                prop_assert_eq!(target.at(0.0).to_bits(), from.to_bits());
                prop_assert_eq!(target.at(1.0).to_bits(), to.to_bits());
                let (near, far) = (places.0.min(places.1), places.0.max(places.1));
                let (near, far) = (target.at(near), target.at(far));
                prop_assert!(if from <= to { near <= far } else { near >= far }, "{param}");
            }
            seen += 1;
        }
        prop_assert_eq!(seen, 51);
    }
}

/// 手 1 つと、そのあとの、1 つめのラックのマクロの先 (`kept` が残すデバイスの番号)。1 回の Undo で、同じ ID のまま戻る。
#[test]
fn only_what_leaves_the_rack_leaves_its_macros() {
    let shift = |device: usize, position, chain| Command::DeviceMove {
        track: TRACK.into(),
        device: device.into(),
        position,
        chain,
    };
    let within = |rack: usize, chain: usize| {
        Some(ChainPlace::Within {
            rack: rack.into(),
            chain: chain.into(),
        })
    };
    let (track, rack) = (HostRef::from(TRACK), 1.into());
    let cases: Vec<(&str, Command, &[usize])> = vec![
        (
            "remove",
            Command::DeviceRemove {
                track,
                device: 6.into(),
            },
            &[7],
        ),
        ("out", shift(6, 6, Some(ChainPlace::OUTSIDE)), &[7]),
        ("to the other rack", shift(7, 7, within(2, 1)), &[6]),
        ("across", shift(6, 7, within(1, 2)), &[6, 7]),
        (
            "chain remove",
            Command::RackChainRemove {
                track,
                rack,
                chain: 2.into(),
            },
            &[6],
        ),
        (
            "chain add",
            Command::RackChainAdd {
                track,
                rack,
                name: None,
            },
            &[6, 7],
        ),
        (
            "gain",
            Command::RackChainSetGain {
                track,
                rack,
                chain: 1.into(),
                gain_db: -3.0,
            },
            &[6, 7],
        ),
        (
            "mute",
            Command::RackChainSetMute {
                track,
                rack,
                chain: 1.into(),
                muted: true,
            },
            &[6, 7],
        ),
        (
            "insert",
            Command::DeviceInsert {
                track,
                position: 6,
                kind: DeviceKind::Gain,
                chain: within(1, 1),
            },
            &[6, 7],
        ),
        (
            "turn a target",
            Command::DeviceSetParam {
                track,
                device: 6.into(),
                param: ParamId::EqBell1Db,
                value: ParamValue::Number(3.0),
            },
            &[6, 7],
        ),
    ];
    for (name, command, kept) in cases {
        let mut session = wired();
        let before = session.project().clone();
        let own = &racks(&before)[0];
        let kept: Vec<DeviceId> = kept
            .iter()
            .map(|at| before.tracks[0].devices[at - 1].id)
            .collect();
        run(&mut session, &command);
        let after = racks(session.project());
        let mut expected = aims(own);
        for targets in &mut expected {
            targets.retain(|(device, _)| kept.contains(device));
        }
        assert_eq!(aims(&after[0]), expected, "{name}");
        let knobs = |rack: &Rack| -> Vec<_> {
            let own = rack.macros.iter();
            own.map(|own| (own.id, own.name.clone(), own.value.to_bits()))
                .collect()
        };
        assert_eq!(knobs(&after[0]), knobs(own), "{name}");
        assert_eq!(after[1].macros, racks(&before)[1].macros, "{name}");
        session.validate_history().expect("history");
        run(&mut session, &Command::Undo);
        assert_eq!(*session.project(), before, "{name}");
    }
}

/// ラックが消えれば、マクロも消える。1 回の Undo で、同じ ID のまま戻る。
#[test]
fn macros_go_and_come_back_with_their_rack() {
    let (track, rack) = (HostRef::from(TRACK), 1.into());
    let commands = [
        Command::RackUngroup { track, rack },
        Command::RackRemove { track, rack },
        Command::DeviceRemove {
            track,
            device: 6.into(),
        },
    ];
    for command in commands {
        let mut session = stage();
        RackSeed::of(0, 4, &[1])
            .turned(&[3, 0])
            .place(&mut session)
            .expect("a rack");
        let before = json(&session);
        run(&mut session, &command);
        assert_eq!(macros(session.project()).count(), 0, "{command:?}");
        run(&mut session, &Command::Undo);
        assert_eq!(json(&session), before, "{command:?}");
    }
}

/// マクロの ID も、プロジェクトの中で 1 つだけのもの。
#[test]
fn the_id_of_a_macro_is_nobody_elses() {
    let session = wired();
    let mut project = serde_json::to_value(session.project()).expect("json");
    let taken = project["tracks"][0]["devices"][0]["id"].clone();
    project["tracks"][0]["racks"][1]["macros"][0]["id"] = taken;
    let project: Project = serde_json::from_value(project).expect("a project");
    let error = project.validate().expect_err("twice").to_string();
    assert!(error.contains("more than once"), "{error}");
}

/// 履歴の大きさに、マクロの名前と先も入る。
#[test]
fn the_history_counts_names_and_targets() {
    let size = |seed: RackSeed| {
        let mut session = stage();
        let before = session.history_bytes();
        seed.place(&mut session).expect("a rack");
        session.history_bytes() - before
    };
    let bare = size(RackSeed::of(0, 4, &[1, 1]));
    let empty = size(RackSeed::of(0, 4, &[1, 1]).turned(&[0]).named(""));
    let named = size(
        RackSeed::of(0, 4, &[1, 1])
            .turned(&[0])
            .named(&"n".repeat(200)),
    );
    let aimed = size(RackSeed::of(0, 4, &[1, 1]).turned(&[5]).named(""));
    assert_eq!(empty - bare, size_of::<Macro>());
    // 2 本のチェーンの名前も、同じ長さ。
    assert_eq!(named - empty, 3 * 200);
    assert_eq!(aimed - empty, 5 * size_of::<MacroTarget>());
}

/// 1 手のあいだに、先がどうなったか。
fn told(command: &Command, before: &Project, after: &Project, seen: &mut BTreeMap<String, usize>) {
    let mut add = |what: String| *seen.entry(what).or_default() += 1;
    let kind = match command {
        Command::DeviceRemove { .. } => "remove",
        Command::DeviceMove { .. } => "move",
        Command::RackChainRemove { .. } => "chain remove",
        Command::RackUngroup { .. } => "ungroup",
        Command::RackRemove { .. } => "rack remove",
        _ => "other",
    };
    for (rack, own) in macros(before) {
        let Some((_, now)) = macros(after).find(|(_, new)| new.id == own.id) else {
            add(format!("a macro gone by {kind}"));
            continue;
        };
        for target in &own.targets {
            let was = rack_with(std::slice::from_ref(rack), target.device).map(|own| own.1.id);
            let all = || after.racks().flat_map(|(_, racks)| racks);
            let place = all().find_map(|own| {
                rack_with(std::slice::from_ref(own), target.device).map(|own| (own.0.id, own.1.id))
            });
            if !now.targets.contains(target) {
                add(match place {
                    Some(_) => format!("a target dropped by {kind} to another rack"),
                    None => format!("a target dropped by {kind}"),
                });
            } else if place.map(|own| own.1) != was {
                add("a target kept across chains".to_owned());
            }
        }
        if now.targets.is_empty() && !own.targets.is_empty() {
            add("a macro left with no target".to_owned());
        }
    }
}

/// 手の列 (`tests/racks.rs` の性質テストと同じ生成器) が、マクロのどの決まりと、どの成り行きも、本当に通っていること。
#[test]
fn the_walks_meet_macros() {
    use proptest::strategy::ValueTree;
    let mut runner = proptest::test_runner::TestRunner::deterministic();
    let turns = prop::collection::vec(rack_turn(), 40);
    let (mut seen, mut params) = (BTreeMap::new(), BTreeSet::new());
    let (mut states, mut held) = (0, 0);
    for _ in 0..5_000 {
        let turns = turns.new_tree(&mut runner).expect("turns").current();
        let mut session = wired();
        for turn in &turns {
            let before = session.project().clone();
            states += 1;
            held += usize::from(macros(&before).any(|(_, own)| !own.targets.is_empty()));
            let done = turn.take(&mut session);
            let after = session.project();
            let mut add = |what: &str| *seen.entry(what.to_owned()).or_default() += 1;
            for (_, own) in macros(after) {
                assert!(own.targets.len() <= MAX_MACRO_TARGETS);
                for target in &own.targets {
                    params.insert(target.param.name());
                }
            }
            let all =
                |project: &Project| macros(project).map(|own| own.1.clone()).collect::<Vec<_>>();
            let changed = all(&before) != all(after);
            match (turn, done) {
                (RackTurn::Edit(command), Ok(())) => told(command, &before, after, &mut seen),
                (RackTurn::Batch(_), Ok(())) if changed => add("macros changed by a batch"),
                (RackTurn::Undo, Ok(())) if changed => add("macros changed by undo"),
                (RackTurn::Redo, Ok(())) if changed => add("macros changed by redo"),
                (RackTurn::Rack(_), Ok(())) => {
                    let new =
                        |own: &&(_, &Macro)| all(&before).iter().all(|old| old.id != own.1.id);
                    let placed = macros(after).collect::<Vec<(&Rack, &Macro)>>();
                    let own = placed.iter().filter(new).flat_map(|own| &own.1.targets);
                    for target in own {
                        add(match target.from.total_cmp(&target.to) {
                            std::cmp::Ordering::Less => "a range placed forward",
                            std::cmp::Ordering::Equal => "a range placed with equal ends",
                            std::cmp::Ordering::Greater => "a range placed in reverse",
                        });
                    }
                }
                (RackTurn::Rack(_), Err(error)) => {
                    let error = error.to_string();
                    let rules = [
                        "too many macros",
                        "too many targets",
                        "the name of macro",
                        "the value of macro",
                        "its own rack",
                        "no such parameter",
                        "no values in between",
                        "the range of",
                        "not in order",
                        "by two macros",
                    ];
                    for rule in rules {
                        if error.contains(rule) {
                            add(&format!("refused: {rule}"));
                        }
                    }
                }
                _ => {}
            }
        }
    }
    println!(
        "{held} of {states} states have a macro with a target, {} parameters",
        params.len()
    );
    println!("{seen:#?}");
    assert!(held * 2 > states, "{held} of {states}");
    assert_eq!(params.len(), 51, "{params:?}");
    let wanted = [
        "a macro gone by remove",
        "a macro gone by rack remove",
        "a macro gone by ungroup",
        "a macro left with no target",
        "a range placed forward",
        "a range placed in reverse",
        "a range placed with equal ends",
        "a target dropped by chain remove",
        "a target dropped by move",
        "a target dropped by move to another rack",
        "a target dropped by remove",
        "a target kept across chains",
        "macros changed by a batch",
        "macros changed by redo",
        "macros changed by undo",
        "refused: by two macros",
        "refused: its own rack",
        "refused: no such parameter",
        "refused: no values in between",
        "refused: not in order",
        "refused: the name of macro",
        "refused: the range of",
        "refused: the value of macro",
        "refused: too many macros",
        "refused: too many targets",
    ];
    for what in wanted {
        assert!(
            seen.get(what).is_some_and(|count| *count >= 5),
            "{what}: {seen:#?}"
        );
    }
}
