//! MIDI の割り当て: 値の読み方、指す先と一緒に消えて一緒に戻ること、断ること。

#![cfg(test)]

use aoto_core::strategies::{any_command, any_value, mapping, param_value, routing};
use aoto_core::{
    control_of, share_of, ChainPart, ChainPlace, Command, CommandError, DeviceKind, HostRef,
    Instrument, MacroRef, MapControl, MapSource, MapTargetRef, Mapping, MidiMessage, MixParam,
    PadUse, ParamId, ParamValue, Project, Range, Session, MAX_MAPPINGS,
};
use proptest::prelude::*;

/// 先のいまの値の、範囲の中の位置。
fn place_now(mapping: &Mapping, project: &Project) -> Option<f64> {
    mapping.place(mapping.current(project)?)
}

fn cc(number: u8) -> MapSource {
    format!("1/cc/{number}").parse().expect("source")
}

fn target(text: &str) -> MapTargetRef {
    text.parse()
        .unwrap_or_else(|error| panic!("{text}: {error}"))
}

fn map(session: &mut Session, source: &str, to: &str) -> Result<(), CommandError> {
    session.dispatch(&Command::MappingAdd {
        source: source.parse().expect("source"),
        target: target(to),
    })
}

fn last(session: &Session) -> &Mapping {
    session.project().mappings.last().expect("mapping")
}

/// デモに、リターンと、そこへのセンドを足したもの。リターンは 7 番め。
fn with_return() -> Session {
    let mut session = Session::demo();
    let name = "Space".to_owned();
    session
        .dispatch(&Command::ReturnAdd { name })
        .expect("return");
    let (track, to, level_db) = (1.into(), 7.into(), -6.0);
    let send = Command::SendSet {
        track,
        to,
        level_db,
    };
    session.dispatch(&send).expect("send");
    session
}

/// オーディオトラックは、クリップの起動と停止を割り当てられる。アームは、コマンドと同じく断る。
#[test]
fn an_audio_track_maps_its_clips_but_not_the_arm() {
    let mut session = Session::demo();
    let name = "Loops".to_owned();
    session
        .dispatch(&Command::AudioTrackAdd { name })
        .expect("audio track");
    let last = session.project().tracks.len();
    map(&mut session, "1/note/36", &format!("clip_launch/{last}/1")).expect("launch");
    map(&mut session, "1/note/37", &format!("track_stop/{last}")).expect("stop");
    let before = session.project().clone();
    let refused = map(&mut session, "1/note/38", &format!("track_arm/{last}"));
    assert!(refused.is_err(), "{refused:?}");
    assert_eq!(session.project(), &before);
}

#[test]
fn seven_bits_reach_both_ends_and_the_exact_middle() {
    let mut session = Session::demo();
    map(&mut session, "1/cc/10", "track_mix/1/pan").expect("map");
    let mapping = last(&session);
    let at = |value: u8| mapping.value_at(value).and_then(ParamValue::number);
    assert_eq!((at(0), at(64), at(127)), (Some(-1.0), Some(0.0), Some(1.0)));
    assert_eq!((share_of(0), share_of(64), share_of(127)), (0.0, 0.5, 1.0));
    assert!((0..127).all(|value| share_of(value) < share_of(value + 1)));
    // 周波数は対数: 真ん中は、相乗平均。
    map(&mut session, "1/cc/74", "device_param/1/4/cutoff_hz").expect("map");
    let mapping = last(&session);
    let range = mapping.range.expect("range");
    let middle = mapping
        .value_at(64)
        .and_then(ParamValue::number)
        .expect("number");
    assert!(
        (middle - (range.from * range.to).sqrt()).abs() < 0.1,
        "{middle}"
    );
    // 選択肢は、順に 1 つずつ。
    map(&mut session, "1/cc/75", "device_param/1/1/instrument").expect("map");
    let mapping = last(&session);
    let mut seen: Vec<ParamValue> = (0..=127)
        .filter_map(|value| mapping.value_at(value))
        .collect();
    assert_eq!(seen.len(), 128);
    seen.dedup();
    assert_eq!(seen.len(), Instrument::ALL.len());
}

