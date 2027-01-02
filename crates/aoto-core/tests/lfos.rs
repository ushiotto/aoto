//! トラックの LFO: 通る値と通らない値、先と一緒に消えて戻ること、つまみの値にもエンベロープにも触らないこと。

#![cfg(test)]

use aoto_core::strategies;
use aoto_core::{
    Automated, Automation, Command, CommandError, DeviceKind, Host, HostRef, Lfo, LfoError,
    LfoRate, LfoShape, LfoStart, MixParam, ParamId, Ref, Session, Track, MAX_LFOS_PER_TRACK,
    MAX_LFO_TARGETS,
};
use proptest::prelude::*;

/// トラック 1 (既定のチェーン)、オーディオトラック 2、グループ 3、リターン 4。1 から 4 へのセンドがある。
fn session() -> Session {
    let mut session = Session::default();
    let steps = [
        Command::TrackAdd { name: "a".into() },
        Command::AudioTrackAdd { name: "b".into() },
        Command::GroupAdd { name: "g".into() },
        Command::ReturnAdd { name: "r".into() },
        Command::SendSet {
            track: 1.into(),
            to: 4.into(),
            level_db: -6.0,
        },
    ];
    for step in &steps {
        session.dispatch(step).unwrap();
    }
    session
}

fn add(track: usize, shape: LfoShape, rate: &str) -> Command {
    Command::LfoAdd {
        track: track.into(),
        shape,
        rate: rate.parse().unwrap(),
    }
}

fn depth(track: usize, lfo: usize, target: &str, depth: f32) -> Command {
    Command::LfoSetDepth {
        track: track.into(),
        lfo: lfo.into(),
        target: target.parse().unwrap(),
        depth,
    }
}

fn track(session: &Session, track: usize) -> &Track {
    &session.project().tracks[track - 1]
}

fn lfos(session: &Session) -> &[Lfo] {
    &track(session, 1).lfos
}

fn aimed(session: &Session, lfo: usize) -> Vec<(Automated, f32)> {
    let own = lfos(session)[lfo].targets.iter();
    own.map(|own| (own.target, own.depth)).collect()
}

fn refused(session: &mut Session, command: &Command) -> CommandError {
    let before = session.project().clone();
    let error = session.dispatch(command).unwrap_err();
    assert_eq!(*session.project(), before);
    error
}

fn refused_as(session: &mut Session, command: &Command) -> LfoError {
    match refused(session, command) {
        CommandError::Lfo(error) => error,
        other => panic!("{other}"),
    }
}

fn run(session: &mut Session, commands: &[Command]) {
    for command in commands {
        session.dispatch(command).unwrap();
    }
}

const FILTER: usize = 4;

#[test]
fn an_lfo_is_added_changed_and_removed_and_undo_brings_it_back_to_the_bit() {
    let mut session = session();
    let empty = session.project().clone();
    let steps = [
        add(1, LfoShape::Sine, "4"),
        depth(1, 1, "device_param/4/cutoff_hz", 0.25),
        depth(1, 1, "track_mix/pan", -0.5),
        depth(1, 1, "send_level/4", 0.125),
        Command::LfoSetShape {
            track: 1.into(),
            lfo: 1.into(),
            shape: LfoShape::SampleHold,
        },
        Command::LfoSetRate {
            track: 1.into(),
            lfo: 1.into(),
            rate: LfoRate::Hz(0.5),
        },
        Command::LfoSetPhase {
            track: 1.into(),
            lfo: 1.into(),
            phase: 0.75,
        },
        Command::LfoSetSeed {
            track: 1.into(),
            lfo: 1.into(),
            seed: 7,
        },
        Command::LfoClearTarget {
            track: 1.into(),
            lfo: 1.into(),
            target: "track_mix/pan".parse().unwrap(),
        },
        Command::LfoRemove {
            track: 1.into(),
            lfo: 1.into(),
        },
    ];
    let mut seen = vec![empty];
    for step in &steps {
        session.dispatch(step).unwrap();
        session.project().validate().unwrap();
        seen.push(session.project().clone());
    }
    let own = &seen[8].tracks[0].lfos[0];
    assert_eq!(
        (own.shape, own.rate, own.seed, own.targets.len()),
        (LfoShape::SampleHold, LfoRate::Hz(0.5), 7, 3)
    );
    assert_eq!(own.phase.to_bits(), 0.75_f32.to_bits());
    assert_eq!(seen[0], seen[10]);
    for before in seen.iter().rev().skip(1) {
        session.dispatch(&Command::Undo).unwrap();
        assert_eq!(session.project(), before);
    }
    for after in seen.iter().skip(1) {
        session.dispatch(&Command::Redo).unwrap();
        assert_eq!(session.project(), after);
    }
}

