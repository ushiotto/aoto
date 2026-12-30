//! クリップの移動・写し・複製 (#147): 置けるスロット、ID、名指しの行き先、取り消し。

#![cfg(test)]

use aoto_core::strategies::{any_command, audio_clips, relocation};
use aoto_core::{
    AssetSource, Clip, ClipId, ClipParam, ClipRef, Command, CommandError, FollowDeed, FollowUnit,
    Identity, LaunchMode, LaunchQuantize, Note, Project, SceneRef, Session, TrackRef,
};
use proptest::prelude::*;

/// 音源のあるトラック 1 と 2、オーディオトラック 3 と 4、リターン 5、グループ 6。シーンは 4 つ。
/// トラック 1 の 1 行めに、ノートが 2 つのクリップ。トラック 3 の 1 行めに、オーディオクリップ。
fn stage() -> Session {
    let mut session = Session::default();
    let name = |name: &str| name.to_owned();
    let mut commands = vec![
        Command::TrackAdd { name: name("A") },
        Command::TrackAdd { name: name("B") },
        Command::AudioTrackAdd { name: name("C") },
        Command::AudioTrackAdd { name: name("D") },
        Command::ReturnAdd { name: name("R") },
        Command::GroupAdd { name: name("G") },
        Command::AssetAdd {
            source: Box::new(AssetSource {
                name: name("loop.wav"),
                content: Identity::from_digest(1 << 20, [1; 32]),
                channels: 1,
                sample_rate: 48_000,
                frames: 96_000,
            }),
        },
    ];
    let scenes = 4 - session.project().scenes.len();
    commands.extend((0..scenes).map(|_| Command::SceneAdd { name: name("S") }));
    commands.push(put(1, 1, "notes"));
    for pitch in [60, 64] {
        commands.push(Command::NoteAdd {
            track: 1.into(),
            scene: 1.into(),
            pitch,
            start: 1.0,
            length: 0.5,
            velocity: 90,
        });
    }
    commands.push(Command::ClipSetAudio {
        track: 3.into(),
        scene: 1.into(),
        asset: 1.into(),
        name: None,
    });
    run(&mut session, &commands);
    session
}

fn put(track: usize, scene: usize, name: &str) -> Command {
    Command::ClipSet {
        track: track.into(),
        scene: scene.into(),
        name: name.to_owned(),
    }
}

fn run(session: &mut Session, commands: &[Command]) {
    for command in commands {
        let done = session.dispatch(command);
        done.unwrap_or_else(|error| panic!("{command:?}: {error}"));
    }
}

fn shift(from: (usize, usize), to: (usize, usize)) -> Command {
    Command::ClipMove {
        track: from.0.into(),
        scene: from.1.into(),
        to_track: to.0.into(),
        to_scene: to.1.into(),
    }
}

fn copy(from: (usize, usize), to: (usize, usize)) -> Command {
    Command::ClipCopy {
        track: from.0.into(),
        scene: from.1.into(),
        to_track: to.0.into(),
        to_scene: to.1.into(),
    }
}

fn duplicate(track: usize, scene: usize) -> Command {
    Command::ClipDuplicate {
        track: track.into(),
        scene: scene.into(),
    }
}

fn slot(project: &Project, (track, scene): (usize, usize)) -> Option<&Clip> {
    project.tracks[track - 1].clips[scene - 1].as_ref()
}

fn clip(session: &Session, at: (usize, usize)) -> Clip {
    let found = slot(session.project(), at);
    found.unwrap_or_else(|| panic!("{at:?} は空")).clone()
}

fn refused(session: &mut Session, command: &Command) -> CommandError {
    let before = session.clone();
    let error = session.dispatch(command).expect_err("refused");
    assert_eq!(*session, before, "{command:?} が何かを変えた");
    error
}

