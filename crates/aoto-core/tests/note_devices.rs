//! ノートを加工するデバイスの決まり: チェーンの中の場所と、値。
//!
//! 並びの決まりは「ノートのデバイス → 音源 → エフェクト」。通ったコマンドのあとは、いつもこの順で、崩すコマンドは型のあるエラーで
//! 断って何も変えない。ここの期待値は、並べてみた結果が順になっているかだけで決める (エンジンや `devices` の計算を使わない)。

#![cfg(test)]

use std::collections::BTreeSet;

use aoto_core::{
    AssetSlot, ChainError, ChainPart, Command, CommandError, DelaySync, Device, DeviceKind, Host,
    ParamId, Range, ScaleRoot, ScaleType, Session, Track, MAX_EFFECTS_PER_TRACK,
};
use proptest::prelude::*;

const NOTES: [DeviceKind; 3] = [
    DeviceKind::Scale,
    DeviceKind::Chord,
    DeviceKind::Arpeggiator,
];

fn run(session: &mut Session, command: &Command) {
    session
        .dispatch(command)
        .unwrap_or_else(|error| panic!("{command:?}: {error}"));
}

fn one_track() -> Session {
    let mut session = Session::default();
    let name = "x".to_owned();
    run(&mut session, &Command::TrackAdd { name });
    session
}

fn insert(track: usize, position: usize, kind: DeviceKind) -> Command {
    Command::DeviceInsert {
        track: track.into(),
        position,
        kind,
        chain: None,
    }
}

fn kinds(session: &Session, track: usize) -> Vec<DeviceKind> {
    let devices = &session.project().tracks[track].devices;
    devices.iter().map(Device::kind).collect()
}

/// 期待値: 0 がノート、1 が音源、2 がエフェクト。並べて、下がるところがなければよい。
fn place(kind: DeviceKind) -> u8 {
    match kind {
        DeviceKind::Scale | DeviceKind::Chord | DeviceKind::Arpeggiator => 0,
        DeviceKind::Instrument => 1,
        _ => 2,
    }
}

fn in_order(kinds: &[DeviceKind]) -> bool {
    kinds.is_sorted_by_key(|kind| place(*kind))
}

fn refused(session: &mut Session, command: &Command) -> CommandError {
    let before = serde_json::to_string(session).expect("json");
    let error = session.dispatch(command).expect_err("must be refused");
    assert_eq!(serde_json::to_string(session).expect("json"), before);
    error
}

#[test]
fn note_devices_live_before_the_instrument_and_effects_after_it() {
    let mut session = one_track();
    run(&mut session, &insert(1, 1, DeviceKind::Arpeggiator));
    run(&mut session, &insert(1, 1, DeviceKind::Chord));
    run(&mut session, &insert(1, 2, DeviceKind::Scale));
    let start = [
        DeviceKind::Chord,
        DeviceKind::Scale,
        DeviceKind::Arpeggiator,
        DeviceKind::Instrument,
    ];
    assert_eq!(kinds(&session, 0)[..4], start);
    let track: &Track = &session.project().tracks[0];
    assert_eq!(track.part(ChainPart::Notes).len(), 3);
    assert_eq!(
        track.source().map(Device::kind),
        Some(DeviceKind::Instrument)
    );
    assert_eq!(track.part(ChainPart::Audio).len(), 4);

    let notes = |position, last| {
        CommandError::Chain(ChainError::NoSuchNotePosition {
            position,
            first: 1,
            last,
        })
    };
    let effects = |position, last| {
        CommandError::Chain(ChainError::NoSuchPosition {
            position,
            first: 5,
            last,
        })
    };
    let shift = |device: usize, position| Command::DeviceMove {
        track: 1.into(),
        device: device.into(),
        position,
        chain: None,
    };
    for (command, error) in [
        (insert(1, 5, DeviceKind::Chord), notes(5, 4)),
        (insert(1, 0, DeviceKind::Chord), notes(0, 4)),
        (insert(1, 4, DeviceKind::Gain), effects(4, 9)),
        (shift(1, 4), notes(4, 3)),
        (shift(5, 4), effects(4, 8)),
        (
            insert(1, 4, DeviceKind::Instrument),
            CommandError::Chain(ChainError::InstrumentIsFixed),
        ),
        (
            shift(4, 1),
            CommandError::Chain(ChainError::InstrumentIsFixed),
        ),
    ] {
        assert_eq!(refused(&mut session, &command), error, "{command:?}");
    }
    // オーディオトラック・リターン・グループは、ノートを鳴らさない。
    let name = "x".to_owned();
    run(&mut session, &Command::ReturnAdd { name });
    let name = "x".to_owned();
    run(&mut session, &Command::GroupAdd { name });
    let name = "x".to_owned();
    run(&mut session, &Command::AudioTrackAdd { name });
    for track in [2, 3, 4] {
        for kind in [
            DeviceKind::Scale,
            DeviceKind::Chord,
            DeviceKind::Arpeggiator,
        ] {
            let error = refused(&mut session, &insert(track, 1, kind));
            assert_eq!(error, CommandError::Chain(ChainError::NoPlaceForNotes));
        }
    }
    // マスターも。ほかのデバイスがあっても、どこにも置けない。
    let on_master = |position, kind| Command::DeviceInsert {
        track: Host::Master,
        position,
        kind,
        chain: None,
    };
    run(&mut session, &on_master(1, DeviceKind::Limiter));
    for position in 0..=3 {
        for kind in [
            DeviceKind::Scale,
            DeviceKind::Chord,
            DeviceKind::Arpeggiator,
        ] {
            let error = refused(&mut session, &on_master(position, kind));
            assert_eq!(error, CommandError::Chain(ChainError::NoPlaceForNotes));
        }
    }
}