#[test]
fn an_lfo_leaves_the_knobs_alone() {
    let mut session = session();
    let before = session.project().tracks[0].clone();
    run(
        &mut session,
        &[
            add(1, LfoShape::Square, "0.25"),
            depth(1, 1, "device_param/4/cutoff_hz", 1.0),
        ],
    );
    let mut after = track(&session, 1).clone();
    assert_eq!(after.lfos.len(), 1);
    after.lfos.clear();
    assert_eq!(after, before);
}

/// どのトラックにも足せる。マスターは、トラックではないので指せない ([`Command::LfoAdd`] の `track`)。
#[test]
fn every_kind_of_track_can_have_one() {
    let mut session = session();
    for own in 1..=4 {
        run(
            &mut session,
            &[
                add(own, LfoShape::Triangle, "2"),
                depth(own, 1, "track_mix/volume_db", 0.1),
            ],
        );
        assert_eq!(track(&session, own).lfos.len(), 1);
    }
    session.project().validate().unwrap();
}

/// 動かせるのは、線の引ける値だけ: 表 ([`Automation`]) から決まり、別の一覧はない。
#[test]
fn what_an_lfo_may_move_is_what_a_line_may_move() {
    for kind in DeviceKind::ALL {
        let mut session = session();
        let place = match kind.part() {
            aoto_core::ChainPart::Notes => 1,
            _ => 2,
        };
        let instrument = kind == DeviceKind::Instrument;
        if !instrument {
            session
                .dispatch(&Command::DeviceInsert {
                    track: Host::Track(1.into()),
                    position: place,
                    kind,
                    chain: None,
                })
                .unwrap();
        }
        session.dispatch(&add(1, LfoShape::Sine, "1")).unwrap();
        let place = if instrument { 1 } else { place };
        for param in kind.params() {
            let own = depth(1, 1, &format!("device_param/{place}/{param}"), 0.5);
            if param.descriptor().automation == Automation::Linear {
                session.dispatch(&own).unwrap();
                session.dispatch(&Command::Undo).unwrap();
            } else {
                let error = refused_as(&mut session, &own);
                assert!(
                    matches!(error, LfoError::NotLinear { .. }),
                    "{param}: {error}"
                );
            }
        }
    }
}