proptest! {
    #![proptest_config(aoto_cases::usual(512))]

    /// どのパラメータの、どの範囲でも: 値はコマンドが通すもので、範囲から出ず、並びは範囲の向きのまま。
    #[test]
    fn every_value_of_a_mapped_dial_is_one_the_command_accepts(
        (param, ends) in any_value::<ParamId>().prop_filter("a pad has it", |param| param.descriptor().pads != PadUse::Only).prop_flat_map(|param| {
            (Just(param), (param_value(param), param_value(param)))
        }),
        narrow in any::<bool>(),
    ) {
        let mut session = Session::demo();
        let chain = &session.project().tracks[0].devices;
        let found = chain.iter().position(|device| device.kind() == param.device());
        let kind = param.device();
        let place = if kind.part() == ChainPart::Notes { 1 } else { 2 };
        let home = found.map_or(place, |index| index + 1);
        if found.is_none() {
            session.dispatch(&Command::DeviceInsert { track: 1.into(), position: place, kind, chain: None }).expect("insert");
        }
        map(&mut session, "1/cc/7", &format!("device_param/1/{home}/{param}")).expect("map");
        if let (true, (ParamValue::Number(from), ParamValue::Number(to))) = (narrow, ends) {
            // 範囲の外は断られる。そのときは、すべての範囲のまま。
            let _ = session.dispatch(&Command::MappingSetRange { mapping: 1.into(), from, to });
        }
        let mapping = last(&session).clone();
        let range = mapping.range.expect("range");
        let mut before: Option<f64> = None;
        for value in 0..=127 {
            let found = mapping.value_at(value).expect("value");
            session.dispatch(&mapping.set(found).expect("command")).expect("accepted");
            prop_assert_eq!(mapping.current(session.project()), Some(found));
            let place = place_now(&mapping, session.project()).expect("place");
            prop_assert!((0.0..=1.0).contains(&place));
            if let ParamValue::Number(number) = found {
                prop_assert!(number >= range.from.min(range.to) && number <= range.from.max(range.to));
            }
            if range.from.to_bits() != range.to.to_bits() {
                // 位置に戻すと、並びは値の並びのまま (丸めたぶんは、同じ位置に留まる)。
                prop_assert!(before.is_none_or(|before| before <= place + 1e-6), "{value}: {place}");
            }
            before = Some(place);
        }
    }

    /// 足す・消す・戻すをどの順にしても、割り当ては、あるものだけを指す。履歴は、端から端まで読み直せる。
    #[test]
    fn mappings_and_their_targets_come_and_go_together(
        commands in prop::collection::vec(
            prop_oneof![3 => mapping(), 2 => routing(), 2 => any_command()], 1..60),
    ) {
        let mut session = with_return();
        for command in &commands {
            let _ = session.dispatch(command);
            session.project().validate().map_err(|error| TestCaseError::fail(format!("{command:?}: {error}")))?;
        }
        session.validate_history().map_err(|error| TestCaseError::fail(error.to_string()))?;
        while session.dispatch(&Command::Undo).is_ok() {
            prop_assert!(session.project().validate().is_ok());
        }
    }
}

/// パラメータの表にあるものは、どのデバイスのものも割り当てられ、範囲は表のとおり。表にないものは、理由を添えて断る。
#[test]
fn every_parameter_in_the_table_can_be_mapped_and_nothing_else_of_a_device() {
    for param in ParamId::all() {
        let mut session = Session::demo();
        // パッドだけが持つ値は、デバイスにはない。
        if param.descriptor().pads == PadUse::Only {
            let target = format!("device_param/1/1/{param}");
            let refused = map(&mut session, "1/cc/7", &target).expect_err("refused");
            assert!(refused.to_string().contains("has no parameter"), "{param}");
            continue;
        }
        let kind = param.device();
        let position = if kind.part() == ChainPart::Notes {
            1
        } else {
            2
        };
        let insert = Command::DeviceInsert {
            track: 1.into(),
            position,
            kind,
            chain: None,
        };
        let home = match session.dispatch(&insert) {
            Ok(()) => position,
            // 音源は、はじめから先頭にある。
            Err(_) => 1,
        };
        map(
            &mut session,
            "1/cc/7",
            &format!("device_param/1/{home}/{param}"),
        )
        .unwrap_or_else(|error| panic!("{param}: {error}"));
        let mapping = last(&session);
        let ends = [mapping.value_at(0), mapping.value_at(127)];
        let expected = match param.descriptor().range {
            Range::Number { min, max, .. } => [min, max].map(ParamValue::Number),
            Range::Choice { choices } => {
                [choices.first(), choices.last()].map(|choice| *choice.expect("a choice"))
            }
        };
        assert_eq!(ends, expected.map(Some), "{param}");
    }
    for name in ["key", "sample"] {
        let refused = format!("device_param/1/2/{name}").parse::<MapTargetRef>();
        let reason = refused.expect_err("refused").to_string();
        assert!(
            reason.contains("not a value a control can turn"),
            "{reason}"
        );
    }
}

