//! ランダムなコマンド列で、コアが守るべき性質を検査する。

#![cfg(test)]

use std::collections::BTreeSet;

use aoto_core::{Command, CommandError, Distortion, Filter, Instrument, Project, Session};
use clap::ValueEnum;
use proptest::prelude::*;
use proptest::strategy::ValueTree;
use proptest::test_runner::TestRunner;

/// enum の値すべてから選ぶ。値を足しても、ここは書き換えなくてよい。
fn any_value<T: ValueEnum + std::fmt::Debug + 'static>() -> impl Strategy<Value = T> {
    prop::sample::select(T::value_variants())
}

/// すべての編集コマンドを、通るものも通らないものも含めて作る。
/// Command に variant を足したら、ここにも足す (足し忘れは
/// `edit_generates_every_command` が失敗して教えてくれる)。
fn edit() -> impl Strategy<Value = Command> {
    let name = "[a-z]{1,6}";
    prop_oneof![
        name.prop_map(|name| Command::TrackAdd { name }),
        (0usize..9).prop_map(|track| Command::TrackRemove { track }),
        (0usize..9, name).prop_map(|(track, name)| Command::TrackRename { track, name }),
        (0usize..9, -80.0f32..30.0).prop_map(|(track, db)| Command::TrackSetGain { track, db }),
        (0usize..9, -6.0f32..60.0).prop_map(|(track, db)| Command::TrackSetDrive { track, db }),
        (0usize..9, any_value::<Instrument>())
            .prop_map(|(track, instrument)| Command::TrackSetInstrument { track, instrument }),
        (0usize..9, any_value::<Distortion>())
            .prop_map(|(track, distortion)| Command::TrackSetDistortion { track, distortion }),
        (0usize..9, 0u8..20).prop_map(|(track, bits)| Command::TrackSetCrushBits { track, bits }),
        (
            0usize..9,
            prop_oneof![Just(0.0f32), Just(-0.0f32), -100.0f32..60000.0]
        )
            .prop_map(|(track, hz)| Command::TrackSetCrushRate { track, hz }),
        (0usize..9, any_value::<Filter>())
            .prop_map(|(track, filter)| Command::TrackSetFilter { track, filter }),
        (0usize..9, 0.0f32..25000.0).prop_map(|(track, hz)| Command::TrackSetCutoff { track, hz }),
        (0usize..9, -0.5f32..1.5)
            .prop_map(|(track, amount)| Command::TrackSetResonance { track, amount }),
        (0usize..9, 0usize..9, -1.0f64..12.0).prop_map(|(track, scene, beats)| {
            Command::ClipSetLength {
                track,
                scene,
                beats,
            }
        }),
        (
            0usize..9,
            0usize..9,
            0u8..140,
            -1.0f64..8.0,
            -1.0f64..4.0,
            0u8..140
        )
            .prop_map(
                |(track, scene, pitch, start, length, velocity)| Command::NoteAdd {
                    track,
                    scene,
                    pitch,
                    start,
                    length,
                    velocity
                }
            ),
        (0usize..9, 0usize..9, 0usize..20).prop_map(|(track, scene, note)| Command::NoteRemove {
            track,
            scene,
            note
        }),
        (0usize..9, 0usize..9, 0usize..20, 0u8..140, -1.0f64..8.0).prop_map(
            |(track, scene, note, pitch, start)| Command::NoteMove {
                track,
                scene,
                note,
                pitch,
                start
            }
        ),
        (0usize..9, 0usize..9, 0usize..20, -1.0f64..4.0).prop_map(
            |(track, scene, note, length)| Command::NoteSetLength {
                track,
                scene,
                note,
                length
            }
        ),
        (0usize..9, 0usize..9, 0usize..20, 0u8..140).prop_map(|(track, scene, note, velocity)| {
            Command::NoteSetVelocity {
                track,
                scene,
                note,
                velocity,
            }
        }),
        (0usize..9, 0usize..9).prop_map(|(track, scene)| Command::NotesClear { track, scene }),
        (0usize..9).prop_map(|track| Command::TrackStop { track }),
        name.prop_map(|name| Command::SceneAdd { name }),
        (0usize..9).prop_map(|scene| Command::SceneLaunch { scene }),
        (0usize..9, 0usize..9, name).prop_map(|(track, scene, name)| Command::ClipSet {
            track,
            scene,
            name
        }),
        (0usize..9, 0usize..9).prop_map(|(track, scene)| Command::ClipClear { track, scene }),
        (0usize..9, 0usize..9).prop_map(|(track, scene)| Command::ClipLaunch { track, scene }),
        (0.0f64..1200.0).prop_map(|bpm| Command::TempoSet { bpm }),
    ]
}