#[test]
fn values_outside_their_range_are_refused() {
    let mut session = session();
    session.dispatch(&add(1, LfoShape::Sine, "1")).unwrap();
    for rate in [
        LfoRate::Beats(0.0),
        LfoRate::Beats(-1.0),
        LfoRate::Beats(0.06),
        LfoRate::Beats(256.5),
        LfoRate::Beats(f64::NAN),
        LfoRate::Hz(0.0),
        LfoRate::Hz(0.009),
        LfoRate::Hz(20.5),
        LfoRate::Hz(f64::INFINITY),
    ] {
        let error = refused_as(
            &mut session,
            &Command::LfoSetRate {
                track: 1.into(),
                lfo: 1.into(),
                rate,
            },
        );
        assert!(matches!(error, LfoError::Rate { .. }), "{error}");
    }
    for phase in [-0.1, 1.1, f32::NAN] {
        let error = refused_as(
            &mut session,
            &Command::LfoSetPhase {
                track: 1.into(),
                lfo: 1.into(),
                phase,
            },
        );
        assert!(matches!(error, LfoError::Phase { .. }), "{error}");
    }
    for own in [-1.01, 1.01, f32::NAN] {
        let error = refused_as(&mut session, &depth(1, 1, "track_mix/pan", own));
        assert!(matches!(error, LfoError::Depth { .. }), "{error}");
    }
    for own in ["0.0625", "256", "0.01hz", "20hz"] {
        session.dispatch(&add(2, LfoShape::Sine, own)).unwrap();
    }
    session
        .dispatch(&depth(1, 1, "track_mix/pan", -0.0))
        .unwrap();
    assert_eq!(aimed(&session, 0)[0].1.to_bits(), 0.0_f32.to_bits());
}

#[test]
fn what_is_not_there_is_refused() {
    let mut session = session();
    session.dispatch(&add(1, LfoShape::Sine, "1")).unwrap();
    for lfo in [0, 2] {
        let error = refused(&mut session, &depth(1, lfo, "track_mix/pan", 0.5));
        assert!(matches!(error, CommandError::NoSuchLfo { .. }), "{error}");
    }
    let error = refused(&mut session, &depth(1, 1, "device_param/9/cutoff_hz", 0.5));
    assert!(
        matches!(error, CommandError::NoSuchDevice { .. }),
        "{error}"
    );
    refused(&mut session, &depth(1, 1, "device_param/2/cutoff_hz", 0.5));
    refused(&mut session, &depth(1, 1, "send_level/3", 0.5));
    let clear = Command::LfoClearTarget {
        track: 1.into(),
        lfo: 1.into(),
        target: "track_mix/pan".parse().unwrap(),
    };
    let error = refused_as(&mut session, &clear);
    assert!(matches!(error, LfoError::NoTarget { .. }), "{error}");
}

#[test]
fn there_is_a_limit_for_a_track_and_for_an_lfo() {
    let mut session = session();
    for _ in 0..MAX_LFOS_PER_TRACK {
        session.dispatch(&add(1, LfoShape::Sine, "1")).unwrap();
    }
    let error = refused_as(&mut session, &add(1, LfoShape::Sine, "1"));
    assert!(matches!(error, LfoError::TooMany { .. }), "{error}");
    session.dispatch(&add(2, LfoShape::Sine, "1")).unwrap();
    session
        .dispatch(&Command::DeviceInsert {
            track: Host::Track(1.into()),
            position: 2,
            kind: DeviceKind::Eq,
            chain: None,
        })
        .unwrap();
    let linear = DeviceKind::Eq.params().iter();
    let linear = linear.filter(|own| own.descriptor().automation == Automation::Linear);
    let linear: Vec<_> = linear.map(|own| format!("device_param/2/{own}")).collect();
    assert!(linear.len() > MAX_LFO_TARGETS);
    for own in &linear[..MAX_LFO_TARGETS] {
        session.dispatch(&depth(1, 1, own, 0.5)).unwrap();
    }
    let error = refused_as(&mut session, &depth(1, 1, &linear[MAX_LFO_TARGETS], 0.5));
    assert!(matches!(error, LfoError::TooManyTargets { .. }), "{error}");
    // もうある先の量を変えるのは、数に入らない。
    session.dispatch(&depth(1, 1, &linear[0], 0.25)).unwrap();
}