#[test]
fn removing_what_a_mapping_points_at_removes_it_and_undo_brings_both_back() {
    let all = [
        "device_param/1/4/cutoff_hz",
        "track_mix/1/pan",
        "send_level/1/7",
        "clip_launch/1/2",
        "track_stop/1",
        "track_arm/1",
        "track_mute/1",
        "track_solo/1",
    ];
    let others = [
        "master_volume",
        "scene_launch/1",
        "play_stop",
        "track_mute/2",
        "device_param/2/4/cutoff_hz",
    ];
    for (removal, gone) in [
        (Command::TrackRemove { track: 1.into() }, &all[..]),
        (Command::TrackRemove { track: 7.into() }, &all[2..3]),
        (
            Command::SendRemove {
                track: 1.into(),
                to: 7.into(),
            },
            &all[2..3],
        ),
        (
            Command::DeviceRemove {
                track: 1.into(),
                device: 4.into(),
            },
            &all[..1],
        ),
    ] {
        let mut session = with_return();
        // 消えるものと残るものを、交ぜて並べる (消した位置に戻ることも見る)。
        for (index, text) in others.iter().chain(&all).enumerate() {
            map(&mut session, &format!("1/cc/{}", 100 - index), text).expect(text);
            let mappings = &session.project().mappings;
            assert_eq!(mappings.len(), index + 1);
        }
        let before = session.project().clone();
        let steps = session.undo_depth();
        session.dispatch(&removal).expect("remove");
        assert_eq!(session.undo_depth(), steps + 1, "1 段");
        let kept = &session.project().mappings;
        assert_eq!(
            kept.len(),
            before.mappings.len() - gone.len(),
            "{removal:?}"
        );
        assert!(kept.iter().all(|mapping| before.mappings.contains(mapping)));
        session.project().validate().expect("valid");
        let removed = session.project().clone();
        session.dispatch(&Command::Undo).expect("undo");
        assert_eq!(*session.project(), before);
        session.dispatch(&Command::Redo).expect("redo");
        assert_eq!(*session.project(), removed);
        session.validate_history().expect("history");
    }
}

#[test]
fn removing_a_group_takes_the_mappings_of_its_members() {
    let mut session = Session::demo();
    let name = "Bus".to_owned();
    session
        .dispatch(&Command::GroupAdd { name })
        .expect("group");
    let (track, group) = (2.into(), Some(7.into()));
    session
        .dispatch(&Command::TrackSetOutput { track, group })
        .expect("output");
    map(&mut session, "1/cc/1", "track_mix/2/pan").expect("map");
    map(&mut session, "1/cc/2", "track_mix/7/pan").expect("map");
    map(&mut session, "1/cc/3", "track_mix/1/pan").expect("map");
    session
        .dispatch(&Command::TrackRemove { track: 7.into() })
        .expect("remove");
    assert_eq!(session.project().mappings.len(), 1);
    assert_eq!(last(&session).source, cc(3));
}

