//! ドラムのパッドの表と、それを書き換えるコマンド。

#![cfg(test)]

use std::cell::Cell;

use aoto_core::strategies::{edit, pads};
use aoto_core::{
    check_pads, AssetSource, Command, CommandError, EnvelopeTargetRef, Host, Identity, Instrument,
    MapTargetRef, Pad, PadError, PadRef, ParamHome, ParamId, ParamValue, SampleMode, Session,
    TrackRef, HISTORY_BYTE_BUDGET, MAX_PADS_PER_TRACK,
};
use proptest::prelude::*;
use proptest::test_runner::TestRunner;

const TRACK: TrackRef = TrackRef::Position(1);

fn session() -> Session {
    let mut session = Session::default();
    for name in ["A", "B"] {
        let name = name.to_owned();
        run(&mut session, &Command::TrackAdd { name });
    }
    for name in ["kick.wav", "snare.wav", "hat.wav"] {
        run(&mut session, &sound(name));
    }
    session
}

fn sound(name: &str) -> Command {
    let digest = [u8::try_from(name.len()).expect("short"); 32];
    Command::AssetAdd {
        source: Box::new(AssetSource {
            name: name.to_owned(),
            content: Identity::from_digest(400, digest),
            channels: 1,
            sample_rate: 48_000,
            frames: 20,
        }),
    }
}

fn run(session: &mut Session, command: &Command) {
    session
        .dispatch(command)
        .unwrap_or_else(|error| panic!("{command:?}: {error}"));
}

fn refused(session: &mut Session, command: &Command) -> CommandError {
    let before = session.clone();
    let error = session.dispatch(command).expect_err("refused");
    assert_eq!(*session, before, "{command:?}");
    error
}

fn add(note: u8, asset: Option<usize>, strengths: Option<(u8, u8)>) -> Command {
    Command::PadAdd {
        track: TRACK,
        note,
        asset: asset.map(Into::into),
        low: strengths.map(|own| own.0),
        high: strengths.map(|own| own.1),
        name: None,
    }
}

fn turn(pad: impl Into<PadRef>, param: ParamId, value: impl Into<ParamValue>) -> Command {
    Command::DeviceSetParam {
        track: Host::Track(TRACK),
        device: ParamHome::Pad { pad: pad.into() },
        param,
        value: value.into(),
    }
}

fn kit(session: &Session) -> &[Pad] {
    &session.project().tracks[0].pads
}

/// 足すと音源がドラムになり、音の名前が付き、ノートと強さの順に並ぶ。Undo 1 回で、ID まで戻る。
#[test]
fn pads_are_listed_by_note_and_strength_and_one_undo_takes_one_back() {
    let mut s = session();
    let empty = s.project().clone();
    run(&mut s, &add(38, Some(2), None));
    assert_eq!(s.project().tracks[0].instrument(), Instrument::Drums);
    run(&mut s, &Command::Undo);
    assert_eq!(*s.project(), empty);
    run(&mut s, &Command::Redo);
    run(&mut s, &add(36, Some(1), Some((81, 127))));
    run(&mut s, &add(36, None, Some((1, 80))));
    let listed: Vec<_> = kit(&s)
        .iter()
        .map(|own| (own.note, own.low, own.high, own.name.as_str()))
        .collect();
    assert_eq!(
        listed,
        [
            (36, 1, 80, ""),
            (36, 81, 127, "kick.wav"),
            (38, 1, 127, "snare.wav")
        ]
    );
    let first = &kit(&s)[0];
    assert_eq!(
        first.get(ParamId::SmpMode),
        Some(ParamValue::SampleMode(SampleMode::OneShot))
    );
    assert_eq!(first.get(ParamId::SmpRoot), Some(60.0.into()));

    // 番号は変わっても、ID は同じパッドを指す。
    let snare = kit(&s)[2].id;
    run(
        &mut s,
        &Command::PadSetKeys {
            track: TRACK,
            pad: 3.into(),
            note: 0,
            low: Some(5),
            high: None,
        },
    );
    let own = &kit(&s)[0];
    assert_eq!((own.id, own.low, own.high), (snare, 5, 127));
}