/// 起動の設定を、既定ではないものにする。`a` と `b` は、フォローアクションのすること。
fn dress(at: (usize, usize), a: FollowDeed<ClipRef>, b: FollowDeed<ClipRef>) -> Vec<Command> {
    let (track, scene) = (TrackRef::from(at.0), ClipRef::from(at.1));
    vec![
        Command::ClipSetLaunchMode {
            track,
            scene,
            mode: LaunchMode::Toggle,
        },
        Command::ClipSetLaunchQuantize {
            track,
            scene,
            quantize: Some(LaunchQuantize::TwoBars),
        },
        Command::ClipSetFollow {
            track,
            scene,
            count: 3,
            unit: FollowUnit::Bars,
            a,
            chance_a: 70,
            b,
            chance_b: 30,
        },
    ]
}

fn named(scene: usize) -> FollowDeed<ClipRef> {
    FollowDeed::Clip { clip: scene.into() }
}

fn deeds(session: &Session, at: (usize, usize)) -> [FollowDeed<ClipId>; 2] {
    let follow = clip(session, at).launch.follow.expect("follow");
    [follow.a, follow.b]
}

/// 編集 1 つを実行し、Undo 1 回で前に、Redo 1 回であとに、ID まで戻ることと、保存した履歴が読めることを確かめる。
fn one_step(session: &mut Session, command: &Command) {
    let before = session.project().clone();
    run(session, std::slice::from_ref(command));
    let after = session.project().clone();
    run(session, &[Command::Undo]);
    assert_eq!(*session.project(), before, "{command:?} の Undo");
    run(session, &[Command::Redo]);
    assert_eq!(*session.project(), after, "{command:?} の Redo");
    let json = serde_json::to_string(session).expect("json");
    let back: Session = serde_json::from_str(&json).expect("back");
    back.validate_history().expect("history");
    assert_eq!(after.validate(), Ok(()));
}

#[test]
fn a_moved_clip_is_the_same_clip_in_another_slot() {
    for (from, targets) in [((1, 1), [(1, 3), (2, 2)]), ((3, 1), [(3, 4), (4, 1)])] {
        for to in targets {
            let mut session = stage();
            run(
                &mut session,
                &dress(from, FollowDeed::Next, FollowDeed::Stop),
            );
            let moving = clip(&session, from);
            one_step(&mut session, &shift(from, to));
            assert_eq!(clip(&session, to), moving, "{from:?} → {to:?}");
            assert_eq!(slot(session.project(), from), None);
        }
    }
}

#[test]
fn a_copy_is_the_same_clip_under_new_ids() {
    for (from, targets) in [((1, 1), [(1, 3), (2, 2)]), ((3, 1), [(3, 4), (4, 1)])] {
        for to in targets {
            let mut session = stage();
            run(
                &mut session,
                &dress(from, FollowDeed::Next, FollowDeed::Stop),
            );
            if from.0 == 3 {
                let sound = |param, value| Command::ClipSetSound {
                    track: from.0.into(),
                    scene: from.1.into(),
                    param,
                    value,
                };
                let edits = [
                    sound(ClipParam::FadeInMs, 30.0),
                    Command::ClipSetRegion {
                        track: from.0.into(),
                        scene: from.1.into(),
                        start: 100,
                        end: 5_000,
                    },
                ];
                run(&mut session, &edits);
            }
            let original = clip(&session, from);
            one_step(&mut session, &copy(from, to));
            assert_eq!(clip(&session, from), original, "もとは変わらない");
            let made = clip(&session, to);
            assert!(made.id > original.id);
            assert_eq!((&made.name, made.launch), (&original.name, original.launch));
            assert_eq!(made.length_beats.to_bits(), original.length_beats.to_bits());
            assert_eq!(made.audio(), original.audio());
            assert_eq!(made.notes().len(), original.notes().len());
            for (new, old) in made.notes().iter().zip(original.notes()) {
                assert!(new.id > old.id);
                let values = |note: &Note| {
                    let Note {
                        pitch, velocity, ..
                    } = *note;
                    (pitch, note.start.to_bits(), note.length.to_bits(), velocity)
                };
                assert_eq!(values(new), values(old));
            }
            assert_eq!(session.project().assets.len(), 1, "アセットは増えない");
        }
    }
}