#[test]
fn a_mapping_that_makes_no_sense_is_refused_with_the_reason() {
    let mut session = with_return();
    map(&mut session, "1/cc/7", "track_mix/1/pan").expect("map");
    for (source, to, says) in [
        ("1/note/36", "track_mix/1/pan", "a note cannot set a value"),
        ("0/cc/7", "play_stop", "1 to 16, not 0"),
        ("17/cc/7", "play_stop", "1 to 16, not 17"),
        ("1/cc/120", "play_stop", "CC 0 to 119"),
        ("1/note/128", "play_stop", "0 to 127, not 128"),
        ("1/cc/7/", "play_stop", "1 to 128 bytes"),
        ("1/cc/7", "track_mix/1/pan", "already mapped"),
        ("1/cc/7", "send_level/2/7", "send"),
        ("1/cc/7", "track_arm/7", "no clips"),
        ("1/cc/7", "clip_launch/7/1", "no clips"),
        ("1/cc/7", "scene_launch/99", "scene 99 does not exist"),
        (
            "1/cc/7",
            "device_param/1/1/cutoff_hz",
            "no parameter cutoff_hz",
        ),
        ("1/cc/7", "device_param/1/99/cutoff_hz", "no device 99"),
    ] {
        let before = session.view();
        let error = map(&mut session, source, to).expect_err(says).to_string();
        assert!(error.contains(says), "{source} -> {to}: {error}");
        assert_eq!(session.view(), before);
    }
    // 同じつまみを、別の先にも割り当てられる。片方を、もう片方と同じ組にはできない。
    map(&mut session, "1/cc/7", "master_volume").expect("shared");
    map(&mut session, "1/cc/8", "master_volume").expect("another");
    let (mapping, source) = (3.into(), cc(7));
    let error = session.dispatch(&Command::MappingSetSource { mapping, source });
    assert!(error
        .expect_err("twice")
        .to_string()
        .contains("already mapped"));
    for (mapping, from, to, says) in [
        (1, -2.0, 1.0, "between -1 and 1"),
        (1, f32::NAN, 1.0, "between -1 and 1"),
        (9, 0.0, 1.0, "mapping 9 does not exist"),
    ] {
        let range = Command::MappingSetRange {
            mapping: mapping.into(),
            from,
            to,
        };
        let error = session.dispatch(&range).expect_err(says).to_string();
        assert!(error.contains(says), "{error}");
    }
    map(&mut session, "1/note/36", "play_stop").expect("map");
    let range = Command::MappingSetRange {
        mapping: 4.into(),
        from: 0.0,
        to: 1.0,
    };
    let error = session.dispatch(&range).expect_err("no range").to_string();
    assert!(error.contains("has no range"), "{error}");
}

#[test]
fn the_number_of_mappings_is_capped() {
    let mut session = Session::demo();
    for index in 0..MAX_MAPPINGS {
        let source = format!("{}/cc/{}", index / 100 + 1, index % 100);
        map(&mut session, &source, "play_stop").expect("map");
    }
    let error = map(&mut session, "16/cc/1", "play_stop").expect_err("full");
    assert!(error.to_string().contains("at most 512"), "{error}");
}

#[test]
fn a_press_sends_what_the_screen_would_send_and_toggles_from_the_state_of_now() {
    let mut session = Session::demo();
    let filled = |project: &Project, full: bool| {
        let slots = &project.tracks[0].clips;
        slots
            .iter()
            .position(|clip| clip.is_some() == full)
            .map(|index| index + 1)
    };
    let full = filled(session.project(), true).expect("a clip");
    session
        .dispatch(&Command::SceneAdd {
            name: "Empty".to_owned(),
        })
        .expect("scene");
    let empty = filled(session.project(), false).expect("an empty slot");
    let press = |session: &mut Session, to: &str| {
        map(session, "1/note/36", to).expect(to);
        let command = last(session).press(session.project()).expect("press");
        assert_eq!(last(session).set(ParamValue::Number(0.0)), None);
        session.dispatch(&Command::Undo).expect("undo");
        command
    };
    let lead = &session.project().tracks[0];
    let clip = lead.clips[full - 1].as_ref().expect("a clip").id;
    let track = lead.id;
    assert_eq!(
        press(&mut session, &format!("clip_launch/1/{full}")),
        Command::ClipLaunch {
            track: track.into(),
            scene: clip.into()
        }
    );
    let stop = Command::TrackStop {
        track: track.into(),
    };
    assert_eq!(press(&mut session, &format!("clip_launch/1/{empty}")), stop);
    assert_eq!(press(&mut session, "track_stop/1"), stop);
    assert_eq!(press(&mut session, "play_stop"), Command::TransportToggle);
    assert_eq!(
        press(&mut session, "transport_start"),
        Command::TransportStart
    );
    assert_eq!(
        press(&mut session, "transport_stop"),
        Command::TransportStop
    );
    for muted in [true, false] {
        let command = press(&mut session, "track_mute/1");
        assert_eq!(
            command,
            Command::TrackSetMute {
                track: track.into(),
                muted
            }
        );
        session.dispatch(&command).expect("mute");
    }
    let (soloed, armed) = (true, true);
    assert_eq!(
        press(&mut session, "track_solo/1"),
        Command::TrackSetSolo {
            track: track.into(),
            soloed
        }
    );
    assert_eq!(
        press(&mut session, "track_arm/1"),
        Command::TrackSetArm {
            track: track.into(),
            armed
        }
    );
}