/// 上限は、ノートのデバイスとエフェクトの合計。
#[test]
fn note_devices_and_effects_share_one_limit() {
    let mut session = one_track();
    while kinds(&session, 0).len() <= MAX_EFFECTS_PER_TRACK {
        run(&mut session, &insert(1, 1, DeviceKind::Arpeggiator));
    }
    for (position, kind) in [(1, DeviceKind::Scale), (16, DeviceKind::Gain)] {
        let error = refused(&mut session, &insert(1, position, kind));
        assert_eq!(error, CommandError::Chain(ChainError::Full));
    }
}

/// 音源を指すほかの操作 (サンプルを選ぶ) は、音源がどこにあっても、音源に効く。
#[test]
fn the_sample_of_a_track_follows_the_instrument_behind_note_devices() {
    let mut session = one_track();
    let source = aoto_core::AssetSource {
        name: "s".to_owned(),
        content: aoto_core::Identity::from_digest(100, [7; 32]),
        channels: 1,
        sample_rate: 48_000,
        frames: 10,
    };
    run(
        &mut session,
        &Command::AssetAdd {
            source: Box::new(source),
        },
    );
    run(&mut session, &insert(1, 1, DeviceKind::Chord));
    let set = Command::TrackSetSample {
        track: 1.into(),
        asset: 1.into(),
    };
    run(&mut session, &set);
    let track = &session.project().tracks[0];
    assert!(track.sample().is_some());
    assert_eq!(
        track
            .source()
            .and_then(|device| device.settings.asset(AssetSlot::Sample)),
        track.sample()
    );
}

/// スケールは、どれも主音から始まる、オクターブの中の小さい順の音。半音の全部は 1 つだけ。
#[test]
fn every_scale_is_an_ordered_set_within_an_octave() {
    let mut seen = BTreeSet::new();
    for scale in ScaleType::ALL {
        let degrees = scale.degrees();
        assert_eq!(degrees.first(), Some(&0), "{scale:?}");
        assert!(degrees.is_sorted_by(|a, b| a < b), "{scale:?}");
        assert!(degrees.iter().all(|degree| *degree < 12), "{scale:?}");
        assert!(seen.insert(degrees), "{scale:?} は、ほかと同じ音です");
    }
    // 知っている音階と、1 つずつ突き合わせる。
    assert_eq!(ScaleType::Major.degrees(), [0, 2, 4, 5, 7, 9, 11]);
    assert_eq!(ScaleType::Minor.degrees(), [0, 2, 3, 5, 7, 8, 10]);
    assert_eq!(ScaleType::HarmonicMinor.degrees(), [0, 2, 3, 5, 7, 8, 11]);
    assert_eq!(ScaleType::MelodicMinor.degrees(), [0, 2, 3, 5, 7, 9, 11]);
    // 教会旋法は、長音階を途中の音から始めたもの。
    let modes = [
        (1, ScaleType::Dorian),
        (2, ScaleType::Phrygian),
        (3, ScaleType::Lydian),
        (4, ScaleType::Mixolydian),
        (5, ScaleType::Minor),
        (6, ScaleType::Locrian),
    ];
    let major = ScaleType::Major.degrees();
    for (from, mode) in modes {
        let mut turned: Vec<u8> = (0..7)
            .map(|step| (major[(from + step) % 7] + 12 - major[from]) % 12)
            .collect();
        turned.sort_unstable();
        assert_eq!(mode.degrees(), turned, "{mode:?}");
    }
    for (semitones, root) in (0u8..).zip(ScaleRoot::ALL) {
        assert_eq!(root.semitones(), semitones);
    }
}

