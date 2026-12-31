//! ウェーブテーブルの表にする音: 長さの決まりと、選ぶ・外す・戻す・替える。

#![cfg(test)]

use aoto_core::{
    AssetSlot, AssetSource, Command, CommandError, Identity, Instrument, Need, ParamId, Session,
    ValueError, WaveTable, MAX_TABLE_CYCLES, SHORTEST_TABLE_FRAMES, TABLE_CYCLE_FRAMES,
};

const LONGEST: u64 = MAX_TABLE_CYCLES * TABLE_CYCLE_FRAMES;

fn source(digest: u8, frames: u64) -> AssetSource {
    AssetSource {
        name: "table.wav".to_owned(),
        content: Identity::from_digest(1 << 30, [digest; 32]),
        channels: 1,
        sample_rate: 44_100,
        frames,
    }
}

/// 音源のあるトラック 1 つと、長さ `lengths` のアセット。
fn session(lengths: &[u64]) -> Session {
    let mut session = Session::default();
    let track = Command::TrackAdd {
        name: "T".to_owned(),
    };
    session.dispatch(&track).expect("a track");
    for (digest, frames) in (1..).zip(lengths) {
        let source = Box::new(source(digest, *frames));
        let add = Command::AssetAdd { source };
        session.dispatch(&add).expect("an asset");
    }
    session
}

fn choose(asset: usize) -> Command {
    Command::TrackSetTable {
        track: 1.into(),
        asset: asset.into(),
    }
}

const CLEAR: Command = Command::TrackClearTable {
    track: aoto_core::Ref::Position(1),
};

fn heard(session: &Session) -> (Instrument, Vec<Need>) {
    let track = &session.project().tracks[0];
    (track.instrument(), track.played().collect())
}

/// 長さだけで、周期の数か、なる長さのうち、いちばん近いものが決まる。言った長さは、どれも通る。
#[test]
fn the_length_alone_says_how_many_cycles_there_are() {
    let cycles = |frames| source(1, frames).cycles();
    for (frames, found) in [
        (SHORTEST_TABLE_FRAMES, 1),
        (600, 1),
        (TABLE_CYCLE_FRAMES - 1, 1),
        (TABLE_CYCLE_FRAMES, 1),
        (2 * TABLE_CYCLE_FRAMES, 2),
        (LONGEST, MAX_TABLE_CYCLES),
    ] {
        assert_eq!(cycles(frames), Ok(found), "{frames}");
    }
    for (found, below, above) in [
        (1, None, Some(16)),
        (15, None, Some(16)),
        (2_049, Some(2_048), Some(4_096)),
        (48_000, Some(47_104), Some(49_152)),
        (LONGEST - 1, Some(LONGEST - 2_048), Some(LONGEST)),
        (LONGEST + 1, Some(LONGEST), None),
        (LONGEST + 2_048, Some(LONGEST), None),
        (u64::MAX, Some(LONGEST), None),
    ] {
        let why = ValueError::TableFrames {
            found,
            below,
            above,
        };
        assert_eq!(cycles(found), Err(why));
        for near in [below, above].into_iter().flatten() {
            assert!(cycles(near).is_ok(), "{near}");
        }
    }
    let said = cycles(48_000).expect_err("a loop").to_string();
    assert!(
        said.ends_with(
            "has 48000 frames. Cut or pad it to 47104 or 49152 frames in another program, or cut waves out of it with `aoto table-cut`"
        ),
        "{said}"
    );
}

/// 選ぶと、音源も表も替わって、鳴る。Undo 1 回で、全部が戻る。ほかの表を選んでも、音は覚えている。
#[test]
fn choosing_a_table_is_one_step_and_is_remembered() {
    let mut own = session(&[4_096, 600]);
    let before = own.project().clone();
    own.dispatch(&choose(1)).expect("chosen");
    let first = own.project().assets[0].id;
    assert_eq!(
        heard(&own),
        (Instrument::Wavetable, vec![Need::Table(first)])
    );
    let chosen = own.project().clone();
    own.dispatch(&Command::Undo).expect("undo");
    assert_eq!(*own.project(), before);
    own.dispatch(&Command::Redo).expect("redo");
    assert_eq!(*own.project(), chosen);

    let tune = |param, value: aoto_core::ParamValue| Command::tune(1, param, value);
    own.dispatch(&tune(ParamId::WtTable, WaveTable::Comb.into()))
        .expect("a table of aoto");
    assert_eq!(heard(&own), (Instrument::Wavetable, vec![]));
    let remove = Command::AssetRemove { asset: 1.into() };
    assert!(matches!(
        own.dispatch(&remove),
        Err(CommandError::AssetInUse { .. })
    ));
    own.dispatch(&tune(ParamId::WtTable, WaveTable::Own.into()))
        .expect("back");
    assert_eq!(heard(&own).1, [Need::Table(first)]);
    own.dispatch(&tune(ParamId::Instrument, Instrument::Saw.into()))
        .expect("a saw");
    assert_eq!(heard(&own).1, []);

    // 外すのは音だけ。音源も、表の選び方も、そのまま。
    own.dispatch(&choose(2)).expect("another");
    own.dispatch(&CLEAR).expect("cleared");
    assert_eq!(heard(&own), (Instrument::Wavetable, vec![]));
    let settings = &own.project().tracks[0].source().expect("a source").settings;
    assert_eq!(settings.asset(AssetSlot::Table), None);
    assert_eq!(settings.get(ParamId::WtTable), Some(WaveTable::Own.into()));
    own.dispatch(&remove).expect("free now");
}