#[test]
fn what_a_table_cannot_hold_is_refused_and_changes_nothing() {
    let mut s = session();
    run(&mut s, &add(36, Some(1), Some((1, 80))));
    let taken = refused(&mut s, &add(36, None, Some((80, 127))));
    assert!(matches!(taken, CommandError::Pad(PadError::Taken { .. })));
    for wrong in [
        add(128, None, None),
        add(40, None, Some((0, 9))),
        add(40, None, Some((9, 8))),
        add(40, Some(9), None),
        turn(1, ParamId::PadPan, 1.5),
        turn(1, ParamId::PadChoke, 9.0),
        turn(1, ParamId::PadChoke, 1.5),
        turn(1, ParamId::GainDb, 0.0),
        turn(1, ParamId::Instrument, Instrument::Saw),
        turn(2, ParamId::PadPan, 0.0),
        turn(0, ParamId::PadPan, 0.0),
        Command::PadRemove {
            track: 2.into(),
            pad: 1.into(),
        },
        // パッドの値は、音源のデバイスにはない。
        Command::tune(TRACK, ParamId::PadPan, 0.0),
    ] {
        refused(&mut s, &wrong);
    }
    let on_the_master = Command::DeviceSetParam {
        track: Host::Master,
        device: ParamHome::Pad { pad: 1.into() },
        param: ParamId::PadPan,
        value: 0.0.into(),
    };
    refused(&mut s, &on_the_master);
    for note in 37..100 {
        run(&mut s, &add(note, None, None));
    }
    assert_eq!(kit(&s).len(), MAX_PADS_PER_TRACK);
    let full = refused(&mut s, &add(100, None, None));
    assert_eq!(full, CommandError::Pad(PadError::TooMany));
}

/// パッドのつまみは、音源の同じ名前の値にも、ほかのパッドにも触らない。
#[test]
fn a_knob_of_a_pad_turns_that_pad_alone() {
    let mut s = session();
    run(&mut s, &add(36, None, None));
    run(&mut s, &add(37, None, None));
    for param in Pad::params() {
        let before = s.project().clone();
        let descriptor = param.descriptor();
        let value = match descriptor.range {
            aoto_core::Range::Number { min, max, .. } if descriptor.default == min.into() => {
                ParamValue::Number(max)
            }
            aoto_core::Range::Number { min, .. } => ParamValue::Number(min),
            aoto_core::Range::Choice { choices } => {
                let now = kit(&s)[1].get(param);
                let other = choices.iter().find(|own| Some(**own) != now);
                *other.expect("another choice")
            }
        };
        run(&mut s, &turn(2, param, value));
        let mut expected = before.clone();
        expected.tracks[0].pads[1]
            .set(param, value)
            .expect("in range");
        assert_eq!(*s.project(), expected, "{param}");
        assert_ne!(*s.project(), before, "{param}");
    }
}

/// 使われている音は消せない。隠れたパッドの音も。パッドを消せば消せて、順に Undo で戻る。
#[test]
fn a_sound_of_a_pad_is_in_use_even_while_another_instrument_is_chosen() {
    let mut s = session();
    let bare = s.project().clone();
    run(&mut s, &add(36, Some(1), None));
    run(
        &mut s,
        &Command::tune(TRACK, ParamId::Instrument, Instrument::Saw),
    );
    let gone = Command::AssetRemove { asset: 1.into() };
    let error = refused(&mut s, &gone).to_string();
    assert!(error.contains("track 1 / pad 1"), "{error}");
    let removed = Command::PadRemove {
        track: TRACK,
        pad: 1.into(),
    };
    run(&mut s, &removed);
    run(&mut s, &gone);
    let last = s.project().clone();
    while s.undo_depth() > 5 {
        run(&mut s, &Command::Undo);
    }
    assert_eq!(*s.project(), bare);
    while s.dispatch(&Command::Redo).is_ok() {}
    assert_eq!(*s.project(), last);
}

/// 見えないパッドが消えた・戻ったことは、答えで言う。見えているものを消した・足したことは、言わない。
#[test]
fn what_happens_to_hidden_pads_is_said() {
    let mut s = session();
    let hide = Command::tune(TRACK, ParamId::Instrument, Instrument::Saw);
    let clear = Command::PadsClear { track: TRACK };
    run(&mut s, &add(36, None, None));
    assert_eq!(s.aftermath().returned_pads, []);
    run(&mut s, &add(37, None, None));
    assert_eq!(s.aftermath().returned_pads, []);
    run(&mut s, &hide);
    run(&mut s, &add(38, None, None));
    let [back] = s.aftermath().returned_pads[..] else {
        panic!("{:?}", s.aftermath());
    };
    assert_eq!((back.track, back.pads), (s.project().tracks[0].id, 3));
    run(&mut s, &clear);
    assert_eq!(s.aftermath().dropped_pads, []);
    run(&mut s, &Command::Undo);
    run(&mut s, &hide);
    run(&mut s, &clear);
    let [lost] = s.aftermath().dropped_pads[..] else {
        panic!("{:?}", s.aftermath());
    };
    assert_eq!(lost.pads, 3);
    run(&mut s, &Command::Undo);
    assert_eq!(s.aftermath().dropped_pads, []);
}