/// 先が消えると、同じ編集の中で、そこを指すものだけが消える。Undo で一緒に戻る。動かしても、指すものは変わらない。
#[test]
fn a_target_goes_with_its_device_and_comes_back() {
    let mut session = session();
    run(
        &mut session,
        &[
            add(1, LfoShape::Sine, "1"),
            depth(1, 1, &format!("device_param/{FILTER}/cutoff_hz"), 0.5),
            depth(1, 1, &format!("device_param/{FILTER}/resonance"), 0.25),
            depth(1, 1, "track_mix/pan", 0.75),
            add(1, LfoShape::Square, "2"),
            depth(1, 2, &format!("device_param/{FILTER}/cutoff_hz"), -0.5),
        ],
    );
    let filter = track(&session, 1).devices[FILTER - 1].id;
    let cutoff = Automated::DeviceParam {
        device: filter,
        param: ParamId::CutoffHz,
    };
    session
        .dispatch(&Command::DeviceMove {
            track: Host::Track(1.into()),
            device: FILTER.into(),
            position: 2,
            chain: None,
        })
        .unwrap();
    assert_eq!(aimed(&session, 0)[0].0, cutoff);
    let before = session.project().clone();
    session
        .dispatch(&Command::DeviceRemove {
            track: Host::Track(1.into()),
            device: Ref::Id { id: filter },
        })
        .unwrap();
    session.project().validate().unwrap();
    let pan = Automated::TrackMix {
        param: MixParam::Pan,
    };
    assert_eq!(aimed(&session, 0), [(pan, 0.75)]);
    assert_eq!((lfos(&session).len(), aimed(&session, 1)), (2, vec![]));
    let after = session.project().clone();
    session.dispatch(&Command::Undo).unwrap();
    assert_eq!(*session.project(), before);
    session.dispatch(&Command::Redo).unwrap();
    assert_eq!(*session.project(), after);
}

#[test]
fn a_send_that_goes_takes_what_moved_it() {
    let removals = [
        Command::SendRemove {
            track: 1.into(),
            to: 4.into(),
        },
        Command::TrackRemove { track: 4.into() },
    ];
    for removal in removals {
        let mut session = session();
        run(
            &mut session,
            &[
                add(1, LfoShape::Sine, "1"),
                depth(1, 1, "send_level/4", 0.5),
            ],
        );
        let before = session.project().clone();
        session.dispatch(&removal).unwrap();
        session.project().validate().unwrap();
        assert_eq!(aimed(&session, 0), []);
        session.dispatch(&Command::Undo).unwrap();
        assert_eq!(*session.project(), before);
    }
}

/// 続けて動かした量は、1 段。別の先か、別の項目なら、別の段。
#[test]
fn one_gesture_on_one_value_is_one_step() {
    let mut session = session();
    run(
        &mut session,
        &[
            add(1, LfoShape::Sine, "1"),
            depth(1, 1, "track_mix/pan", 0.1),
            depth(1, 1, "track_mix/volume_db", 0.1),
        ],
    );
    let start = session.project().clone();
    let phase = |phase| Command::LfoSetPhase {
        track: 1.into(),
        lfo: 1.into(),
        phase,
    };
    let steps = [
        vec![
            depth(1, 1, "track_mix/pan", 0.2),
            depth(1, 1, "track_mix/pan", 0.3),
        ],
        vec![
            depth(1, 1, "track_mix/volume_db", 0.2),
            depth(1, 1, "track_mix/volume_db", 0.4),
        ],
        vec![phase(0.1), phase(0.2), phase(0.3)],
    ];
    let mut seen = vec![start];
    for own in &steps {
        for command in own {
            session
                .transact(std::slice::from_ref(command), None, Some("drag"))
                .unwrap();
        }
        seen.push(session.project().clone());
    }
    for before in seen.iter().rev().skip(1) {
        session.dispatch(&Command::Undo).unwrap();
        assert_eq!(session.project(), before);
    }
}

#[test]
fn rates_are_written_as_they_are_read() {
    for (text, rate) in [
        ("4", LfoRate::Beats(4.0)),
        ("0.25", LfoRate::Beats(0.25)),
        ("0.5hz", LfoRate::Hz(0.5)),
        ("20hz", LfoRate::Hz(20.0)),
    ] {
        assert_eq!(text.parse::<LfoRate>().unwrap(), rate);
        assert_eq!(rate.to_string(), text);
    }
    for text in ["", "hz", "fast", "1/4", "4 hz", "4Hz"] {
        text.parse::<LfoRate>().unwrap_err();
    }
}

