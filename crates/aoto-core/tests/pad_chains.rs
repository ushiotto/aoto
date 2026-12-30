//! パッドが、ラックのチェーンを名指しする ([`Command::PadSetChain`])。

#![cfg(test)]

use aoto_core::{
    rack_behind_the_source, Command, CommandError, Host, PadError, Project, RackChainId, Session,
};

const TRACK: usize = 1;

fn edit(session: &mut Session, command: Command) {
    let told = format!("{command:?}");
    session
        .dispatch(&command)
        .unwrap_or_else(|error| panic!("{told}: {error}"));
}

fn name(pad: usize, chain: Option<usize>) -> Command {
    Command::PadSetChain {
        track: TRACK.into(),
        pad: pad.into(),
        chain: chain.map(Into::into),
    }
}

/// パッド 3 枚と、音源のすぐうしろの、チェーン 3 本のラック。
fn kit() -> Session {
    let mut session = Session::demo();
    for note in [36, 38, 42] {
        let track = TRACK.into();
        let (asset, low, high, name) = (None, None, None, None);
        edit(
            &mut session,
            Command::PadAdd {
                track,
                note,
                asset,
                low,
                high,
                name,
            },
        );
    }
    let track = Host::Track(TRACK.into());
    let project = session.project();
    let devices = &project.tracks[TRACK - 1].devices;
    let source = devices
        .iter()
        .position(|own| own.kind() == aoto_core::DeviceKind::Instrument);
    let first = source.expect("a source") + 2;
    edit(
        &mut session,
        Command::RackGroup {
            track,
            first: first.into(),
            last: first.into(),
        },
    );
    for _ in 0..2 {
        edit(
            &mut session,
            Command::RackChainAdd {
                track,
                rack: 1.into(),
                name: None,
            },
        );
    }
    session
}

fn chains(project: &Project) -> Vec<Option<RackChainId>> {
    project.tracks[TRACK - 1]
        .pads
        .iter()
        .map(|pad| pad.chain)
        .collect()
}

fn ids(project: &Project) -> Vec<RackChainId> {
    let own = &project.tracks[TRACK - 1];
    let rack = rack_behind_the_source(&own.devices, &own.racks).expect("a rack");
    rack.chains.iter().map(|own| own.id).collect()
}

#[test]
fn a_pad_keeps_its_chain_when_chains_come_and_loses_it_when_the_chain_goes() {
    let mut session = kit();
    let [first, second, third] = ids(session.project())[..] else {
        panic!("three chains");
    };
    edit(&mut session, name(1, Some(2)));
    edit(&mut session, name(2, Some(3)));
    assert_eq!(chains(session.project()), [Some(second), Some(third), None]);

    // 前に写しが入っても、指すものは変わらない。写しは、だれも名指ししない。
    let track = Host::Track(TRACK.into());
    let copy = Command::RackChainDuplicate {
        track,
        rack: 1.into(),
        chain: 1.into(),
    };
    edit(&mut session, copy);
    assert_eq!(ids(session.project())[0], first);
    assert_eq!(chains(session.project()), [Some(second), Some(third), None]);

    let before = session.project().clone();
    let gone = Command::RackChainRemove {
        track,
        rack: 1.into(),
        chain: 3.into(),
    };
    edit(&mut session, gone);
    assert_eq!(chains(session.project()), [None, Some(third), None]);
    edit(
        &mut session,
        Command::RackRemove {
            track,
            rack: 1.into(),
        },
    );
    assert_eq!(chains(session.project()), [None; 3]);
    edit(&mut session, Command::Undo);
    edit(&mut session, Command::Undo);
    assert_eq!(session.project(), &before);
}

#[test]
fn a_copy_of_the_track_names_its_own_chains() {
    let mut session = kit();
    edit(&mut session, name(1, Some(2)));
    edit(
        &mut session,
        Command::TrackDuplicate {
            track: TRACK.into(),
        },
    );
    let copy = &session.project().tracks[TRACK];
    assert_eq!(copy.pads[0].chain, Some(copy.racks[0].chains[1].id));
    assert_ne!(copy.pads[0].chain, chains(session.project())[0]);
}

#[test]
fn a_chain_that_is_not_there_is_refused_and_nothing_changes() {
    let mut session = kit();
    let before = session.project().clone();
    for wrong in [0, 4] {
        let error = session
            .dispatch(&name(1, Some(wrong)))
            .expect_err("refused");
        assert!(
            matches!(error, CommandError::Pad(PadError::OtherRack { .. })),
            "{error}"
        );
    }
    assert_eq!(session.project(), &before);
    edit(
        &mut session,
        Command::RackRemove {
            track: Host::Track(TRACK.into()),
            rack: 1.into(),
        },
    );
    let error = session.dispatch(&name(1, Some(1))).expect_err("no rack");
    assert!(error.to_string().contains("rack-group"), "{error}");
}

