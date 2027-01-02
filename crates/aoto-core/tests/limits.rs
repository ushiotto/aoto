//! どのコマンドも、断るなら、その決まりの言葉で断る。`BrokenHistory` (履歴の中の変更が、プロジェクトに合わない) は、ファイルから来た
//! 履歴のためのもので、コマンドが答えれば、壊れていないプロジェクトが壊れたように見える。
//!
//! 数の上限は、ふつうのプロジェクトから始めたランダムな列では、めったに届かない。だから、どの上限にもあと少しのところからも始める。

#![cfg(test)]

use std::cell::RefCell;
use std::collections::BTreeMap;

use aoto_core::strategies::{
    any_command, batch, chain_edit, crossing, macro_command, pads, racking, relocation, routing,
    track_places, RackSeed,
};
use aoto_core::{
    Command, CommandError, DeviceKind, Host, HostRef, Session, TrackRef, MAX_EFFECTS_PER_TRACK,
    MAX_MACRO_TARGETS, MAX_PADS_PER_TRACK,
};
use proptest::prelude::*;
use proptest::test_runner::TestRunner;

fn run(session: &mut Session, command: Command) {
    session
        .dispatch(&command)
        .unwrap_or_else(|error| panic!("{command:?}: {error}"));
}

fn host(track: usize) -> HostRef {
    Host::Track(TrackRef::Position(track))
}

fn track(session: &mut Session, name: &str) -> usize {
    let name = name.to_owned();
    run(session, Command::TrackAdd { name });
    let track = session.project().tracks.len();
    while session.project().tracks[track - 1].devices.len() > 1 {
        let (track, device) = (host(track), 2.into());
        run(session, Command::DeviceRemove { track, device });
    }
    track
}

/// `track` のいちばんうしろに、`kinds` を足す。
fn insert(session: &mut Session, track: HostRef, kinds: &[DeviceKind]) {
    let project = session.project();
    let held = match track {
        Host::Track(TrackRef::Position(at)) => project.tracks[at - 1].devices.len(),
        _ => project.master.devices.len(),
    };
    for (kind, position) in kinds.iter().zip(held + 1..) {
        let (kind, chain) = (*kind, None);
        run(
            session,
            Command::DeviceInsert {
                track,
                position,
                kind,
                chain,
            },
        );
    }
}

/// どの上限にも、あと少しのプロジェクト。
fn brim() -> Session {
    let mut session = Session::default();
    // 半分を超えた先を持つマクロのラック: 複製すると、先が入りきらない。
    let aimed = track(&mut session, "Aimed");
    insert(
        &mut session,
        host(aimed),
        &[DeviceKind::Eq, DeviceKind::Gain],
    );
    RackSeed::of(0, 0, &[1])
        .turned(&[MAX_MACRO_TARGETS / 2 + 1])
        .place(&mut session)
        .expect("a rack");
    // デバイスが、あと 1 つで入りきらないチェーン。
    let long = track(&mut session, "Long");
    insert(
        &mut session,
        host(long),
        &[DeviceKind::Gain; MAX_EFFECTS_PER_TRACK - 1],
    );
    for position in [2, 5, 8] {
        run(
            &mut session,
            Command::RackGroup {
                track: host(long),
                first: position.into(),
                last: (position + 1).into(),
            },
        );
    }
    // パッドが、あと 1 枚で入りきらないドラム。
    let kit = track(&mut session, "Kit");
    for note in (0..).take(MAX_PADS_PER_TRACK - 1) {
        run(
            &mut session,
            Command::PadAdd {
                track: kit.into(),
                note,
                asset: None,
                low: None,
                high: None,
                name: None,
            },
        );
    }
    // 過去の音を覚えるデバイスを並べたトラック: 複製を重ねると、プロジェクト全体の上限に届く。
    let past = track(&mut session, "Past");
    insert(&mut session, host(past), &[DeviceKind::Reverb; 14]);
    insert(
        &mut session,
        Host::Master,
        &[DeviceKind::Eq, DeviceKind::Gain],
    );
    for name in ["Group", "Inner"] {
        run(
            &mut session,
            Command::GroupAdd {
                name: name.to_owned(),
            },
        );
    }
    for (track, group) in [(6, 5), (past, 6), (aimed, 6)] {
        run(
            &mut session,
            Command::TrackSetOutput {
                track: track.into(),
                group: Some(group.into()),
            },
        );
    }
    for name in ["A", "B"] {
        run(
            &mut session,
            Command::SceneAdd {
                name: name.to_owned(),
            },
        );
    }
    session
}

/// 並びと表を動かすものを、多めに。
fn turn() -> impl Strategy<Value = Command> {
    prop_oneof![
        4 => any_command(),
        2 => racking(),
        2 => chain_edit(),
        2 => macro_command(),
        1 => crossing(),
        1 => track_places(),
        1 => relocation(),
        1 => routing(),
        1 => pads(),
    ]
}

#[test]
fn no_command_says_that_the_history_is_broken() {
    let (demo, brim) = (Session::demo(), brim());
    let found = RefCell::new(BTreeMap::<String, (usize, String)>::new());
    let refused = RefCell::new([0_usize; 2]);
    let config = aoto_cases::usual(256);
    let turns = (any::<bool>(), prop::collection::vec(turn(), 1..40), batch());
    TestRunner::new(config)
        .run(&turns, |(full, turns, together)| {
            let mut session = if full { brim.clone() } else { demo.clone() };
            let note = |command: String, error: &CommandError| {
                refused.borrow_mut()[usize::from(full)] += 1;
                if let CommandError::BrokenHistory(what) = error {
                    let name = command.split([' ', '{']).next().unwrap_or_default();
                    let mut found = found.borrow_mut();
                    let own = found.entry(name.to_owned()).or_default();
                    *own = (own.0 + 1, format!("{command}: {what}"));
                }
            };
            for command in &turns {
                if let Err(error) = session.dispatch(command) {
                    note(format!("{command:?}"), &error);
                }
            }
            if let Err(error) = session.transact(&together, None, None) {
                note(format!("Batch {together:?}"), &error);
            }
            Ok(())
        })
        .expect("nothing panics");
    let found = found.into_inner();
    assert!(found.is_empty(), "{found:#?}");
    let names = ["refused on the demo", "refused at the limits"];
    let refused = names.into_iter().zip(refused.into_inner());
    aoto_cases::met(refused.map(|(name, met)| (name, met, 101)));
}