/// ファイルから来たものも、同じ決まりで断る。
#[test]
fn a_project_with_a_broken_lfo_is_not_valid() {
    let mut session = session();
    run(
        &mut session,
        &[
            add(1, LfoShape::Sine, "1"),
            depth(1, 1, "track_mix/pan", 0.5),
            depth(1, 1, "track_mix/volume_db", 0.5),
        ],
    );
    let good = session.project().clone();
    good.validate().unwrap();
    let broken: [fn(&mut Lfo); 6] = [
        |own| own.rate = LfoRate::Hz(0.0),
        |own| own.phase = 2.0,
        |own| own.targets[0].depth = 1.5,
        |own| own.targets.reverse(),
        |own| own.targets[1] = own.targets[0],
        |own| {
            own.targets[0].target = Automated::SendLevel {
                to: serde_json::from_value(9_999.into()).unwrap(),
            };
        },
    ];
    for (at, change) in broken.iter().enumerate() {
        let mut bad = good.clone();
        change(&mut bad.tracks[0].lfos[0]);
        bad.validate().expect_err(&at.to_string());
    }
}

proptest! {
    #![proptest_config(aoto_cases::usual(256))]

    /// どんな順の編集でも、指す先はいつもあり、取り消せばもとに戻る。
    #[test]
    fn whatever_is_edited_no_target_dangles(
        commands in prop::collection::vec(
            prop_oneof![3 => strategies::lfos().boxed(), 1 => strategies::edit().boxed()],
            1..40,
        )
    ) {
        let mut session = Session::demo();
        let start = session.project().clone();
        let depth = session.undo_depth();
        for command in &commands {
            let _ = session.dispatch(command);
            prop_assert_eq!(session.project().validate(), Ok(()));
        }
        while session.undo_depth() > depth {
            session.dispatch(&Command::Undo).unwrap();
        }
        prop_assert_eq!(session.project(), &start);
    }
}

/// まとめて実行している途中で上限に当たると、それまでのぶんも含めて、何も変わらない。
#[test]
fn a_batch_that_meets_a_limit_changes_nothing() {
    let start = {
        let mut session = session();
        run(&mut session, &[add(1, LfoShape::Sine, "1")]);
        session
    };
    let many = vec![add(1, LfoShape::Square, "2"); MAX_LFOS_PER_TRACK];
    let params = DeviceKind::Eq.params().iter();
    let linear = params.filter(|own| own.descriptor().automation == Automation::Linear);
    let mut wide = vec![Command::DeviceInsert {
        track: Host::Track(1.into()),
        position: 2,
        kind: DeviceKind::Eq,
        chain: None,
    }];
    let aims = linear.map(|own| depth(1, 1, &format!("device_param/2/{own}"), 0.5));
    wide.extend(aims.take(MAX_LFO_TARGETS + 1));
    for commands in [many, wide] {
        let mut session = start.clone();
        // 1 つ少なければ、まとめて通る。
        let fits = &commands[..commands.len() - 1];
        session.clone().transact(fits, None, None).expect("fits");
        assert!(session.transact(&commands, None, None).is_err());
        assert_eq!(session, start);
        assert_eq!(session.project(), start.project());
    }
}

fn from(track: impl Into<HostRef>, lfo: usize, start: LfoStart) -> Command {
    Command::LfoSetStart {
        track: track.into(),
        lfo: lfo.into(),
        start,
    }
}

