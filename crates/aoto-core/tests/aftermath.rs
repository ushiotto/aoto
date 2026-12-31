//! いちばん新しい編集が、頼まれたことのほかに起こしたこと (`Session::aftermath`): 先と一緒に消えた MIDI の割り当て。
//! エンベロープは `envelopes.rs`、マクロの先は `macro_commands.rs`、複製したチェーンは `chain_duplicate.rs`。

#![cfg(test)]

use std::cell::RefCell;
use std::collections::BTreeMap;

use aoto_core::strategies::{any_command, mapping, racking, RackSeed};
use aoto_core::{
    Aftermath, Command, DroppedMapping, Host, MapTarget, Mapping, Project, Rack, Session, TrackId,
};
use proptest::prelude::*;
use proptest::test_runner::TestRunner;

fn run(session: &mut Session, command: &Command) {
    session
        .dispatch(command)
        .unwrap_or_else(|error| panic!("{command:?}: {error}"));
}

fn map(session: &mut Session, target: &str) {
    let command = Command::MappingAdd {
        source: "1/cc/7".parse().expect("source"),
        target: target.parse().expect("target"),
    };
    run(session, &command);
}

/// デモに、リターンとセンド、名前のあるマクロとないマクロのあるラックと、いろいろな先の割り当てを足したもの。
fn mapped() -> Session {
    let mut session = Session::demo();
    let name = "Space".to_owned();
    run(&mut session, &Command::ReturnAdd { name });
    let (track, to, level_db) = (1.into(), 7.into(), -6.0);
    let send = Command::SendSet {
        track,
        to,
        level_db,
    };
    run(&mut session, &send);
    RackSeed::of(0, 0, &[1, 1])
        .turned(&[1, 1])
        .place(&mut session)
        .expect("a rack");
    let (r#macro, name) = ("1.1".parse().expect("macro"), "Push".to_owned());
    let track = Host::Track(1.into());
    let rename = Command::MacroRename {
        track,
        r#macro,
        name,
    };
    run(&mut session, &rename);
    let nameless = Command::MacroRename {
        track,
        r#macro: "1.2".parse().expect("macro"),
        name: String::new(),
    };
    run(&mut session, &nameless);
    for target in [
        "device_param/1/2/drive_db",
        "track_mix/1/pan",
        "send_level/1/7",
        "macro/1/1.1",
        "macro/1/1.2",
        "clip_launch/2/1",
        "track_mute/3",
        "scene_launch/1",
        "play_stop",
    ] {
        map(&mut session, target);
    }
    session
}

/// 手で求めた、先の名前: 先のあったトラックと、マクロかリターン。
fn names(before: &Project, own: &Mapping) -> (Option<String>, Option<String>) {
    let called = |id: TrackId| {
        let found = before.tracks.iter().find(|own| own.id == id);
        Some(found.expect("a track").name.clone())
    };
    let host = |on: Host<TrackId>| match on {
        Host::Track(id) => called(id),
        Host::Master => None,
    };
    let every = |racks: &[Rack], id| {
        racks.iter().find_map(|rack| {
            let at = rack.macros.iter().position(|own| own.id == id)?;
            let name = &rack.macros[at].name;
            Some([name.clone(), format!("M{}", at + 1)][usize::from(name.is_empty())].clone())
        })
    };
    match own.target {
        MapTarget::DeviceParam { track, .. } => (host(track), None),
        MapTarget::Macro { track, r#macro } => {
            let tracks = before.tracks.iter().flat_map(|own| own.racks.clone());
            let all: Vec<Rack> = tracks.chain(before.master.racks.clone()).collect();
            (host(track), every(&all, r#macro))
        }
        MapTarget::SendLevel { track, to } => (called(track), called(to)),
        MapTarget::TrackMix { track, .. }
        | MapTarget::ClipLaunch { track, .. }
        | MapTarget::TrackStop { track }
        | MapTarget::TrackArm { track }
        | MapTarget::TrackMute { track }
        | MapTarget::TrackOff { track }
        | MapTarget::TrackSolo { track } => (called(track), None),
        MapTarget::MasterVolume
        | MapTarget::SceneLaunch { .. }
        | MapTarget::PlayStop
        | MapTarget::TransportStart
        | MapTarget::TransportStop => (None, None),
    }
}

/// `before` にあって `after` にない割り当て。
fn lost(before: &Project, after: &Project) -> Vec<DroppedMapping> {
    let gone = |own: &&Mapping| after.mappings.iter().all(|left| left.id != own.id);
    let all = before.mappings.iter().filter(gone).map(|own| {
        let (track, name) = names(before, own);
        DroppedMapping {
            source: own.source.clone(),
            target: own.target,
            track,
            name,
        }
    });
    all.collect()
}

/// 先を消す編集。
fn removal() -> impl Strategy<Value = Command> {
    let track = 1_usize..8;
    prop_oneof![
        track.clone().prop_map(|track| Command::TrackRemove {
            track: track.into()
        }),
        track.clone().prop_map(|track| Command::SendRemove {
            track: track.into(),
            to: 7.into()
        }),
        (track, 1_usize..5).prop_map(|(track, device)| Command::DeviceRemove {
            track: Host::Track(track.into()),
            device: device.into(),
        }),
        (1_usize..3).prop_map(|at| Command::MacroRemove {
            track: Host::Track(1.into()),
            r#macro: format!("1.{at}").parse().expect("macro"),
        }),
    ]
}

/// どの編集でも: 消えた割り当てが、名前と一緒に、ちょうど出る。自分で消したもの、断られた編集、Undo・Redo・再生では出ない。
#[test]
fn every_mapping_that_goes_with_its_target_is_told_once() {
    let met = RefCell::new(BTreeMap::<&'static str, usize>::new());
    let mut runner = TestRunner::new(aoto_cases::usual(400));
    let steps = prop::collection::vec(
        prop_oneof![3 => any_command(), 1 => mapping(), 1 => racking(), 1 => removal()],
        1..24,
    );
    let done = runner.run(&steps, |steps| {
        let mut session = mapped();
        let mut met = met.borrow_mut();
        let mut count = |what| *met.entry(what).or_default() += 1;
        for command in steps {
            let (before, told) = (session.project().clone(), session.aftermath().clone());
            let revision = session.revision();
            if session.dispatch(&command).is_err() {
                prop_assert_eq!(session.project(), &before);
                prop_assert_eq!(session.aftermath(), &told);
                count("refused");
                continue;
            }
            let step = matches!(command, Command::Undo | Command::Redo);
            let gone = lost(&before, session.project());
            if session.revision() == revision {
                prop_assert_eq!(session.aftermath(), &told, "{:?}", command);
            } else if step || matches!(command, Command::MappingRemove { .. }) {
                prop_assert_eq!(&session.aftermath().dropped_mappings, &[]);
                count(if step { "step" } else { "removed by hand" });
            } else {
                prop_assert_eq!(
                    &session.aftermath().dropped_mappings,
                    &gone,
                    "{:?}",
                    command
                );
                for own in &gone {
                    count(match own.target {
                        MapTarget::DeviceParam { .. } => "device",
                        MapTarget::Macro { .. } => "macro",
                        MapTarget::SendLevel { .. } => "send",
                        _ => "track",
                    });
                }
                if !gone.is_empty() {
                    let after = session.project().clone();
                    run(&mut session, &Command::Undo);
                    prop_assert_eq!(session.aftermath(), &Aftermath::default());
                    prop_assert_eq!(&session.project().mappings, &before.mappings);
                    run(&mut session, &Command::Redo);
                    prop_assert_eq!(session.aftermath(), &Aftermath::default());
                    prop_assert_eq!(session.project(), &after);
                }
            }
        }
        Ok(())
    });
    done.unwrap_or_else(|error| panic!("{error}"));
    let met = met.into_inner();
    println!("MET {met:?}");
    for what in [
        "refused",
        "step",
        "removed by hand",
        "device",
        "macro",
        "send",
        "track",
    ] {
        assert!(
            met.get(what).is_some_and(|count| *count > 5),
            "{what}: {met:?}"
        );
    }
}

/// まとめて実行すると、1 つの編集: 途中で消えたものも、すべて出る。途中で失敗すれば、前の編集のぶんのまま。
#[test]
fn a_batch_tells_all_of_it_and_a_failed_one_nothing() {
    let mut session = mapped();
    let before = session.project().clone();
    let send = Command::SendRemove {
        track: 1.into(),
        to: 7.into(),
    };
    let gone = Command::TrackRemove { track: 1.into() };
    let batch = [send, gone];
    session.transact(&batch, None, None).expect("batch");
    let told = session.aftermath().clone();
    // 消えた順に並ぶ: センドのものが先。
    let all = lost(&before, session.project());
    assert_eq!(told.dropped_mappings.len(), all.len());
    assert!(all.iter().all(|own| told.dropped_mappings.contains(own)));
    let names = told.dropped_mappings.iter().map(|own| own.name.as_deref());
    let names: Vec<_> = names.flatten().collect();
    assert_eq!(names, ["Space", "Push", "M2"]);

    let missing = Command::TrackRemove { track: 99.into() };
    let batch = [Command::TrackRemove { track: 2.into() }, missing];
    session.transact(&batch, None, None).expect_err("refused");
    assert_eq!(session.aftermath(), &told);
    map(&mut session, "master_volume");
    assert_eq!(session.aftermath(), &Aftermath::default());
}