/// アルペジエーターの速さは、拍に合う長さだけ (`free` は選べない)。
#[test]
fn an_arpeggio_always_has_a_length_in_beats() {
    let Range::Choice { choices } = ParamId::ArpRate.descriptor().range else {
        panic!("a choice");
    };
    assert_eq!(choices.len() + 1, DelaySync::ALL.len());
    assert!(!choices.contains(&DelaySync::Free.into()));
    let mut session = one_track();
    run(&mut session, &insert(1, 1, DeviceKind::Arpeggiator));
    refused(
        &mut session,
        &Command::DeviceSetParam {
            track: 1.into(),
            device: 1.into(),
            param: ParamId::ArpRate,
            value: DelaySync::Free.into(),
        },
    );
}

#[derive(Debug, Clone)]
enum Edit {
    Insert(usize, DeviceKind),
    Move(usize, usize),
    Remove(usize),
}

fn edits() -> impl Strategy<Value = Vec<Edit>> {
    let kind = prop_oneof![
        3 => prop::sample::select(NOTES.to_vec()),
        2 => prop::sample::select(vec![DeviceKind::Gain, DeviceKind::Eq]),
        1 => Just(DeviceKind::Instrument),
    ];
    prop::collection::vec(
        prop_oneof![
            4 => (0usize..18, kind).prop_map(|(position, kind)| Edit::Insert(position, kind)),
            4 => (0usize..18, 0usize..18).prop_map(|(from, to)| Edit::Move(from, to)),
            1 => (0usize..18).prop_map(Edit::Remove),
        ],
        1..30,
    )
}

proptest! {
    #![proptest_config(aoto_cases::usual(256))]

    /// どの編集も、並べた結果が順になっていれば通り、なっていなければ断る。取り消しとやり直しは、同じ並びに戻る。
    #[test]
    fn an_edit_passes_exactly_when_the_result_is_in_order(edits in edits()) {
        let mut session = one_track();
        for edit in edits {
            let before = kinds(&session, 0);
            let mut after = before.clone();
            let command = match edit {
                Edit::Insert(position, kind) => {
                    if (1..=after.len() + 1).contains(&position) {
                        after.insert(position - 1, kind);
                    } else {
                        after.clear();
                    }
                    insert(1, position, kind)
                }
                Edit::Move(from, to) => {
                    let known = 1..=after.len();
                    if known.contains(&from) && known.contains(&to) && before[from - 1] != DeviceKind::Instrument {
                        let moved = after.remove(from - 1);
                        after.insert(to - 1, moved);
                    } else {
                        after.clear();
                    }
                    Command::DeviceMove { track: 1.into(), device: from.into(), position: to, chain: None }
                }
                Edit::Remove(at) => {
                    if (1..=after.len()).contains(&at) && before[at - 1] != DeviceKind::Instrument {
                        after.remove(at - 1);
                    } else {
                        after.clear();
                    }
                    Command::DeviceRemove { track: 1.into(), device: at.into() }
                }
            };
            let one = after.iter().filter(|kind| **kind == DeviceKind::Instrument).count() == 1;
            let legal = one && in_order(&after) && after.len() <= MAX_EFFECTS_PER_TRACK + 1;
            let ids: Vec<_> = session.project().tracks[0].devices.iter().map(|d| d.id).collect();
            prop_assert_eq!(session.dispatch(&command).is_ok(), legal, "{:?} {:?}", command, before);
            if !legal {
                prop_assert_eq!(kinds(&session, 0), before);
                continue;
            }
            prop_assert_eq!(&kinds(&session, 0), &after);
            if before == after {
                continue;
            }
            let new: Vec<_> = session.project().tracks[0].devices.iter().map(|d| d.id).collect();
            session.dispatch(&Command::Undo).expect("undo");
            prop_assert_eq!(session.project().tracks[0].devices.iter().map(|d| d.id).collect::<Vec<_>>(), ids);
            session.dispatch(&Command::Redo).expect("redo");
            prop_assert_eq!(session.project().tracks[0].devices.iter().map(|d| d.id).collect::<Vec<_>>(), new);
        }
    }

    /// ファイルから来たチェーンも、同じ決まりで断る。
    #[test]
    fn a_loaded_chain_is_checked_by_the_same_rule(
        picked in prop::collection::vec(prop::sample::select(vec![
            DeviceKind::Instrument, DeviceKind::Scale, DeviceKind::Arpeggiator, DeviceKind::Gain,
        ]), 0..=5),
    ) {
        let session = one_track();
        let mut project = session.project().clone();
        let known: Vec<_> = project.tracks[0].devices.iter().map(|own| own.id).collect();
        project.tracks[0].devices = known
            .iter()
            .zip(&picked)
            .map(|(id, kind)| Device::new(*id, *kind))
            .collect();
        let one = picked.iter().filter(|kind| **kind == DeviceKind::Instrument).count() == 1;
        prop_assert_eq!(project.validate().is_ok(), one && in_order(&picked), "{:?}", picked);
    }
}