/// ラックの、最初のデバイスの位置 (1 始まり)。
fn rack_front() -> usize {
    let session = Session::demo();
    let mut devices = session.project().tracks[TRACK - 1].devices.iter();
    let source = devices.position(|own| own.kind() == aoto_core::DeviceKind::Instrument);
    source.expect("a source") + 2
}

/// 答えが言うこと: 戻ったパッドの数と、(チェーンの番号, そこだけに出るパッドの数)。
fn told(session: &Session) -> (usize, Vec<(usize, usize)>) {
    let aftermath = session.aftermath();
    let own = &session.project().tracks[TRACK - 1];
    let chains: Vec<_> = own.racks.iter().flat_map(|rack| &rack.chains).collect();
    let heard = aftermath.chain_hearing.iter().map(|heard| {
        assert_eq!(heard.track, own.id);
        let at = chains.iter().position(|own| own.id == heard.chain);
        (at.expect("a chain that is there") + 1, heard.pads)
    });
    let released = aftermath.unchained_pads.iter().map(|own| own.pads).sum();
    (released, heard.collect())
}

/// はじめの 1 枚が名指ししたときと、最後の 1 枚がやめたときだけ、触っていないパッドの音の行き先が変わる。そのときだけ言う。
#[test]
fn the_answer_says_which_chains_hear_other_pads_now() {
    let track = Host::Track(TRACK.into());
    let mut session = kit();
    let mut step = |command: Command| {
        edit(&mut session, command);
        told(&session)
    };
    assert_eq!(step(name(1, Some(2))), (0, vec![(2, 1)]));
    assert_eq!(step(name(2, Some(2))), (0, vec![]));
    assert_eq!(step(name(1, None)), (0, vec![]));
    assert_eq!(step(name(2, Some(3))), (0, vec![(2, 0), (3, 1)]));
    // 1 本めは、いつも名指しのないパッドも聞く。
    assert_eq!(step(name(2, Some(1))), (0, vec![(3, 0)]));
    assert_eq!(step(name(2, Some(3))), (0, vec![(3, 1)]));
    let gone = Command::RackChainRemove {
        track,
        rack: 1.into(),
        chain: 3.into(),
    };
    assert_eq!(step(gone), (1, vec![]));
    assert_eq!(step(name(3, Some(2))), (0, vec![(2, 1)]));
    // ラックには 1 つ要る: 2 本めに挿してから、1 本めを消す。
    let first = rack_front();
    let into = Command::DeviceInsert {
        track,
        position: first + 1,
        kind: aoto_core::DeviceKind::Gain,
        chain: Some(aoto_core::ChainPlace::Within {
            rack: 1.into(),
            chain: 2.into(),
        }),
    };
    assert_eq!(step(into), (0, vec![]));
    // 1 本めが消えて、名指しされていたチェーンが 1 本めになる。
    let gone = Command::RackChainRemove {
        track,
        rack: 1.into(),
        chain: 1.into(),
    };
    assert_eq!(step(gone), (0, vec![(1, 0)]));
}

/// 名指ししたパッドが消えても、ラックの前に何か入って名指しが休んでも、言う。ほかの音源のうしろに隠れるときは言わない。
#[test]
fn removing_the_pad_or_resting_the_exits_is_told_and_hiding_them_is_not() {
    let track = Host::Track(TRACK.into());
    let mut session = kit();
    edit(&mut session, name(1, Some(2)));
    let gone = Command::PadRemove {
        track: TRACK.into(),
        pad: 1.into(),
    };
    edit(&mut session, gone);
    assert_eq!(told(&session), (0, vec![(2, 0)]));
    edit(&mut session, Command::Undo);
    assert_eq!(told(&session), (0, vec![]));

    let devices = &session.project().tracks[TRACK - 1].devices;
    let source = devices
        .iter()
        .position(|own| own.kind() == aoto_core::DeviceKind::Instrument);
    let front = Command::DeviceInsert {
        track,
        position: source.expect("a source") + 2,
        kind: aoto_core::DeviceKind::Gain,
        chain: None,
    };
    edit(&mut session, front);
    assert_eq!(told(&session), (0, vec![(2, 0)]));
    edit(&mut session, Command::Undo);

    let saw = Command::tune(
        TRACK,
        aoto_core::ParamId::Instrument,
        aoto_core::Instrument::Saw,
    );
    edit(&mut session, saw);
    assert_eq!(told(&session), (0, vec![]));
    let own = &session.project().tracks[TRACK - 1];
    assert_eq!(own.named_chains().count(), 0);
}

/// まとまりの途中で消して足し直しても、終わりが同じなら、何も言わない。
#[test]
fn a_batch_tells_only_what_is_different_at_its_end() {
    let mut session = kit();
    edit(&mut session, name(1, Some(2)));
    session
        .transact(&[name(1, None), name(2, Some(2))], None, None)
        .expect("a batch");
    assert_eq!(told(&session), (0, vec![]));
}
