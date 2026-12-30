//! マクロを足す・消す・名前を変える・先を足す・外すコマンド (`macro-add` など) の約束。
#![cfg(test)]

use std::collections::BTreeMap;

use aoto_core::strategies::{rack_turn, RackSeed, RackTurn};
use aoto_core::{
    Automation, Command, Device, DeviceKind, DroppedMacroTarget, Host, HostRef, Macro, MacroRef,
    ParamId, ParamValue, Project, Rack, Range, Ref, Scaling, Session, TrackId, MAX_MACROS_PER_RACK,
    MAX_MACRO_TARGETS,
};
use proptest::prelude::*;

/// マスターに Gain と EQ を挿して 1 本のチェーンのラックにし、マクロを 2 つ足したもの。
fn stage() -> Session {
    let mut session = Session::default();
    for (position, kind) in [(1, DeviceKind::Gain), (2, DeviceKind::Eq)] {
        run(
            &mut session,
            &Command::DeviceInsert {
                track: HostRef::Master,
                position,
                kind,
                chain: None,
            },
        );
    }
    let group = Command::RackGroup {
        track: HostRef::Master,
        first: 1.into(),
        last: 2.into(),
    };
    run(&mut session, &group);
    for name in [Some("Push".to_owned()), None] {
        let add = Command::MacroAdd {
            track: HostRef::Master,
            rack: 1.into(),
            name,
        };
        run(&mut session, &add);
    }
    session
}

fn run(session: &mut Session, command: &Command) {
    let done = session.dispatch(command);
    assert!(done.is_ok(), "{command:?}: {done:?}");
}

fn refused(session: &mut Session, command: &Command) -> String {
    let before = serde_json::to_string(session).expect("json");
    let error = session.dispatch(command).expect_err("refused").to_string();
    assert_eq!(serde_json::to_string(session).expect("json"), before);
    error
}

fn map(own: usize, device: usize, param: ParamId, from: Option<f32>, to: Option<f32>) -> Command {
    Command::MacroMap {
        track: HostRef::Master,
        r#macro: within(own),
        device: device.into(),
        param,
        from,
        to,
    }
}

fn within(own: usize) -> MacroRef {
    MacroRef::Within {
        rack: 1.into(),
        r#macro: own.into(),
    }
}

fn first(session: &Session) -> &Macro {
    &session.project().master.racks[0].macros[0]
}

fn hosts(project: &Project) -> Vec<(Host<TrackId>, &[Device], &[Rack])> {
    let master = &project.master;
    let mut all = vec![(Host::Master, &master.devices[..], &master.racks[..])];
    let tracks = project.tracks.iter();
    all.extend(tracks.map(|own| (Host::Track(own.id), &own.devices[..], &own.racks[..])));
    all
}

/// すべてのデバイスの値と並び (ラックの表は除く)。
fn sounds(project: &Project) -> String {
    let all: Vec<_> = hosts(project).into_iter().map(|own| own.1).collect();
    serde_json::to_string(&all).expect("json")
}

fn json(project: &Project) -> String {
    serde_json::to_string(project).expect("json")
}

#[test]
fn the_first_target_puts_the_macro_where_the_value_is() {
    let mut session = stage();
    let gain = ParamId::GainDb;
    let set = |value: f32| Command::DeviceSetParam {
        track: HostRef::Master,
        device: 1.into(),
        param: gain,
        value: value.into(),
    };
    run(&mut session, &set(-6.0));
    let before = sounds(session.project());
    run(&mut session, &map(1, 1, gain, Some(-12.0), Some(0.0)));
    assert_eq!(first(&session).value.to_bits(), 0.5f32.to_bits());
    // もう先なら、書いた端だけが替わる。先が 1 つでもあれば、位置は動かない。
    run(&mut session, &map(1, 1, gain, None, Some(-24.0)));
    let own = first(&session).targets[0];
    assert_eq!((own.from, own.to), (-12.0, -24.0));
    run(&mut session, &map(1, 2, eq_param(0), None, None));
    assert_eq!(first(&session).value.to_bits(), 0.5f32.to_bits());
    assert_eq!(first(&session).targets.len(), 2);
    assert_eq!(sounds(session.project()), before, "値は、どれも変わらない");
}

