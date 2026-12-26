//! サンプラーの音の選択: 選ぶ・外す・取り消す・使っているアセットを守る。

#![cfg(test)]

use aoto_core::{
    AssetId, AssetSource, Command, CommandError, Host, Identity, Instrument, Location, ParamId,
    Session,
};

fn asset(n: u8) -> Command {
    Command::AssetAdd {
        source: Box::new(AssetSource {
            name: format!("{n}.wav"),
            content: Identity::from_digest(100, [n; 32]),
            channels: 1,
            sample_rate: 48_000,
            frames: 28,
        }),
    }
}

fn run(session: &mut Session, command: Command) {
    let done = session.dispatch(&command);
    done.unwrap_or_else(|error| panic!("{command:?}: {error}"));
}

/// トラック 2 本 (うち 1 つはリターン) と、アセット 2 つ。
fn studio() -> (Session, [AssetId; 2]) {
    let mut session = Session::default();
    let named = |name: &str| name.to_owned();
    run(&mut session, Command::TrackAdd { name: named("T") });
    run(&mut session, Command::ReturnAdd { name: named("R") });
    run(&mut session, asset(1));
    run(&mut session, asset(2));
    let assets = &session.project().assets;
    let ids = [assets[0].id, assets[1].id];
    (session, ids)
}

fn choose(track: usize, asset: AssetId) -> Command {
    Command::TrackSetSample {
        track: track.into(),
        asset: asset.into(),
    }
}

fn sounding(session: &Session) -> (Instrument, Option<AssetId>) {
    let track = &session.project().tracks[0];
    (track.instrument(), track.sample())
}

#[test]
fn choosing_a_sample_is_one_undo_step_that_also_chooses_the_sampler() {
    let (mut session, [first, second]) = studio();
    run(
        &mut session,
        Command::tune(1, ParamId::Instrument, Instrument::Kick),
    );
    let before = session.project().clone();
    run(&mut session, choose(1, first));
    assert_eq!(sounding(&session), (Instrument::Sampler, Some(first)));
    run(&mut session, choose(1, second));
    assert_eq!(sounding(&session), (Instrument::Sampler, Some(second)));
    run(&mut session, Command::Undo);
    assert_eq!(sounding(&session), (Instrument::Sampler, Some(first)));
    run(&mut session, Command::Undo);
    assert_eq!(session.project(), &before);
    run(&mut session, Command::Redo);
    assert_eq!(sounding(&session), (Instrument::Sampler, Some(first)));
    // 外しても、サンプラーのまま。
    run(&mut session, Command::TrackClearSample { track: 1.into() });
    assert_eq!(sounding(&session), (Instrument::Sampler, None));
    run(&mut session, Command::Undo);
    assert_eq!(sounding(&session), (Instrument::Sampler, Some(first)));
}

#[test]
fn a_used_asset_cannot_be_removed_even_while_another_instrument_is_chosen() {
    let (mut session, [first, second]) = studio();
    run(&mut session, choose(1, first));
    let remove = |asset: AssetId| Command::AssetRemove {
        asset: asset.into(),
    };
    let refused = Err(CommandError::AssetInUse {
        asset: first,
        by: Location::Device {
            track: Host::Track(1),
            device: 1,
        },
    });
    assert_eq!(session.dispatch(&remove(first)), refused);
    // ほかの音源にしても、選んだ音は覚えている。鳴らないので、読み込みには要らない。
    run(
        &mut session,
        Command::tune(1, ParamId::Instrument, Instrument::Saw),
    );
    assert_eq!(sounding(&session), (Instrument::Saw, None));
    assert_eq!(session.dispatch(&remove(first)), refused);
    run(
        &mut session,
        Command::tune(1, ParamId::Instrument, Instrument::Sampler),
    );
    assert_eq!(sounding(&session), (Instrument::Sampler, Some(first)));
    run(&mut session, remove(second));
    // トラックごと消えれば、もう誰も使っていない。戻せば、また使っている。
    run(&mut session, Command::TrackRemove { track: 1.into() });
    run(&mut session, remove(first));
    run(&mut session, Command::Undo);
    run(&mut session, Command::Undo);
    assert_eq!(sounding(&session), (Instrument::Sampler, Some(first)));
    assert_eq!(session.dispatch(&remove(first)), refused);
}

#[test]
fn a_bus_a_missing_track_and_a_missing_asset_are_refused_and_change_nothing() {
    let (mut session, [first, _]) = studio();
    let before = session.clone();
    let clear = |track: usize| Command::TrackClearSample {
        track: track.into(),
    };
    for command in [
        choose(2, first),
        choose(3, first),
        Command::TrackSetSample {
            track: 1.into(),
            asset: 3.into(),
        },
        clear(2),
        clear(3),
    ] {
        session.dispatch(&command).expect_err("refused");
        assert_eq!(session, before, "{command:?}");
    }
}