/// 長さの合わない音は、選べない。選んだ音の中身を、合わないものに替えることもできない。断ったら、何も変わらない。
#[test]
fn a_sound_of_a_wrong_length_never_gets_under_a_table() {
    let mut own = session(&[48_000, 4_096]);
    let refused = |own: &mut Session, command: &Command| {
        let before = own.clone();
        let why = own.dispatch(command).expect_err("a wrong length");
        assert!(
            matches!(
                why,
                CommandError::InvalidValue(ValueError::TableFrames { .. })
            ),
            "{why:?}"
        );
        assert_eq!(own.project(), before.project());
        assert_eq!(own.undo_depth(), before.undo_depth());
    };
    refused(&mut own, &choose(1));
    let swap = |frames| Command::AssetReplace {
        asset: 2.into(),
        source: Box::new(source(9, frames)),
    };
    // 使っていなければ、何に替えてもよい。
    own.dispatch(&swap(999_999)).expect("not a table yet");
    own.dispatch(&swap(8_192)).expect("not a table yet");
    own.dispatch(&choose(2)).expect("chosen");
    refused(&mut own, &swap(48_000));
    own.dispatch(&swap(2_048)).expect("a table of one cycle");
    // 覚えているだけの表でも、同じ。
    own.dispatch(&Command::tune(1, ParamId::Instrument, Instrument::Kick))
        .expect("a kick");
    refused(&mut own, &swap(48_000));

    // ファイルから来たものも、同じ決まりで断る。
    let mut broken = own.project().clone();
    broken.assets[1].source = source(9, 48_000);
    let why = broken.validate().expect_err("a wrong length").to_string();
    assert!(why.contains("48000 frames"), "{why}");
}

/// どの場所に選んだアセットも、使われているあいだは消せない。トラックごと写しても、消して戻しても、選んだまま。外せば消せて、
/// 全部取り消せば、もとに戻る。
#[test]
fn every_slot_holds_its_asset() {
    for slot in AssetSlot::ALL {
        let (choose, clear) = match slot {
            AssetSlot::Sample => (
                Command::TrackSetSample {
                    track: 1.into(),
                    asset: 1.into(),
                },
                Command::TrackClearSample { track: 1.into() },
            ),
            AssetSlot::Table => (choose(1), CLEAR),
        };
        let mut own = session(&[4_096]);
        let bare = own.project().clone();
        let id = bare.assets[0].id;
        let held = |own: &Session, track: usize| {
            let settings = &own.project().tracks[track].devices[0].settings;
            settings.assets().collect::<Vec<_>>()
        };
        let run = |own: &mut Session, command: &Command| {
            own.dispatch(command).expect("a command");
        };
        let remove = Command::AssetRemove { asset: 1.into() };
        let kept = |own: &mut Session| {
            let before = own.project().clone();
            let error = own.dispatch(&remove).expect_err("in use");
            assert!(
                matches!(error, CommandError::AssetInUse { asset, .. } if asset == id),
                "{slot:?}: {error}"
            );
            assert_eq!(*own.project(), before);
        };

        run(&mut own, &choose);
        assert_eq!(held(&own, 0), [(slot, id)]);
        kept(&mut own);
        run(&mut own, &Command::TrackDuplicate { track: 1.into() });
        assert_eq!(held(&own, 1), [(slot, id)], "a copy");
        run(&mut own, &clear);
        // 写しが、まだ使っている。
        kept(&mut own);
        let both = own.project().clone();
        run(&mut own, &Command::TrackRemove { track: 2.into() });
        run(&mut own, &Command::Undo);
        assert_eq!(*own.project(), both, "a track that came back");
        run(&mut own, &Command::TrackRemove { track: 2.into() });
        run(&mut own, &remove);
        assert_eq!(own.project().assets, []);
        // 選ぶ、写す、外す、トラックを消す、アセットを消す。
        for _ in 0..5 {
            run(&mut own, &Command::Undo);
        }
        assert_eq!(*own.project(), bare, "{slot:?}");
    }
}