#[test]
fn a_duplicate_lands_in_the_first_empty_slot_below() {
    let mut session = stage();
    run(&mut session, &[put(1, 2, "taken")]);
    one_step(&mut session, &duplicate(1, 1));
    assert_eq!(clip(&session, (1, 3)).name, "notes");
    // 上の空きは使わない。下がすべて埋まれば、断る。
    run(&mut session, &[duplicate(1, 3)]);
    assert_eq!(clip(&session, (1, 4)).name, "notes");
    run(
        &mut session,
        &[Command::ClipClear {
            track: 1.into(),
            scene: 1.into(),
        }],
    );
    for scene in [2, 4] {
        let error = refused(&mut session, &duplicate(1, scene));
        assert!(
            matches!(error, CommandError::NoEmptySlotBelow { .. }),
            "{error}"
        );
    }
    one_step(&mut session, &duplicate(3, 1));
    assert_eq!(
        clip(&session, (3, 2)).audio(),
        clip(&session, (3, 1)).audio()
    );
}

#[test]
fn a_slot_that_is_taken_or_cannot_hold_the_clip_is_refused() {
    let mut session = stage();
    run(&mut session, &[put(2, 1, "other")]);
    for make in [shift, copy] {
        for (from, taken) in [((1, 1), (2, 1)), ((1, 1), (1, 1)), ((3, 1), (3, 1))] {
            let error = refused(&mut session, &make(from, taken));
            assert!(matches!(error, CommandError::SlotTaken { .. }), "{error}");
        }
        let error = refused(&mut session, &make((1, 1), (3, 2)));
        assert_eq!(
            error,
            CommandError::NeedsInstrumentTrack { track: 3.into() }
        );
        // 種類が合わないトラックでは、埋まっているかどうかより先に、種類を言う。
        let error = refused(&mut session, &make((3, 1), (1, 1)));
        assert_eq!(error, CommandError::NeedsAudioTrack { track: 1.into() });
        for bus in [5, 6] {
            for from in [(1, 1), (3, 1)] {
                let error = refused(&mut session, &make(from, (bus, 1)));
                assert!(matches!(error, CommandError::NoClips { .. }), "{error}");
            }
        }
        let error = refused(&mut session, &make((1, 2), (1, 3)));
        assert!(matches!(error, CommandError::EmptySlot { .. }), "{error}");
        let error = refused(&mut session, &make((1, 1), (9, 1)));
        assert!(matches!(error, CommandError::NoSuchTrack(_)), "{error}");
        let error = refused(&mut session, &make((1, 1), (1, 9)));
        assert!(matches!(error, CommandError::NoSuchScene(_)), "{error}");
    }
    let error = refused(&mut session, &duplicate(1, 2));
    assert!(matches!(error, CommandError::EmptySlot { .. }), "{error}");
}

/// トラック 1: 1 行めが 2 行めと自分を、2 行めが 1 行めと 2 行め (自分) を名指しする。
fn naming() -> (Session, [ClipId; 2]) {
    let mut session = stage();
    run(&mut session, &[put(1, 2, "second")]);
    run(&mut session, &dress((1, 1), named(2), named(1)));
    run(&mut session, &dress((1, 2), named(1), named(2)));
    let ids = [clip(&session, (1, 1)).id, clip(&session, (1, 2)).id];
    (session, ids)
}

#[test]
fn a_move_within_the_track_keeps_every_name() {
    let (mut session, [first, second]) = naming();
    let to = |clip| FollowDeed::Clip { clip };
    one_step(&mut session, &shift((1, 1), (1, 4)));
    assert_eq!(deeds(&session, (1, 4)), [to(second), to(first)]);
    assert_eq!(deeds(&session, (1, 2)), [to(first), to(second)]);
    let kept = clip(&session, (1, 2)).launch;
    assert_eq!(
        (kept.mode, kept.quantize),
        (LaunchMode::Toggle, Some(LaunchQuantize::TwoBars))
    );
}