#[test]
fn a_mapping_to_a_slot_survives_another_clip_in_it() {
    let mut session = Session::demo();
    map(&mut session, "1/note/36", "clip_launch/1/1").expect("map");
    let (track, scene, name) = (1.into(), 1.into(), "Other".to_owned());
    session
        .dispatch(&Command::ClipSet { track, scene, name })
        .expect("replace");
    assert!(matches!(
        last(&session).press(session.project()),
        Some(Command::ClipLaunch { .. })
    ));
}

#[test]
fn the_words_of_sources_and_targets_read_back_as_themselves() {
    for text in ["1/cc/74", "16/note/127", "1/cc/0/101", "3/cc/1/a/b c"] {
        let source: MapSource = text.parse().expect(text);
        assert_eq!(source.to_string(), text);
    }
    for text in [
        "", "1", "1/cc", "cc/74", "1/bend/3", "1/cc/-1", "1/cc/300", "x/cc/1",
    ] {
        assert!(text.parse::<MapSource>().is_err(), "{text}");
    }
    for text in [
        "device_param/id:4/id:9/cutoff_hz",
        "track_mix/1/volume_db",
        "send_level/1/id:7",
        "master_volume",
        "clip_launch/1/id:3",
        "scene_launch/2",
        "track_stop/1",
        "play_stop",
        "transport_start",
        "transport_stop",
        "track_arm/1",
        "track_mute/1",
        "track_solo/1",
        "macro/1/1.2",
        "macro/master/id:3.id:7",
        "macro/id:4/id:30",
    ] {
        assert_eq!(target(text).to_string(), text);
        let json = serde_json::to_value(target(text)).expect("json");
        assert_eq!(
            text.split('/').next(),
            json["type"].as_str(),
            "名前は、JSON と同じ"
        );
        assert_eq!(
            serde_json::from_value::<MapTargetRef>(json).expect("back"),
            target(text)
        );
    }
    for text in [
        "",
        "volume/1",
        "track_mix/1",
        "track_mix/1/gain_db",
        "play_stop/1",
        "device_param/1/1/none",
        "macro/1",
        "macro/1/2",
        "macro/1/1.2/3",
    ] {
        assert!(text.parse::<MapTargetRef>().is_err(), "{text}");
    }
}

#[test]
fn a_message_names_its_control_with_a_channel_that_starts_at_one() {
    let control = |controller| MidiMessage::Control {
        channel: 0,
        controller,
        value: 5,
    };
    assert_eq!(control_of(control(119)), Some((1, MapControl::Cc(119), 5)));
    assert_eq!(control_of(control(120)), None);
    let (channel, key, velocity) = (15, 36, 9);
    assert_eq!(
        control_of(MidiMessage::NoteOn {
            channel,
            key,
            velocity
        }),
        Some((16, MapControl::Note(36), 9))
    );
    assert_eq!(
        control_of(MidiMessage::NoteOff { channel, key }),
        Some((16, MapControl::Note(36), 0))
    );
    assert_eq!(control_of(MidiMessage::Bend { channel, value: 0 }), None);
    let (any, one): (MapSource, MapSource) = (cc(7), "1/cc/7/101".parse().expect("source"));
    assert!(
        any.matches(Some("101"), 1, MapControl::Cc(7)) && any.matches(None, 1, MapControl::Cc(7))
    );
    assert!(one.matches(Some("101"), 1, MapControl::Cc(7)));
    assert!(
        !one.matches(None, 1, MapControl::Cc(7)) && !one.matches(Some("102"), 1, MapControl::Cc(7))
    );
    assert!(!any.matches(None, 2, MapControl::Cc(7)) && !any.matches(None, 1, MapControl::Note(7)));
    assert!(
        any.overlaps(&one)
            && one.overlaps(&any)
            && !one.overlaps(&"1/cc/7/102".parse().expect("source"))
    );
}

#[test]
fn a_project_without_mappings_is_written_as_before() {
    let session = Session::demo();
    let json = serde_json::to_string(session.project()).expect("json");
    assert!(!json.contains("mappings"));
}