/// パッドは、線・LFO・マクロ・MIDI の先として書けない。デバイスなら読めるところで、わけを言って断る。
#[test]
fn nothing_drives_a_pad_over_time() {
    let param =
        |device: &str| format!(r#"{{"type":"device_param","device":{device},"param":"gain_db"}}"#);
    let commands = |device: &str| {
        let target = param(device);
        let mapped = target.replace(r#""device_param""#, r#""device_param","track":1"#);
        [
            format!(
                r#"{{"type":"envelope_set","track":1,"scene":1,"target":{target},"points":[]}}"#
            ),
            format!(
                r#"{{"type":"envelope_set","track":1,"scene":"song","target":{target},"points":[]}}"#
            ),
            format!(
                r#"{{"type":"lfo_set_depth","track":1,"lfo":1,"target":{target},"depth":0.5}}"#
            ),
            format!(
                r#"{{"type":"macro_map","track":1,"macro":{{"rack":1,"macro":1}},"device":{device},"param":"gain_db","from":null,"to":null}}"#
            ),
            format!(
                r#"{{"type":"mapping_add","source":{{"input":null,"channel":1,"control":{{"cc":1}}}},"target":{mapped}}}"#
            ),
        ]
    };
    for (device, pad) in commands("1").iter().zip(commands(r#"{"pad":1}"#)) {
        let read = serde_json::from_str::<Command>(device);
        read.unwrap_or_else(|error| panic!("{device}: {error}"));
        let error = serde_json::from_str::<Command>(&pad).expect_err("refused");
        assert!(error.to_string().contains("1-based number"), "{error}");
    }
    let line = "device_param/pad:1/smp_start".parse::<EnvelopeTargetRef>();
    let mapping = "device_param/1/pad:1/smp_start".parse::<MapTargetRef>();
    for error in [
        line.expect_err("refused").to_string(),
        mapping.expect_err("refused").to_string(),
    ] {
        assert!(
            error.contains("a pad is set with device-set-param"),
            "{error}"
        );
    }
}

/// 続けて回したつまみは、パッドと値ごとに Undo 1 回。2 つを一緒に回しても 1 回。
#[test]
fn knobs_turned_in_one_gesture_are_one_undo_step() {
    let mut s = session();
    run(&mut s, &add(36, None, None));
    run(&mut s, &add(37, None, None));
    let before = s.project().clone();
    let depth = s.undo_depth();
    for step in 1..=20u8 {
        let share = f32::from(step) / 20.0;
        let both = [
            turn(1, ParamId::SmpStart, share),
            turn(1, ParamId::PadPan, share),
        ];
        s.transact(&both, None, Some("drag")).expect("a batch");
    }
    assert_eq!(s.undo_depth(), depth + 1);
    // つまみの値と同じく、-0 は 0 として持つ。
    run(&mut s, &turn(1, ParamId::PadPan, -0.0));
    let held = kit(&s)[0]
        .get(ParamId::PadPan)
        .and_then(aoto_core::ParamValue::number);
    assert_eq!(held.map(f32::to_bits), Some(0));
    run(&mut s, &Command::Undo);
    let other = turn(2, ParamId::PadPan, 0.5);
    s.dispatch_with(&other, None, Some("drag"))
        .expect("another pad");
    assert_eq!(s.undo_depth(), depth + 2);
    run(&mut s, &Command::Undo);
    run(&mut s, &Command::Undo);
    assert_eq!(*s.project(), before);
}

/// 2 枚のノートを、まとめて入れ替える。途中だけの 1 枚は、段に残らない。
#[test]
fn a_batch_that_swaps_two_pads_goes_both_ways() {
    let mut s = session();
    run(&mut s, &add(36, Some(1), None));
    run(&mut s, &add(37, Some(2), None));
    let before = s.project().clone();
    let ids = [kit(&s)[0].id, kit(&s)[1].id];
    let to = |id: aoto_core::PadId, note| Command::PadSetKeys {
        track: TRACK,
        pad: id.into(),
        note,
        low: None,
        high: None,
    };
    let swap = [
        to(ids[0], 99),
        to(ids[1], 36),
        to(ids[0], 37),
        turn(ids[0], ParamId::PadPan, 1.0),
        add(50, Some(3), None),
        turn(3, ParamId::PadPan, 1.0),
    ];
    s.transact(&swap, None, None).expect("a swap");
    assert_eq!(s.unjoined_steps(), 0);
    assert_eq!([kit(&s)[0].id, kit(&s)[1].id], [ids[1], ids[0]]);
    let saved = serde_json::to_string(&s).expect("json");
    let mut read: Session = serde_json::from_str(&saved).expect("read back");
    read.validate_history().expect("a sound history");
    run(&mut read, &Command::Undo);
    assert_eq!(*read.project(), before);
}

/// 64 枚のつまみを回し続けても、1 回は小さいまま、履歴は上限に収まり、ファイルも開ける。
#[test]
fn a_full_kit_and_many_turns_stay_within_the_budget() {
    let mut s = session();
    for note in 0..64 {
        run(&mut s, &add(note, Some(1), None));
    }
    let (memory, depth) = (s.history_bytes(), s.undo_depth());
    let file = serde_json::to_string(&s).expect("json").len();
    let turns = 64 * 40;
    for at in 0..turns {
        let share = f32::from(u16::try_from(at / 64 + 1).expect("small")) / 100.0;
        run(&mut s, &turn(at % 64 + 1, ParamId::PadPan, share));
    }
    assert_eq!(s.undo_depth(), depth + turns);
    let each = (s.history_bytes() - memory) / turns;
    assert!(each <= 256, "メモリ: 1 回あたり {each} バイト");
    let text = serde_json::to_string(&s).expect("json");
    let each = (text.len() - file) / turns;
    assert!(each <= 256, "ファイル: 1 回あたり {each} バイト");
    assert!(s.history_bytes() <= HISTORY_BYTE_BUDGET);
    let read: Session = serde_json::from_str(&text).expect("read back");
    read.validate_history().expect("a sound history");
}

/// トラック 1 に並んでいるパッドへの、通る編集 (パッドが残っていれば)。
fn fitting() -> impl Strategy<Value = Command> {
    let name = (1usize..20, "[a-z]{1,4}").prop_map(|(pad, name)| Command::PadRename {
        track: TRACK,
        pad: pad.into(),
        name,
    });
    let pan = (1usize..20, -1.0f32..1.0).prop_map(|(pad, value)| turn(pad, ParamId::PadPan, value));
    prop_oneof![name, pan]
}

/// 何をどの順にしても、表は決まりどおりで、断られたら何も変わらず、Undo と Redo は同じ状態を通り、保存した履歴も読める。
#[test]
fn any_edits_keep_the_table_sound_and_the_history_exact() {
    let any = || prop_oneof![12 => pads(), 1 => edit()];
    // 何でもありの編集を 2 つ以上並べると、まとめて通ることは少ない。だから、たいてい通るもので挟んだものも混ぜる。
    let wrapped = (fitting(), any(), fitting()).prop_map(|(a, b, c)| vec![a, b, c]);
    let steps = prop::collection::vec(
        prop_oneof![6 => prop::collection::vec(any(), 1..4), 1 => wrapped],
        1..34,
    );
    let (passed, batches, full) = (Cell::new(0), Cell::new(0), Cell::new(0));
    let mut runner = TestRunner::new(aoto_cases::usual(160));
    let checked = runner.run(&steps, |steps| {
        let mut s = session();
        for note in 0..36 {
            run(&mut s, &add(note, Some(1), None));
        }
        let mut states = vec![s.project().clone()];
        for commands in &steps {
            let (before, depth) = (s.clone(), s.undo_depth());
            // まとめて通らなければ、1 つずつ。
            let whole = s.transact(commands, None, None);
            if whole.is_err() {
                prop_assert_eq!(&s, &before);
                for command in commands {
                    let before = s.clone();
                    if s.dispatch(command).is_err() {
                        prop_assert_eq!(&s, &before);
                    } else if s.undo_depth() > before.undo_depth() {
                        states.push(s.project().clone());
                        passed.set(passed.get() + 1);
                    }
                }
            } else if s.undo_depth() > depth {
                states.push(s.project().clone());
                batches.set(batches.get() + usize::from(commands.len() > 1));
            }
            prop_assert_eq!(s.unjoined_steps(), 0, "{:?}", commands);
            for track in &s.project().tracks {
                let sound = check_pads(track.role.has_instrument(), &track.pads);
                prop_assert_eq!(sound, Ok(()));
            }
            full.set(full.get() + usize::from(kit(&s).len() > 36));
        }
        let text = serde_json::to_string(&s).expect("json");
        let mut read: Session = serde_json::from_str(&text).expect("read back");
        prop_assert!(read.validate_history().is_ok());
        prop_assert!(read.project().validate().is_ok());
        for state in states.iter().rev().skip(1) {
            read.dispatch(&Command::Undo).expect("undo");
            prop_assert_eq!(read.project(), state);
        }
        for state in states.iter().skip(1) {
            read.dispatch(&Command::Redo).expect("redo");
            prop_assert_eq!(read.project(), state);
        }
        Ok(())
    });
    checked.expect("the property holds");
    let counts = (passed.get(), batches.get(), full.get());
    println!("passed, batches, full = {counts:?}");
    assert!(
        counts.0 > 500 && counts.1 > 50 && counts.2 > 50,
        "{counts:?}"
    );
}