#[test]
fn a_value_outside_the_range_puts_the_macro_at_the_nearer_end() {
    let gain = ParamId::GainDb;
    for (from, to, at) in [(-12.0, -6.0, 1.0f32), (-6.0, -12.0, 0.0), (-3.0, -3.0, 0.0)] {
        let mut session = stage();
        // はじめの値は 0 dB。
        run(&mut session, &map(1, 1, gain, Some(from), Some(to)));
        assert_eq!(first(&session).value.to_bits(), at.to_bits(), "{from} {to}");
    }
    let mut session = stage();
    run(&mut session, &map(1, 1, gain, Some(-0.0), Some(-6.0)));
    let from = first(&session).targets[0].from;
    assert_eq!(from.to_bits(), 0.0f32.to_bits(), "-0.0 は残らない");
    run(&mut session, &map(1, 1, gain, None, Some(-0.0)));
    let to = first(&session).targets[0].to;
    assert_eq!(to.to_bits(), 0.0f32.to_bits(), "-0.0 は残らない");
}

/// EQ の、線の引けるパラメータの `at` 番め (0 始まり)。
fn eq_param(at: usize) -> ParamId {
    let linear = |own: &ParamId| own.descriptor().automation == Automation::Linear;
    let all = DeviceKind::Eq.params().iter().copied().filter(linear);
    all.collect::<Vec<_>>()[at]
}

/// どの順に足しても、同じ並びになる。
#[test]
fn targets_are_kept_in_one_order() {
    let aims = [(1, ParamId::GainDb), (2, eq_param(0)), (2, eq_param(1))];
    let tables = [[0, 1, 2], [2, 1, 0], [1, 2, 0], [2, 0, 1]].map(|order| {
        let mut session = stage();
        for at in order {
            let (device, param) = aims[at];
            run(&mut session, &map(1, device, param, None, None));
        }
        first(&session).targets.clone()
    });
    assert_eq!(tables[0].len(), 3);
    assert!(tables.iter().all(|own| *own == tables[0]), "{tables:?}");
}

#[test]
fn each_refusal_says_why_and_changes_nothing() {
    let mut session = stage();
    let gain = ParamId::GainDb;
    run(&mut session, &map(1, 1, gain, None, None));
    let unmap = |own, device| Command::MacroUnmap {
        track: HostRef::Master,
        r#macro: within(own),
        device,
        param: gain,
    };
    let cases = [
        (map(2, 1, gain, None, None), "turned by two macros"),
        (map(2, 2, gain, None, None), "no such parameter"),
        (map(3, 1, gain, None, None), "master has no macro 1.3"),
        (map(2, 9, gain, None, None), "device 9"),
        (map(1, 1, gain, Some(1.0e6), None), "the range of gain_db"),
        (
            map(1, 1, gain, None, Some(f32::NAN)),
            "the range of gain_db",
        ),
        (unmap(2, 1.into()), "does not turn gain_db"),
        (unmap(1, 2.into()), "does not turn gain_db"),
    ];
    for (command, why) in cases {
        let error = refused(&mut session, &command);
        assert!(error.contains(why), "{command:?}: {error}");
    }
    // はじめの先でも、おかしいのは範囲だと言う。
    run(&mut session, &unmap(1, 1.into()));
    for end in [f32::INFINITY, f32::NEG_INFINITY, f32::NAN] {
        let error = refused(&mut session, &map(1, 1, gain, Some(end), None));
        assert!(error.contains("the range of gain_db"), "{end}: {error}");
    }
    for _ in 2..MAX_MACROS_PER_RACK {
        let add = Command::MacroAdd {
            track: HostRef::Master,
            rack: 1.into(),
            name: None,
        };
        run(&mut session, &add);
    }
    let add = Command::MacroAdd {
        track: HostRef::Master,
        rack: 1.into(),
        name: None,
    };
    assert!(refused(&mut session, &add).contains("too many macros"));
}