/// 2 つのつまみを同時に回す: 1 つの合言葉で送るバッチは、途中でつまみが増えても 1 段。減ったら、新しい段。
#[test]
fn turning_several_mapped_dials_at_once_is_one_undo_step() {
    let mut session = with_return();
    let start = session.project().clone();
    let steps = session.undo_depth();
    let pan = |value| Command::TrackSetMix {
        track: 1.into(),
        param: MixParam::Pan,
        value,
    };
    let send = |level_db| Command::SendSet {
        track: 1.into(),
        to: 7.into(),
        level_db,
    };
    let master = |volume_db| Command::MasterSetVolume { volume_db };
    let cutoff = |hz: f32| Command::tune(1, ParamId::CutoffHz, hz);
    for commands in [
        vec![pan(0.1)],
        vec![pan(0.2), send(-7.0)],
        vec![send(-8.0), pan(0.2), master(-1.0)],
        vec![cutoff(500.0), send(-9.0), pan(0.3), master(-2.0)],
    ] {
        session
            .transact(&commands, None, Some("turn"))
            .expect("batch");
        assert_eq!(session.undo_depth(), steps + 1);
    }
    let turned = session.project().clone();
    session.dispatch(&Command::Undo).expect("undo");
    assert_eq!(*session.project(), start);
    session.dispatch(&Command::Redo).expect("redo");
    assert_eq!(*session.project(), turned);
    session
        .transact(&[pan(0.4), send(-1.0)], None, Some("next"))
        .expect("batch");
    session
        .transact(&[pan(0.5)], None, Some("next"))
        .expect("batch");
    assert_eq!(session.undo_depth(), steps + 3);
    // つまみでないものが混ざったら、まとめない。
    let mute = Command::TrackSetMute {
        track: 1.into(),
        muted: true,
    };
    session
        .transact(&[pan(0.6), mute], None, Some("next"))
        .expect("batch");
    assert_eq!(session.undo_depth(), steps + 4);
    session.validate_history().expect("history");
}

/// トラック 1 とマスターに、マクロが 2 つずつあるラックを置いたもの。マクロ 1 は、先を 2 つ持つ。
fn with_macros() -> Session {
    let mut session = Session::demo();
    let mut run = |command: Command| {
        let done = session.dispatch(&command);
        assert!(done.is_ok(), "{command:?}: {done:?}");
    };
    for position in 1..=2 {
        run(Command::DeviceInsert {
            track: HostRef::Master,
            position,
            kind: DeviceKind::Gain,
            chain: None,
        });
    }
    for (track, first, params) in [
        (HostRef::from(1), 2, [ParamId::DriveDb, ParamId::CutoffHz]),
        (HostRef::Master, 1, [ParamId::GainDb, ParamId::GainDb]),
    ] {
        run(Command::RackGroup {
            track,
            first: first.into(),
            last: (if first == 2 { 4 } else { 2 }).into(),
        });
        for _ in 0..2 {
            run(Command::MacroAdd {
                track,
                rack: 1.into(),
                name: None,
            });
        }
        let devices = if first == 2 { [2, 4] } else { [1, 2] };
        for (device, param) in devices.into_iter().zip(params) {
            run(Command::MacroMap {
                track,
                r#macro: "1.1".parse().expect("macro"),
                device: device.into(),
                param,
                from: None,
                to: None,
            });
        }
    }
    session
}

/// つまみでマクロを動かすコマンドは、同じ位置への `macro-set`。拾い上げに使う位置も、マクロの位置で、先の値ではない。
#[test]
fn a_control_on_a_macro_is_macro_set_at_every_position() {
    for host in ["1", "master"] {
        let mut knob = with_macros();
        map(&mut knob, "1/cc/7", &format!("macro/{host}/1.1")).expect("map");
        let mapping = last(&knob).clone();
        assert_eq!(
            mapping.range.map(|own| (own.from, own.to)),
            Some((0.0, 1.0))
        );
        let mut hand = knob.clone();
        for value in 0..=127 {
            let found = mapping.value_at(value).expect("value");
            knob.dispatch(&mapping.set(found).expect("command"))
                .expect("accepted");
            let set = Command::MacroSet {
                track: host.parse().expect("host"),
                r#macro: "1.1".parse().expect("macro"),
                value: found.number().expect("number"),
            };
            hand.dispatch(&set).expect("set");
            assert_eq!(knob.project(), hand.project(), "{host} {value}");
            assert_eq!(mapping.current(knob.project()), Some(found));
            let place = place_now(&mapping, knob.project()).expect("place");
            assert!((place - share_of(value)).abs() < 1e-6, "{value}: {place}");
        }
        // 先が 1 つずれても、位置は変わらない。
        let place = place_now(&mapping, knob.project());
        let device = if host == "1" { 2 } else { 1 };
        let param = if host == "1" {
            ParamId::DriveDb
        } else {
            ParamId::GainDb
        };
        let drift = Command::DeviceSetParam {
            track: host.parse().expect("host"),
            device: device.into(),
            param,
            value: 1.0.into(),
        };
        knob.dispatch(&drift).expect("drift");
        assert_eq!(place_now(&mapping, knob.project()), place);
    }
}