fn any_command() -> impl Strategy<Value = Command> {
    prop_oneof![8 => edit(), 1 => Just(Command::Undo), 1 => Just(Command::Redo)]
}

fn assert_consistent(p: &Project) {
    assert!(p.tracks.len() <= aoto_core::MAX_TRACKS);
    for t in &p.tracks {
        assert_eq!(t.clips.len(), p.scenes.len());
        assert!(t.crush_bits <= aoto_core::MAX_CRUSH_BITS);
        assert!(t.crush_rate_hz == 0.0 || t.crush_rate_hz >= aoto_core::MIN_CRUSH_RATE_HZ);
        assert!(t.crush_rate_hz <= aoto_core::MAX_CRUSH_RATE_HZ);
        assert!((aoto_core::MIN_CUTOFF_HZ..=aoto_core::MAX_CUTOFF_HZ).contains(&t.cutoff_hz));
        assert!((0.0..=1.0).contains(&t.resonance));
        if let Some(scene) = t.playing {
            assert!(t.clips[scene - 1].is_some(), "playing an empty slot");
        }
        for clip in t.clips.iter().flatten() {
            assert!(clip.length_beats > 0.0);
            for n in &clip.notes {
                assert!(n.start >= 0.0 && n.start < clip.length_beats && n.length > 0.0);
                assert!(n.pitch <= 127 && (1..=127).contains(&n.velocity));
            }
        }
    }
}

proptest! {
    #[test]
    fn undo_restores_every_previous_state(cmds in prop::collection::vec(edit(), 0..40)) {
        let mut s = Session::new(Project::demo());
        let mut history = vec![s.project().clone()];
        for c in &cmds {
            if s.dispatch(c).is_ok() {
                history.push(s.project().clone());
            }
        }
        for expected in history.iter().rev().skip(1) {
            s.dispatch(&Command::Undo).expect("undo");
            prop_assert_eq!(s.project(), expected);
        }
        prop_assert!(s.dispatch(&Command::Undo).is_err());
        for expected in history.iter().skip(1) {
            s.dispatch(&Command::Redo).expect("redo");
            prop_assert_eq!(s.project(), expected);
        }
    }

    #[test]
    fn state_stays_consistent_and_failures_change_nothing(
        cmds in prop::collection::vec(any_command(), 0..60)
    ) {
        let mut s = Session::new(Project::demo());
        for c in &cmds {
            let before = s.clone();
            if s.dispatch(c).is_err() {
                prop_assert_eq!(&s, &before);
            }
            assert_consistent(s.project());
        }
    }

    #[test]
    fn commands_and_sessions_survive_json(cmds in prop::collection::vec(any_command(), 0..30)) {
        let mut s = Session::new(Project::demo());
        for c in &cmds {
            let json = serde_json::to_string(c).expect("serialize");
            let back: Command = serde_json::from_str(&json).expect("deserialize");
            let _ = s.dispatch(&back);
        }
        let json = serde_json::to_string(&s).expect("serialize");
        let back: Session = serde_json::from_str(&json).expect("deserialize");
        prop_assert_eq!(back, s);
    }

    // コマンドで作れる状態は、必ず保存して開き直せて、そのまま鳴らせる。
    // 読み込み時の検査 (aoto-file) がコマンドより厳しくなったら、ここで見つかる。
    #[test]
    fn whatever_commands_build_passes_the_file_checks_and_plays(
        cmds in prop::collection::vec(any_command(), 0..60)
    ) {
        let mut s = Session::new(Project::demo());
        for c in &cmds {
            let _ = s.dispatch(c);
        }
        let json = serde_json::to_string(&s).expect("serialize");
        let loaded: Session = serde_json::from_str(&json).expect("deserialize");
        prop_assert_eq!(aoto_file::validation::validate(&loaded), Ok(()));
        prop_assert_eq!(&loaded, &s);

        let mut engine = aoto_engine::Engine::new(48_000);
        let mut out = [0.0f32; 256];
        for _ in 0..4 {
            engine.render(loaded.project(), &mut out);
            prop_assert!(out.iter().all(|x| x.is_finite()));
        }
    }
}