#[test]
fn a_macro_is_named_by_its_place_or_its_id() {
    for (text, json) in [
        ("1.2", r#"{"rack":1,"macro":2}"#),
        ("id:20.2", r#"{"rack":{"id":20},"macro":2}"#),
        ("1.id:30", r#"{"rack":1,"macro":{"id":30}}"#),
        ("id:30", r#"{"id":30}"#),
    ] {
        let own: MacroRef = text.parse().expect(text);
        assert_eq!(own.to_string(), text);
        assert_eq!(serde_json::to_string(&own).expect("json"), json);
        assert_eq!(serde_json::from_str::<MacroRef>(json).expect("read"), own);
    }
    for text in ["2", "", ".", "1.", ".2", "1.2.3", "id:", "1.x", "clip:3"] {
        assert!(text.parse::<MacroRef>().is_err(), "{text}");
    }
    let odd = r#"{"rack":1,"macro":2,"id":3}"#;
    assert!(serde_json::from_str::<MacroRef>(odd).is_err());

    let mut session = stage();
    let second = session.project().master.racks[0].macros[1].id;
    let remove = Command::MacroRemove {
        track: HostRef::Master,
        r#macro: MacroRef::Id { id: second },
    };
    run(&mut session, &remove);
    assert_eq!(session.project().master.racks[0].macros.len(), 1);
    assert!(refused(&mut session, &remove).contains("has no macro"));
}

/// 編集の前と後の表から数えた、失った先。答えを作るほうとは別の数え方。
fn lost(before: &Project, after: &Project) -> Vec<DroppedMacroTarget> {
    let mut found = Vec::new();
    for (track, _, racks) in hosts(before) {
        let now = hosts(after).into_iter().find(|own| own.0 == track);
        for rack in racks {
            let now = now
                .as_ref()
                .and_then(|own| own.2.iter().find(|own| own.id == rack.id));
            for own in &rack.macros {
                let Some(now) =
                    now.and_then(|rack| rack.macros.iter().find(|new| new.id == own.id))
                else {
                    continue;
                };
                for old in &own.targets {
                    let same = |new: &&aoto_core::MacroTarget| {
                        (new.device, new.param) == (old.device, old.param)
                    };
                    if now.targets.iter().find(same).is_none() {
                        found.push(DroppedMacroTarget {
                            track,
                            rack: rack.id,
                            r#macro: own.id,
                            device: old.device,
                            param: old.param,
                        });
                    }
                }
            }
        }
    }
    found
}

/// いまのプロジェクトにあるものを狙う、マクロのコマンド。
#[derive(Debug, Clone)]
struct Aim {
    deed: usize,
    picks: [usize; 4],
    ends: [Option<f32>; 2],
}

fn aim() -> impl Strategy<Value = Aim> {
    // 端から端までの、どこか。1 つめは、たまに範囲の外。
    let end = || prop::option::weighted(0.7, 0.0f32..=1.0);
    let odd = prop_oneof![12 => end().boxed(), 1 => Just(Some(2.0f32)).boxed()];
    (0usize..12, any::<[usize; 4]>(), odd, end()).prop_map(|(deed, picks, from, to)| Aim {
        deed,
        picks,
        ends: [from, to],
    })
}

impl Aim {
    fn at(&self, project: &Project) -> Option<Command> {
        let [host, rack, own, device] = self.picks;
        let hosts = hosts(project).into_iter().filter(|own| !own.2.is_empty());
        let hosts: Vec<_> = hosts.collect();
        let (track, devices, racks) = hosts.get(host % hosts.len().max(1))?;
        let track = match track {
            Host::Master => Host::Master,
            Host::Track(id) => Host::Track(Ref::Id { id: *id }),
        };
        let rack = racks.get(rack % racks.len())?;
        let rack_ref = Ref::Id { id: rack.id };
        if self.deed == 0 || rack.macros.is_empty() {
            let name = self.ends[0].map(|_| "a".repeat(self.picks[3] % 300));
            return Some(Command::MacroAdd {
                track,
                rack: rack_ref,
                name,
            });
        }
        let at = own % rack.macros.len();
        let found = &rack.macros[at];
        let r#macro = if self.picks[0].is_multiple_of(2) {
            MacroRef::Id { id: found.id }
        } else {
            MacroRef::Within {
                rack: rack_ref,
                r#macro: (at + 1).into(),
            }
        };
        match self.deed {
            1 => return Some(Command::MacroRemove { track, r#macro }),
            2 => {
                let name = "b".repeat(self.picks[3] % 300);
                return Some(Command::MacroRename {
                    track,
                    r#macro,
                    name,
                });
            }
            3 => {
                let target = found.targets.get(device % found.targets.len().max(1))?;
                return Some(Command::MacroUnmap {
                    track,
                    r#macro,
                    device: Ref::Id { id: target.device },
                    param: target.param,
                });
            }
            _ => {}
        }
        // たまに、ラックの外のデバイスも。
        let inside: Vec<_> = rack.devices().collect();
        let wide = self.deed == 4;
        let near = devices
            .iter()
            .filter(|own| wide || inside.contains(&own.id));
        let near: Vec<_> = near.collect();
        let device = near.get(device % near.len().max(1))?;
        let params = device.kind().params();
        let params: Vec<ParamId> = params
            .iter()
            .copied()
            .filter(|own| self.deed == 5 || own.descriptor().automation == Automation::Linear)
            .collect();
        let param = *params.get(self.picks[1] % params.len().max(1))?;
        let ends = self.ends.map(|end| {
            end.map(|share| match param.descriptor().range {
                Range::Number { min, max, .. } if share <= 1.0 => {
                    (min + (max - min) * share).clamp(min, max)
                }
                Range::Number { max, .. } => max * 2.0 + 1.0,
                Range::Choice { .. } => 1.0,
            })
        });
        Some(Command::MacroMap {
            track,
            r#macro,
            device: Ref::Id { id: device.id },
            param,
            from: ends[0],
            to: ends[1],
        })
    }
}

/// 通った `command` がしたこと。
fn told(command: &Command, before: &Project, after: &Project, seen: &mut BTreeMap<String, usize>) {
    let mut add = |what: &str| *seen.entry(what.to_owned()).or_default() += 1;
    assert_eq!(sounds(before), sounds(after), "値は変わらない: {command:?}");
    let find = |project: &Project, own: &MacroRef| -> Macro {
        let all = hosts(project).into_iter().flat_map(|own| own.2);
        let mut all =
            all.flat_map(|rack| rack.macros.iter().enumerate().map(move |own| (rack, own)));
        let found = all.find(|(rack, (at, found))| match *own {
            MacroRef::Id { id } => found.id == id,
            MacroRef::Within {
                rack: Ref::Id { id },
                r#macro: Ref::Position(number),
            } => rack.id == id && at + 1 == number,
            MacroRef::Within { .. } => false,
        });
        found.expect("the macro").1 .1.clone()
    };
    match command {
        Command::MacroAdd { .. } => add("added"),
        Command::MacroRemove { r#macro, .. } => {
            let ids = |project: &Project| -> Vec<_> {
                let all = hosts(project).into_iter().flat_map(|own| own.2);
                all.flat_map(|rack| &rack.macros)
                    .map(|own| own.id)
                    .collect()
            };
            let gone = find(before, r#macro).id;
            let mut left = ids(before);
            left.retain(|own| *own != gone);
            assert_eq!(left, ids(after));
            add("removed");
        }
        Command::MacroRename { .. } => add("renamed"),
        Command::MacroUnmap { r#macro, .. } => {
            let (old, new) = (find(before, r#macro), find(after, r#macro));
            assert_eq!(old.targets.len(), new.targets.len() + 1);
            assert_eq!(old.value.to_bits(), new.value.to_bits());
            add("unmapped");
        }
        Command::MacroMap {
            r#macro,
            device: Ref::Id { id },
            param,
            from,
            to,
            ..
        } => {
            let (old, new) = (find(before, r#macro), find(after, r#macro));
            let place = |own: &&aoto_core::MacroTarget| (own.device, own.param) == (*id, *param);
            let was = old.targets.iter().find(place);
            let now = new.targets.iter().find(place).expect("mapped");
            let Range::Number { min, max, .. } = param.descriptor().range else {
                panic!("{param} has no range");
            };
            let (low, high) = was.map_or((min, max), |own| (own.from, own.to));
            assert_eq!(
                (now.from, now.to),
                (from.unwrap_or(low), to.unwrap_or(high))
            );
            if old.targets.is_empty() {
                let all = hosts(after).into_iter().flat_map(|own| own.1);
                let device = all.into_iter().find(|own| own.id == *id).expect("device");
                let Some(ParamValue::Number(value)) = device.settings.get(*param) else {
                    panic!("{param} is not a number");
                };
                let (least, most) = (now.from.min(now.to), now.from.max(now.to));
                let near = value.clamp(least, most);
                // つまみの目盛りの上で測る。画面の「ずれている」の印は、0.0005 から付く (src/logic/macroDrift.ts)。
                let reached = now.at(new.value);
                let slip = match param.descriptor().scaling {
                    Scaling::Logarithmic => (reached / near).ln() / (max / min).ln(),
                    Scaling::Linear | Scaling::Discrete => (reached - near) / (max - min),
                };
                assert!(slip.abs() <= 1.0e-5, "{param}: {slip} from {near}");
                let outside = near.to_bits() != value.to_bits();
                add(if outside {
                    "first target, value outside"
                } else {
                    "first target"
                });
            } else {
                assert_eq!(old.value.to_bits(), new.value.to_bits());
                add(if was.is_some() {
                    "range changed"
                } else {
                    "another target"
                });
            }
            if now.from > now.to {
                add("mapped in reverse");
            }
        }
        _ => {}
    }
}

#[test]
fn every_macro_command_keeps_its_promises() {
    keeps_its_promises(0..400);
}

/// 続きの 400 回。1 つにすると、CI の全部がこのテストを待つ。
#[test]
fn every_macro_command_keeps_its_promises_in_the_rounds_after_those() {
    keeps_its_promises(400..800);
}

/// いつも同じ乱数の手で、マクロのコマンドが、置いたラックとほかの編集の中でも約束を守ることと、どの場合にも当たること。
#[expect(clippy::too_many_lines, reason = "1 つの性質を確かめる、続きの手順")]
fn keeps_its_promises(rounds: std::ops::Range<usize>) {
    use proptest::strategy::ValueTree;
    let mut runner = proptest::test_runner::TestRunner::deterministic();
    let turn = prop_oneof![
        2 => rack_turn().prop_map(Ok),
        3 => aim().prop_map(Err),
    ];
    let turns = prop::collection::vec(turn, 40);
    let mut seen = BTreeMap::new();
    for round in 0..rounds.end {
        let turns = turns.new_tree(&mut runner).expect("turns").current();
        if !rounds.contains(&round) {
            continue;
        }
        let mut session = Session::demo();
        // 4 回に 1 回は、マクロも先も、もういっぱいのラックから。
        let full: &[usize] = if round % 4 == 0 {
            &[8, 0, 0, 0, 0, 0, 0, 0]
        } else {
            &[]
        };
        for host in 0..3 {
            // EQ は、線の引ける値が 8 つより多い。
            let eq = Command::DeviceInsert {
                track: (host + 1).into(),
                position: 2,
                kind: DeviceKind::Eq,
                chain: None,
            };
            run(&mut session, &eq);
            let rack = RackSeed::of(host, 0, &[2, 1]).turned(full);
            let placed = rack.place(&mut session);
            assert!(placed.is_ok(), "{placed:?}");
        }
        // いまのプロジェクトを書いたもの (書いてあれば)。書くのが時間のほとんどなので、同じ状態を 2 度書かない。
        let mut written: Option<String> = None;
        for turn in &turns {
            let before = session.project().clone();
            let was = written.take();
            let was = || was.unwrap_or_else(|| json(&before));
            let revision = session.revision();
            let (done, command) = match turn {
                Ok(turn) => {
                    let edit = match turn {
                        RackTurn::Edit(command) => Some(command.clone()),
                        _ => None,
                    };
                    (turn.take(&mut session), edit)
                }
                Err(aim) => {
                    let Some(command) = aim.at(&before) else {
                        continue;
                    };
                    (session.dispatch(&command), Some(command))
                }
            };
            let after = session.project().clone();
            assert_eq!(after.validate().map_err(|own| own.to_string()), Ok(()));
            let Some(command) = command else {
                if done.is_ok() && matches!(turn, Ok(RackTurn::Undo | RackTurn::Redo)) {
                    assert_eq!(session.aftermath().dropped_macro_targets, []);
                }
                continue;
            };
            let own = matches!(
                command,
                Command::MacroAdd { .. }
                    | Command::MacroRemove { .. }
                    | Command::MacroRename { .. }
                    | Command::MacroMap { .. }
                    | Command::MacroUnmap { .. }
            );
            if let Err(error) = done {
                let now = json(&after);
                assert_eq!(now, was(), "{command:?}");
                written = Some(now);
                assert_eq!(session.revision(), revision);
                if own {
                    let error = error.to_string();
                    assert!(!error.contains("not in order"), "{command:?}: {error}");
                    for why in [
                        "too many macros",
                        "too many targets",
                        "name of macro",
                        "its own rack",
                        "no values in between",
                        "the range of",
                        "by two macros",
                    ] {
                        if error.contains(why) {
                            *seen.entry(format!("refused: {why}")).or_default() += 1;
                        }
                    }
                }
                continue;
            }
            if own {
                assert_eq!(session.aftermath().dropped_macro_targets, [], "{command:?}");
                if let Err(_aim) = turn {
                    told(&command, &before, &after, &mut seen);
                }
            } else if !matches!(command, Command::Undo | Command::Redo) {
                let sorted = |mut own: Vec<DroppedMacroTarget>| {
                    own.sort_by_key(|own| (own.rack, own.r#macro, own.device, own.param.name()));
                    own
                };
                let told = sorted(session.aftermath().dropped_macro_targets.clone());
                assert_eq!(told, sorted(lost(&before, &after)), "{command:?}");
                if !told.is_empty() {
                    *seen.entry("told what was lost".to_owned()).or_default() += 1;
                    for step in [Command::Undo, Command::Redo] {
                        run(&mut session, &step);
                        assert_eq!(session.aftermath().dropped_macro_targets, [], "{step:?}");
                    }
                }
            }
            if own {
                let (now, was) = (json(&after), was());
                if now != was {
                    run(&mut session, &Command::Undo);
                    assert_eq!(json(session.project()), was, "undo {command:?}");
                    assert_eq!(session.aftermath().dropped_macro_targets, []);
                    run(&mut session, &Command::Redo);
                    assert_eq!(json(session.project()), now, "redo {command:?}");
                }
                written = Some(now);
            }
            for rack in hosts(&after).into_iter().flat_map(|own| own.2) {
                assert!(rack.macros.len() <= MAX_MACROS_PER_RACK);
                assert!(rack
                    .macros
                    .iter()
                    .all(|own| own.targets.len() <= MAX_MACRO_TARGETS));
            }
        }
    }
    println!("{seen:#?}");
    for what in [
        "added",
        "removed",
        "renamed",
        "unmapped",
        "first target",
        "first target, value outside",
        "another target",
        "range changed",
        "mapped in reverse",
        "told what was lost",
        "refused: too many macros",
        "refused: too many targets",
        "refused: name of macro",
        "refused: its own rack",
        "refused: no values in between",
        "refused: the range of",
        "refused: by two macros",
    ] {
        assert!(
            seen.get(what).is_some_and(|count| *count >= 5),
            "{what}: {seen:#?}"
        );
    }
}