/// マクロが消えるどの道でも、その割り当てだけが同じ段で消え、Undo と Redo で同じ ID のまま行き来する。先が減るだけなら、残る。
#[test]
fn the_mappings_of_a_macro_go_with_it_and_come_back() {
    let track = HostRef::from(1);
    let (rack, device) = (1.into(), 4.into());
    let first: MacroRef = "1.1".parse().expect("macro");
    let removed = |device: usize| Command::DeviceRemove {
        track,
        device: device.into(),
    };
    let out = Command::DeviceMove {
        track,
        device,
        position: 4,
        chain: Some(ChainPlace::OUTSIDE),
    };
    // 何が消えるか: トラック 1 のマクロ 1 と 2 の割り当て。
    let ways: Vec<(&str, Vec<Command>, [bool; 2])> = vec![
        (
            "macro",
            vec![Command::MacroRemove {
                track,
                r#macro: first,
            }],
            [true, false],
        ),
        (
            "ungroup",
            vec![Command::RackUngroup { track, rack }],
            [true, true],
        ),
        (
            "rack",
            vec![Command::RackRemove { track, rack }],
            [true, true],
        ),
        (
            "track",
            vec![Command::TrackRemove { track: 1.into() }],
            [true, true],
        ),
        (
            "last device",
            vec![removed(2), removed(2), removed(2)],
            [true, true],
        ),
        ("one device", vec![removed(4)], [false, false]),
        ("moved out", vec![out], [false, false]),
    ];
    for (way, commands, gone) in ways {
        let mut session = with_macros();
        for (source, target) in [
            ("1/cc/1", "macro/1/1.1"),
            ("1/cc/2", "macro/master/1.1"),
            ("1/cc/3", "macro/1/1.2"),
            ("1/cc/4", "device_param/1/4/cutoff_hz"),
            ("1/cc/5", "macro/1/1.1"),
        ] {
            map(&mut session, source, target).expect(target);
        }
        let start = session.project().clone();
        for command in &commands {
            session
                .dispatch(command)
                .unwrap_or_else(|error| panic!("{way}: {error}"));
            assert!(session.project().validate().is_ok(), "{way}");
        }
        let end = session.project().clone();
        let left = |source: &str| {
            let mut all = end.mappings.iter();
            all.any(|own| own.source.to_string() == source)
        };
        assert_eq!([!left("1/cc/1"), !left("1/cc/3")], gone, "{way}");
        assert_eq!(!left("1/cc/5"), gone[0], "{way}");
        assert!(left("1/cc/2"), "{way}: マスターのものは残る");
        for _ in &commands {
            session.dispatch(&Command::Undo).expect("undo");
        }
        assert_eq!(session.project(), &start, "{way}");
        for _ in &commands {
            session.dispatch(&Command::Redo).expect("redo");
        }
        assert_eq!(session.project(), &end, "{way}");
    }
}

#[test]
fn a_macro_takes_no_note_and_no_range_outside_its_own() {
    let mut session = with_macros();
    let before = session.project().clone();
    for (source, target) in [
        ("1/note/36", "macro/1/1.1"),
        ("1/cc/1", "macro/1/1.3"),
        ("1/cc/1", "macro/2/1.1"),
    ] {
        assert!(
            map(&mut session, source, target).is_err(),
            "{source} {target}"
        );
    }
    assert_eq!(session.project(), &before);
    map(&mut session, "1/cc/1", "macro/1/1.1").expect("map");
    let mut range = |from: f32, to: f32| {
        let mapping = 1.into();
        session.dispatch(&Command::MappingSetRange { mapping, from, to })
    };
    assert!(range(0.0, 1.5).is_err() && range(-0.5, 1.0).is_err());
    range(1.0, 0.25).expect("reversed");
    let mapping = last(&session);
    let ends = [0, 127].map(|value| mapping.value_at(value).and_then(ParamValue::number));
    assert_eq!(ends, [Some(1.0), Some(0.25)]);
}