/// ノートの頭から始まる LFO が動かせるのは、鳴っている音にも効く音源の値、8 つだけ。ほかを動かしている LFO は始まり方を替えられず、
/// 替えたあとは、ほかの先を足せない。戻せば足せる。
#[test]
fn an_lfo_from_the_head_of_each_note_moves_only_what_sounding_notes_hear() {
    let mut s = session();
    run(
        &mut s,
        &[add(1, LfoShape::Sine, "0.5"), from(1, 1, LfoStart::Note)],
    );
    let mut taken = Vec::new();
    for (index, device) in track(&s, 1).devices.clone().iter().enumerate() {
        for param in device.kind().params() {
            if param.descriptor().automation != Automation::Linear {
                continue;
            }
            let target = format!("device_param/{}/{param}", index + 1);
            let set = depth(1, 1, &target, 0.5);
            if s.dispatch(&set).is_ok() {
                // 先の数の上限に当たらないように、1 つずつ外す。
                let (track, lfo) = (1.into(), 1.into());
                let target = target.parse().unwrap();
                run(&mut s, &[Command::LfoClearTarget { track, lfo, target }]);
                taken.push(param.name());
            } else {
                assert!(matches!(
                    refused_as(&mut s, &set),
                    LfoError::NotOfNotes { .. }
                ));
            }
        }
    }
    let eight = [
        "fm_ratio",
        "fm_fine",
        "fm_index",
        "wt_position",
        "wt_warp",
        "an_width",
        "an_cutoff_hz",
        "an_resonance",
    ];
    assert_eq!(taken, eight);
    for param in eight {
        let target = format!("device_param/1/{param}");
        run(&mut s, &[depth(1, 1, &target, 0.5)]);
    }
    run(
        &mut s,
        &[add(1, LfoShape::Sine, "1"), from(1, 2, LfoStart::Note)],
    );
    for other in ["track_mix/pan", "send_level/4"] {
        let error = refused_as(&mut s, &depth(1, 2, other, 0.5));
        assert!(matches!(error, LfoError::NotOfNotes { .. }), "{error}");
    }
    run(
        &mut s,
        &[
            add(1, LfoShape::Sine, "1"),
            depth(1, 3, "track_mix/pan", 0.5),
        ],
    );
    let error = refused_as(&mut s, &from(1, 3, LfoStart::Note));
    assert!(matches!(error, LfoError::NotOfNotes { .. }), "{error}");
    run(&mut s, &[from(1, 1, LfoStart::Track)]);
    assert_eq!(lfos(&s)[0].targets.len(), 8);
    run(
        &mut s,
        &[
            add(1, LfoShape::Sine, "1"),
            depth(1, 4, "track_mix/pan", 0.5),
        ],
    );
}

/// マスターにはノートがない。替えるのは Undo 1 段で、トラックの時計のものは、書いた JSON に項目がない。
#[test]
fn the_start_is_one_step_and_the_master_has_no_notes() {
    let mut s = session();
    let master = Command::LfoAdd {
        track: Host::Master,
        shape: LfoShape::Sine,
        rate: LfoRate::Hz(1.0),
    };
    run(&mut s, &[add(1, LfoShape::Square, "1"), master]);
    assert_eq!(
        refused_as(&mut s, &from(HostRef::Master, 1, LfoStart::Note)),
        LfoError::NoNotes
    );
    refused(&mut s, &from(HostRef::Master, 2, LfoStart::Note));
    run(&mut s, &[from(HostRef::Master, 1, LfoStart::Track)]);
    let written = |s: &Session| serde_json::to_value(&lfos(s)[0]).unwrap();
    assert!(written(&s).get("start").is_none());
    let steps = s.undo_depth();
    run(&mut s, &[from(1, 1, LfoStart::Note)]);
    assert_eq!(s.undo_depth(), steps + 1);
    assert_eq!(written(&s)["start"], "note");
    run(&mut s, &[from(1, 1, LfoStart::Note)]);
    assert_eq!(s.undo_depth(), steps + 1, "nothing changed");
    run(&mut s, &[Command::Undo]);
    assert_eq!(lfos(&s)[0].start, LfoStart::Track);
    let mut broken = s.project().clone();
    broken.master.lfos[0].start = LfoStart::Note;
    assert!(broken.validate().is_err());
}