#[test]
fn a_move_to_another_track_drops_the_names_that_would_cross_tracks() {
    let (mut session, [first, second]) = naming();
    let to = |clip| FollowDeed::Clip { clip };
    one_step(&mut session, &shift((1, 1), (2, 1)));
    assert_eq!(deeds(&session, (2, 1)), [FollowDeed::Nothing, to(first)]);
    assert_eq!(deeds(&session, (1, 2)), [FollowDeed::Nothing, to(second)]);
}

#[test]
fn a_copy_names_itself_where_the_original_named_itself() {
    let to = |clip| FollowDeed::Clip { clip };
    let (mut session, [first, second]) = naming();
    one_step(&mut session, &copy((1, 1), (1, 4)));
    let made = clip(&session, (1, 4)).id;
    assert_eq!(deeds(&session, (1, 4)), [to(second), to(made)]);
    assert_eq!(deeds(&session, (1, 1)), [to(second), to(first)]);
    assert_eq!(deeds(&session, (1, 2)), [to(first), to(second)]);

    let (mut session, _) = naming();
    one_step(&mut session, &copy((1, 1), (2, 1)));
    let made = clip(&session, (2, 1)).id;
    assert_eq!(deeds(&session, (2, 1)), [FollowDeed::Nothing, to(made)]);
}

#[test]
fn a_mapping_stays_on_its_slot() {
    let mut session = stage();
    let add = serde_json::json!({
        "type": "mapping_add",
        "source": {"input": null, "channel": 1, "control": {"note": 36}},
        "target": {"type": "clip_launch", "track": 1, "scene": 1},
    });
    run(
        &mut session,
        &[serde_json::from_value(add).expect("mapping")],
    );
    let mapped = session.project().mappings.clone();
    run(&mut session, &[shift((1, 1), (1, 3))]);
    assert_eq!(session.project().mappings, mapped);
    // もとのスロットは空なので、押すと止めるだけ。
    let press = mapped[0].press(session.project()).expect("press");
    assert!(matches!(press, Command::TrackStop { .. }), "{press:?}");
}

#[test]
fn a_moved_or_copied_clip_can_be_named_by_ids() {
    let mut session = stage();
    let (track, target) = {
        let project = session.project();
        (project.tracks[0].id, project.tracks[1].id)
    };
    let row: SceneRef = session.project().scenes[2].id.into();
    let id = clip(&session, (1, 1)).id;
    let moved = Command::ClipMove {
        track: track.into(),
        scene: id.into(),
        to_track: target.into(),
        to_scene: row,
    };
    run(&mut session, std::slice::from_ref(&moved));
    assert_eq!(clip(&session, (2, 3)).id, id);
    let error = refused(&mut session, &moved);
    assert!(matches!(error, CommandError::NoSuchClip { .. }), "{error}");
}

proptest! {
    #![proptest_config(aoto_cases::usual(256))]

    /// 移す・写す・複製する編集が、ほかの編集に混ざって続いても、クリップは役割の合うトラックにだけあり、
    /// 失敗は何も変えず、端まで Undo して Redo すると同じ状態に戻り、保存した履歴も読める。
    #[test]
    fn relocations_undo_validate_and_fail_cleanly(
        commands in prop::collection::vec(
            prop_oneof![6 => relocation(), 2 => audio_clips(), 1 => any_command()],
            0..50,
        )
    ) {
        let mut session = stage();
        for command in &commands {
            let before = session.clone();
            if session.dispatch(command).is_err() {
                prop_assert_eq!(&session, &before);
                continue;
            }
            prop_assert_eq!(session.project().validate(), Ok(()));
        }
        let after = session.project().clone();
        let mut undone = 0;
        while session.dispatch(&Command::Undo).is_ok() {
            undone += 1;
        }
        for _ in 0..undone {
            session.dispatch(&Command::Redo).expect("redo");
        }
        prop_assert_eq!(session.project(), &after);
        let json = serde_json::to_string(&session).expect("json");
        let back: Session = serde_json::from_str(&json).expect("back");
        prop_assert_eq!(back.validate_history(), Ok(()));
    }
}