/// Command の名前 (JSON の `type`)。
fn kind(command: &Command) -> String {
    serde_json::to_value(command).expect("serialize")["type"]
        .as_str()
        .expect("type")
        .to_owned()
}

/// `strategy` から決まった乱数で `count` 個取り出す。
fn samples(strategy: impl Strategy<Value = Command>, count: usize) -> Vec<Command> {
    let mut runner = TestRunner::deterministic();
    (0..count)
        .map(|_| strategy.new_tree(&mut runner).expect("generate").current())
        .collect()
}

#[test]
fn edit_generates_every_command() {
    // Command の全 variant は、clap が CLI のサブコマンドとして知っている。
    let all: BTreeSet<String> =
        <Command as clap::Subcommand>::augment_subcommands(clap::Command::new("aoto"))
            .get_subcommands()
            .map(|sub| sub.get_name().replace('-', "_"))
            .collect();
    let generated: BTreeSet<String> = samples(any_command(), 4000).iter().map(kind).collect();
    let missing: Vec<_> = all.difference(&generated).collect();
    assert!(
        missing.is_empty(),
        "性質テストが作らない Command があります: {missing:?}\n\
         crates/aoto-core/tests/properties.rs の edit() に、通る値と通らない値の両方を作る行を足してください。\n\
         そうすると「失敗したコマンドは何も変えない」「Undo で戻る」「JSON を往復できる」が新しい Command にも検査されます。"
    );
}

#[test]
fn numbers_are_one_based_so_zero_is_never_valid() {
    let start = Session::new(Project::demo());
    let mut checked = BTreeSet::new();
    for command in samples(edit(), 4000) {
        let json = serde_json::to_value(&command).expect("serialize");
        for field in ["track", "scene", "note"] {
            if json.get(field).is_none() {
                continue;
            }
            let mut zeroed = json.clone();
            zeroed[field] = 0.into();
            let zeroed: Command = serde_json::from_value(zeroed).expect("deserialize");
            let mut session = start.clone();
            assert!(
                session.dispatch(&zeroed).is_err(),
                "{zeroed:?}: {field} は 1 始まりなので、0 はエラーでなければいけません"
            );
            assert_eq!(session, start, "{zeroed:?}");
            checked.insert((kind(&command), field));
        }
    }
    assert!(checked.len() > 20, "{checked:?}");
}

