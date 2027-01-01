//! ランダムなコマンド列で、コアが守るべき性質を検査する。
//! ほかのクレートも使う性質 (保存して開き直す、鳴らす) は `crates/aoto-harness/tests/` にある。

#![cfg(test)]

use std::collections::BTreeSet;

use aoto_core::strategies::{any_command, direct, edit, runtime};
use aoto_core::{
    ChainPart, Command, CommandClass, CommandError, DeviceKind, Project, Session, TrackRole,
};
use proptest::prelude::*;
use proptest::strategy::ValueTree;
use proptest::test_runner::TestRunner;

fn assert_consistent(p: &Project) {
    assert!(p.tracks.len() <= aoto_core::MAX_TRACKS);
    // ループとパンチの範囲は、曲の上にあり、下限より長い。メトロノームの値は、範囲の中。
    for span in [p.transport.loop_range, p.transport.punch] {
        assert!(span.start >= 0.0 && span.end <= aoto_core::MAX_SONG_BEATS);
        assert!(span.end - span.start >= aoto_core::MIN_LOOP_BEATS);
        assert!(span.beats().is_some());
    }
    let metronome = p.transport.metronome;
    assert!(
        (aoto_core::MIN_METRONOME_DB..=aoto_core::MAX_METRONOME_DB).contains(&metronome.level_db)
    );
    assert!(metronome.count_in_bars <= aoto_core::MAX_COUNT_IN_BARS);
    // 割り当ては、どれもまだあるものを指し、同じ組は 1 つだけ。
    for (index, mapping) in p.mappings.iter().enumerate() {
        assert_eq!(p.map_target(mapping.target.by_id()), Ok(mapping.target));
        assert_eq!(mapping.current(p).is_some(), mapping.range.is_some());
        let same = |other: &aoto_core::Mapping| {
            (&other.source, other.target) == (&mapping.source, mapping.target)
        };
        assert_eq!(p.mappings.iter().position(same), Some(index));
    }
    for t in &p.tracks {
        let own = usize::from(t.role == TrackRole::Track);
        let slots = usize::from(t.role.has_clips());
        assert_eq!(t.clips.len(), p.scenes.len() * slots);
        // チェーン: 音源のあるトラックだけが、音源を 1 つと、その前にノートのデバイスを持つ。音源のほかは、合わせて上限まで。どの値も表の範囲。
        let notes = t.part(ChainPart::Notes).len();
        assert!(notes == 0 || own == 1);
        assert!((own..=aoto_core::MAX_EFFECTS_PER_TRACK + own).contains(&t.devices.len()));
        for (index, device) in t.devices.iter().enumerate() {
            let source = device.kind() == DeviceKind::Instrument;
            assert_eq!(source, own == 1 && index == notes);
            assert_eq!(device.kind().part() == ChainPart::Notes, index < notes);
            assert!(!(source && device.bypassed));
            device.settings.check().expect("in range");
        }
        for clip in t.clips.iter().flatten() {
            assert!(clip.length_beats > 0.0);
            for n in clip.notes() {
                assert!(n.start >= 0.0 && n.start < clip.length_beats && n.length > 0.0);
                assert!(n.pitch <= 127 && (1..=127).contains(&n.velocity));
            }
        }
    }
}

proptest! {
    #![proptest_config(aoto_cases::usual(256))]

    #[test]
    fn undo_restores_every_previous_state(cmds in prop::collection::vec(edit(), 0..40)) {
        let mut s = Session::demo();
        let mut history = vec![s.project().clone()];
        for c in &cmds {
            // 何も変えないものは、段にならない。
            if s.dispatch(c).is_ok() && history.last() != Some(s.project()) {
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
        let mut s = Session::demo();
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
        let mut s = Session::demo();
        for c in &cmds {
            let json = serde_json::to_string(c).expect("serialize");
            let back: Command = serde_json::from_str(&json).expect("deserialize");
            let _ = s.dispatch(&back);
        }
        let json = serde_json::to_string(&s).expect("serialize");
        let back: Session = serde_json::from_str(&json).expect("deserialize");
        // プロジェクト・履歴・revision・次に配る ID は往復する。再生の状態は書かれない
        // (tests/runtime.rs の `the_runtime_is_not_written_and_a_session_read_back_plays_nothing`)。
        prop_assert_eq!(serde_json::to_string(&back).expect("serialize"), json);
        prop_assert_eq!(back.project(), s.project());
        prop_assert_eq!((back.undo_depth(), back.redo_depth()), (s.undo_depth(), s.redo_depth()));
        prop_assert_eq!(back.position(), s.position());
        prop_assert_eq!(back.revision(), s.revision());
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
fn the_strategies_generate_every_command_in_its_own_class() {
    // Command の全 variant は、clap が CLI のサブコマンドとして知っている。
    let all: BTreeSet<String> =
        <Command as clap::Subcommand>::augment_subcommands(clap::Command::new("aoto"))
            .get_subcommands()
            .map(|sub| sub.get_name().replace('-', "_"))
            .collect();
    // いちばん出にくいものは、2000 回に 1 度ほど。種が替わっても、どれも出るだけ引く。
    let generated: BTreeSet<String> = samples(any_command(), 16_000).iter().map(kind).collect();
    let missing: Vec<_> = all.difference(&generated).collect();
    assert!(
        missing.is_empty(),
        "性質テストが作らない Command があります: {missing:?}\n\
         crates/aoto-core/src/strategies.rs に、通る値と通らない値の両方を作る行を足してください \
         (プロジェクトを変える編集なら edit()、再生の状態だけを変えるなら runtime())。\n\
         そうすると「失敗したコマンドは何も変えない」「Undo で戻る」「JSON を往復できる」が新しい Command にも検査されます。"
    );
    // 生成器の分け方は、型の分類 (Command::class) と同じ。
    for (strategy, class, name) in [
        (edit().boxed(), CommandClass::Edit, "edit()"),
        (runtime().boxed(), CommandClass::Runtime, "runtime()"),
    ] {
        for command in samples(strategy, 2000) {
            assert_eq!(
                command.class(),
                class,
                "{command:?} は strategies.rs の {name} が作りますが、Command::class は別の分類です。\n\
                 crates/aoto-core/src/command.rs の commands! の組 (edit か runtime か) と、生成器の置き場所をそろえてください。"
            );
        }
    }
}

#[test]
fn numbers_are_one_based_so_zero_is_never_valid() {
    let start = Session::demo();
    let mut checked = BTreeSet::new();
    for command in samples(direct(), 4000) {
        let json = serde_json::to_value(&command).expect("serialize");
        for field in ["track", "scene", "note"] {
            if json.get(field).is_none() {
                continue;
            }
            // パッドを鳴らすノートは、何番めかではなく、ノート番号。
            let keys = matches!(command, Command::PadAdd { .. } | Command::PadSetKeys { .. });
            if field == "note" && keys {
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
    let mut s = Session::demo();
    let rename = |track: usize| Command::TrackRename {
        track: track.into(),
        name: "X".to_owned(),
    };
    s.dispatch(&rename(1)).expect("first track");
    s.dispatch(&rename(6)).expect("last track");
    assert_eq!(
        s.dispatch(&rename(7)),
        Err(CommandError::NoSuchTrack(7.into()))
    );
    assert_eq!(
        s.dispatch(&rename(0)),
        Err(CommandError::NoSuchTrack(0.into()))
    );
    let names: Vec<_> = s.project().tracks.iter().map(|t| t.name.as_str()).collect();
    assert_eq!(names, ["X", "Bass", "Lead", "Pad", "Hats", "X"]);

    let launch = |scene: usize| Command::ClipLaunch {
        track: 1.into(),
        scene: scene.into(),
    };
    let playing = |s: &Session| s.runtime().playing_clip(&s.project().tracks[0]).cloned();
    s.dispatch(&launch(1)).expect("first scene");
    assert_eq!(playing(&s), s.project().tracks[0].clips[0]);
    s.dispatch(&launch(6)).expect("last scene");
    assert_eq!(playing(&s), s.project().tracks[0].clips[5]);
    assert_eq!(
        s.dispatch(&launch(7)),
        Err(CommandError::NoSuchScene(7.into()))
    );
    assert_eq!(
        s.dispatch(&launch(0)),
        Err(CommandError::NoSuchScene(0.into()))
    );

    let velocity = |note: usize| Command::NoteSetVelocity {
        track: 1.into(),
        scene: 1.into(),
        note: note.into(),
        velocity: 1,
    };
    s.dispatch(&velocity(1)).expect("first note");
    s.dispatch(&velocity(4)).expect("last note");
    assert!(s.dispatch(&velocity(5)).is_err());
    assert!(s.dispatch(&velocity(0)).is_err());
    let clip = s.project().tracks[0].clips[0].as_ref().expect("clip");
    let velocities: Vec<_> = clip.notes().iter().map(|n| n.velocity).collect();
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
fn notes_can_be_moved_resized_and_given_a_velocity() {
    let mut s = Session::demo();
    // デモの Bass / Drop は 8 個のノート (高さ 41、長さ 0.4)。
    for c in [
        Command::NoteMove {
            track: 2.into(),
            scene: 3.into(),
            note: 2.into(),
            pitch: 48,
            start: 3.75,
        },
        Command::NoteSetLength {
            track: 2.into(),
            scene: 3.into(),
            note: 2.into(),
            length: 2.0,
        },
        Command::NoteSetVelocity {
            track: 2.into(),
            scene: 3.into(),
            note: 2.into(),
            velocity: 30,
        },
    ] {
        s.dispatch(&c).expect("edit");
    }
    let clip = s.project().tracks[1].clips[2].as_ref().expect("clip");
    assert_eq!(clip.notes().len(), 8);
    let n = &clip.notes()[1];
    assert_eq!(
        (n.pitch, n.start, n.length, n.velocity),
        (48, 3.75, 2.0, 30)
    );
    // 他のノートは変わらない。
    assert_eq!((clip.notes()[0].pitch, clip.notes()[2].start), (41, 1.0));

    for bad in [
        Command::NoteMove {
            track: 2.into(),
            scene: 3.into(),
            note: 2.into(),
            pitch: 48,
            start: 4.0,
        },
        Command::NoteMove {
            track: 2.into(),
            scene: 3.into(),
            note: 9.into(),
            pitch: 48,
            start: 0.0,
        },
        Command::NoteSetLength {
            track: 2.into(),
            scene: 3.into(),
            note: 2.into(),
            length: 0.0,
        },
        Command::NoteSetVelocity {
            track: 2.into(),
            scene: 3.into(),
            note: 2.into(),
            velocity: 0,
        },
    ] {
        let before = s.clone();
        assert!(s.dispatch(&bad).is_err(), "{bad:?}");
        assert_eq!(s, before);
    }
}