#[test]
fn number_one_is_the_first_and_the_count_is_the_last() {
    // デモは 6 トラック x 6 シーン。Kick / Intro (1, 1) には 4 つのノートがある。
    let mut s = Session::new(Project::demo());
    let rename = |track: usize| Command::TrackRename {
        track,
        name: "X".to_owned(),
    };
    s.dispatch(&rename(1)).expect("first track");
    s.dispatch(&rename(6)).expect("last track");
    assert_eq!(s.dispatch(&rename(7)), Err(CommandError::NoSuchTrack(7)));
    assert_eq!(s.dispatch(&rename(0)), Err(CommandError::NoSuchTrack(0)));
    let names: Vec<_> = s.project().tracks.iter().map(|t| t.name.as_str()).collect();
    assert_eq!(names, ["X", "Bass", "Lead", "Pad", "Hats", "X"]);

    let launch = |scene: usize| Command::ClipLaunch { track: 1, scene };
    s.dispatch(&launch(1)).expect("first scene");
    assert_eq!(s.project().tracks[0].playing, Some(1));
    s.dispatch(&launch(6)).expect("last scene");
    assert_eq!(s.project().tracks[0].playing, Some(6));
    assert_eq!(s.dispatch(&launch(7)), Err(CommandError::NoSuchScene(7)));
    assert_eq!(s.dispatch(&launch(0)), Err(CommandError::NoSuchScene(0)));

    let velocity = |note: usize| Command::NoteSetVelocity {
        track: 1,
        scene: 1,
        note,
        velocity: 1,
    };
    s.dispatch(&velocity(1)).expect("first note");
    s.dispatch(&velocity(4)).expect("last note");
    assert!(s.dispatch(&velocity(5)).is_err());
    assert!(s.dispatch(&velocity(0)).is_err());
    let clip = s.project().tracks[0].clips[0].as_ref().expect("clip");
    let velocities: Vec<_> = clip.notes.iter().map(|n| n.velocity).collect();
    assert_eq!(velocities, [1, 100, 100, 1]);
}

#[test]
fn track_count_is_capped() {
    let mut s = Session::default();
    for i in 0..aoto_core::MAX_TRACKS {
        s.dispatch(&Command::TrackAdd {
            name: format!("T{i}"),
        })
        .expect("add");
    }
    let before = s.clone();
    assert!(s
        .dispatch(&Command::TrackAdd {
            name: "one too many".to_owned()
        })
        .is_err());
    assert_eq!(s, before);
}

#[test]
fn project_files_from_before_sound_shaping_still_load() {
    let old = r#"{"tempo":120.0,"scenes":[],"tracks":[
        {"name":"Bass","gain_db":-3.0,"drive_db":12.0,"clips":[],"playing":null}]}"#;
    let p: Project = serde_json::from_str(old).expect("old file");
    let t = &p.tracks[0];
    assert_eq!(t.instrument, Instrument::Saw);
    assert_eq!(t.distortion, Distortion::Fold);
    assert_eq!(t.filter, Filter::Off);
    assert_eq!((t.crush_bits, t.crush_rate_hz), (0, 0.0));
    assert_eq!(t.cutoff_hz, 1000.0);
}

#[test]
fn notes_can_be_moved_resized_and_given_a_velocity() {
    let mut s = Session::new(Project::demo());
    // デモの Bass / Drop は 8 個のノート (高さ 41、長さ 0.4)。
    for c in [
        Command::NoteMove {
            track: 2,
            scene: 3,
            note: 2,
            pitch: 48,
            start: 3.75,
        },
        Command::NoteSetLength {
            track: 2,
            scene: 3,
            note: 2,
            length: 2.0,
        },
        Command::NoteSetVelocity {
            track: 2,
            scene: 3,
            note: 2,
            velocity: 30,
        },
    ] {
        s.dispatch(&c).expect("edit");
    }
    let clip = s.project().tracks[1].clips[2].as_ref().expect("clip");
    assert_eq!(clip.notes.len(), 8);
    let n = &clip.notes[1];
    assert_eq!(
        (n.pitch, n.start, n.length, n.velocity),
        (48, 3.75, 2.0, 30)
    );
    // 他のノートは変わらない。
    assert_eq!((clip.notes[0].pitch, clip.notes[2].start), (41, 1.0));

    for bad in [
        Command::NoteMove {
            track: 2,
            scene: 3,
            note: 2,
            pitch: 48,
            start: 4.0,
        },
        Command::NoteMove {
            track: 2,
            scene: 3,
            note: 9,
            pitch: 48,
            start: 0.0,
        },
        Command::NoteSetLength {
            track: 2,
            scene: 3,
            note: 2,
            length: 0.0,
        },
        Command::NoteSetVelocity {
            track: 2,
            scene: 3,
            note: 2,
            velocity: 0,
        },
    ] {
        let before = s.clone();
        assert!(s.dispatch(&bad).is_err(), "{bad:?}");
        assert_eq!(s, before);
    }
}
