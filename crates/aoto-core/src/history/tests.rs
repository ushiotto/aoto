use super::*;
use crate::change::{places_of, Place};
use crate::difference::tests::{commands, stage};
use crate::ids::{DeviceId, Host, IdAllocator, Raw, TrackId};
use crate::mixer::MixParam;
use crate::parameters::ParamId;
use crate::project::{Clip, ClipContent};
use crate::song::ClipAt;
use crate::{Command, Session};

fn tempo(before: f64, after: f64) -> Vec<Change> {
    vec![Change::Tempo { before, after }]
}

/// 前のものを、うしろから 1 つずつ見る [`condensed`]。つまみで引いても、これと同じになる。
fn condensed_one_by_one(changes: Vec<Change>) -> Vec<Change> {
    let mut kept: Vec<Change> = Vec::new();
    for change in changes {
        let joined = kept.iter_mut().rev().find_map(|own| {
            let joined = own.followed_by(&change)?;
            Some((own, joined))
        });
        match joined {
            Some((own, joined)) => *own = joined,
            None => kept.push(change),
        }
    }
    kept
}

/// トラック 3 本の、つまみと線の書き換え。
fn any_turn() -> impl proptest::strategy::Strategy<Value = Command> {
    use proptest::prelude::*;
    let param = || prop_oneof![Just(MixParam::Pan), Just(MixParam::VolumeDb)];
    let value = || (0_u8..4).prop_map(|own| f32::from(own) / 4.0);
    let line = (
        1_usize..=3,
        param(),
        prop::collection::vec(value(), 1..3),
        any::<bool>(),
    );
    prop_oneof![
        4 => (1_usize..=3, param(), value()).prop_map(|(track, param, value)| Command::TrackSetMix {
            track: track.into(),
            param,
            value,
        }),
        1 => value().prop_map(|volume_db| Command::MasterSetVolume { volume_db }),
        3 => line.prop_map(|(track, param, values, in_song)| Command::EnvelopeSet {
            track: track.into(),
            scene: if in_song { crate::LineHome::Song } else { 1.into() },
            target: crate::EnvelopeTarget::TrackMix { param },
            points: (0_u32..).zip(values).map(|(at, own)| format!("{at}:{own}").parse().expect("a point")).collect(),
        }),
    ]
}

proptest::proptest! {
    #![proptest_config(aoto_cases::usual(256))]

    #[test]
    fn condensing_by_dial_is_the_same_as_looking_at_every_change(
        turns in proptest::collection::vec(any_turn(), 1..60),
    ) {
        let mut session = Session::default();
        session.dispatch(&Command::SceneAdd { name: "A".to_owned() }).expect("scene");
        for name in ["1", "2", "3"] {
            session.dispatch(&Command::TrackAdd { name: name.to_owned() }).expect("track");
        }
        for track in 1..=3_usize {
            let name = "c".to_owned();
            session.dispatch(&Command::ClipSet { track: track.into(), scene: 1.into(), name }).expect("clip");
        }
        let mut changes = Vec::new();
        for turn in &turns {
            let mut project = session.project().clone();
            let mut ids = IdAllocator::after(project.max_id());
            let crate::command::Route::Edit(edit) = turn.route() else { panic!("an edit") };
            let planned = project.plan(edit, &mut ids).expect("plan");
            apply_all(&planned, &mut project, Direction::Forward).expect("apply");
            changes.extend(planned);
            session.dispatch(turn).expect("turn");
        }
        let own: Vec<_> = changes.into_iter().filter_map(|own| Some((dial_of(&own)?, own))).collect();
        let slow = condensed_one_by_one(own.iter().map(|own| own.1.clone()).collect());
        proptest::prop_assert_eq!(condensed(own), slow);
    }
}

/// 上限を小さくして、古い段から捨てられることを見る。
#[test]
fn the_oldest_entries_are_evicted_and_the_rest_still_undo_and_redo() {
    let one = Entry {
        position: Position(1),
        changes: tempo(1.0, 2.0),
    }
    .bytes();
    let budget = one * 3;
    let mut history = History::default();
    let mut project = Project::default();
    let mut states = vec![project.clone()];
    for step in 0..10 {
        let changes = tempo(project.tempo, 100.0 + f64::from(step));
        apply_all(&changes, &mut project, Direction::Forward).expect("apply");
        let position = history.fresh_position().expect("position");
        history.record(position, changes, Grouping::Gesture(None), budget);
        states.push(project.clone());
        assert!(
            history.bytes() <= budget,
            "step {step}: {}",
            history.bytes()
        );
    }
    assert_eq!(history.undo_depth(), 3);
    assert_eq!(history.bytes(), one * 3);
    // 残った 3 段は、取り消せて、やり直せる。捨てた段より前には戻れない。
    for expected in states.iter().rev().skip(1).take(3) {
        history.undo(&mut project).expect("undo");
        assert_eq!(&project, expected);
    }
    assert_eq!(history.undo(&mut project), Err(CommandError::NothingToUndo));
    assert_eq!(
        history.position(),
        Position(7),
        "捨てた最後の段のあとの位置"
    );
    for expected in states.iter().skip(8) {
        history.redo(&mut project).expect("redo");
        assert_eq!(&project, expected);
    }
    history
        .validate(&project, 1)
        .expect("捨てたあとの履歴も検査を通る");
}

#[test]
fn the_newest_entry_stays_even_when_it_alone_is_over_the_budget() {
    let mut history = History::default();
    for step in 0..3 {
        let position = history.fresh_position().expect("position");
        history.record(
            position,
            tempo(1.0, f64::from(step) + 2.0),
            Grouping::Gesture(None),
            1,
        );
        assert_eq!(history.undo_depth(), 1);
    }
    assert_eq!(history.position(), Position(3));
}

#[test]
fn the_byte_count_is_the_sum_of_the_entries_through_edits_undo_redo_and_json() {
    let mut session = Session::demo();
    let sum = |session: &Session| {
        let history = &session.history;
        history
            .undo
            .iter()
            .chain(&history.redo)
            .map(Entry::bytes)
            .sum::<usize>()
    };
    let commands = [
        Command::TempoSet { bpm: 100.0 },
        Command::TrackRemove { track: 2.into() },
        Command::Undo,
        Command::NotesClear {
            track: 1.into(),
            scene: 1.into(),
        },
        Command::Undo,
        Command::Redo,
        Command::TrackAdd {
            name: "New".to_owned(),
        },
    ];
    for command in &commands {
        session.dispatch(command).expect("dispatch");
        assert_eq!(session.history_bytes(), sum(&session), "{command:?}");
        let json = serde_json::to_string(&session).expect("json");
        let back: Session = serde_json::from_str(&json).expect("back");
        assert_eq!(back.history_bytes(), session.history_bytes());
    }
    assert!(session.history_bytes() > 0);
}

/// 覚えた場所は、どの変更のあとでも、いまの場所と同じか、忘れている。どちらの向きでも。
#[test]
fn remembered_places_are_forgotten_when_clips_move() {
    use proptest::test_runner::{Config, RngAlgorithm, TestRng, TestRunner};
    let start = stage();
    let mut runner = TestRunner::new_with_rng(
        Config {
            failure_persistence: None,
            ..aoto_cases::usual(200)
        },
        TestRng::deterministic_rng(RngAlgorithm::ChaCha),
    );
    let forgot = std::cell::RefCell::new(BTreeMap::<&str, usize>::new());
    let done = runner.run(&commands(), |commands| {
        let mut session = start.clone();
        let mut project = start.project().clone();
        let mut places = Places::default();
        let mut turn = |change: &Change, project: &mut Project, direction| {
            // 2 度尋ねて、表を作らせる。
            let clip = places_of(project).next().map(|(clip, _)| clip);
            for clip in [clip, clip].into_iter().flatten() {
                places.of(project, clip);
            }
            let applied = change.apply(project, &mut places, direction);
            applied.expect("a change of the history");
            if let Places::Known(known) = &places {
                assert_eq!(known, &places_of(project).collect(), "{change:?}");
            } else if change.moves_clips() {
                let name = match change {
                    Change::TrackAdded { .. } => "track added",
                    Change::TrackRemoved { .. } => "track removed",
                    Change::SceneAdded { .. } => "scene added",
                    Change::SceneRemoved { .. } => "scene removed",
                    Change::TrackMoved { .. } => "track moved",
                    Change::SceneMoved { .. } => "scene moved",
                    Change::Slot { .. } => "slot",
                    _ => "song",
                };
                *forgot.borrow_mut().entry(name).or_default() += 1;
            }
        };
        for command in &commands {
            let position = session.position();
            if session.dispatch(command).is_err() || session.position() == position {
                continue;
            }
            let step = &session.history.undo.back().expect("a step").changes;
            for change in step {
                turn(change, &mut project, Direction::Forward);
                turn(change, &mut project, Direction::Back);
                turn(change, &mut project, Direction::Forward);
            }
            assert_eq!(&project, session.project());
        }
        Ok(())
    });
    done.unwrap_or_else(|error| panic!("{error}"));
    let forgot = forgot.into_inner();
    assert_eq!(forgot.len(), 8, "{forgot:?}");
    assert!(forgot.values().all(|count| *count >= 5), "{forgot:?}");
}

/// 古い表を渡しても、頼んだクリップを返す。1 度だけの問いでは、表を作らない。
#[test]
fn a_stale_place_is_never_trusted() {
    let mut project = stage().project().clone();
    let mut places = Places::default();
    let all: Vec<ClipId> = places_of(&project).map(|(clip, _)| clip).collect();
    places.of(&mut project, all[0]);
    assert!(matches!(places, Places::Asked));
    places.of(&mut project, all[0]);
    // 覚えたまま、トラックを入れ替える。
    project.tracks.swap(0, 1);
    project.tracks[2].clips[0] = None;
    let now: BTreeMap<ClipId, Place> = places_of(&project).collect();
    assert!(matches!(&places, Places::Known(known) if *known != now));
    for clip in all {
        assert_eq!(places.of(&mut project, clip), now.get(&clip).copied());
    }
}

/// レビュー (#82): `notes-clear` の「あと」は、ノートの並びを写してから空にしていたので、
/// 4096 ノートぶんの容量を持ったままだった。履歴の大きさ ([`History::bytes`]) は中身で数えるので、
/// 数えられないメモリが残る。容量は、メモリの確保のしかたによらず 0 と言える。
#[test]
fn a_cleared_clip_in_the_history_holds_no_spare_capacity() {
    let mut session = Session::demo();
    let (track, scene) = (1.into(), 1.into());
    let notes = session.project().tracks[0].clips[0]
        .as_ref()
        .expect("clip")
        .notes()
        .len();
    assert!(notes > 0);
    session
        .dispatch(&Command::NotesClear { track, scene })
        .expect("clear");
    let entry = session.history.undo.back().expect("entry");
    let [Change::Slot {
        before: Some(before),
        after: Some(after),
        ..
    }] = entry.changes.as_slice()
    else {
        panic!("{:?}", entry.changes);
    };
    assert_eq!(before.notes().len(), notes);
    assert!(matches!(&after.content, ClipContent::Notes(notes) if notes.capacity() == 0));
    // 数えた大きさは、中身の大きさ (ノート `notes` 個ぶんが 1 度だけ入る)。
    let counted = size_of::<Entry>()
        + size_of::<Change>()
        + 2 * size_of::<Clip>()
        + before.name.len()
        + after.name.len()
        + size_of_val(before.notes());
    assert_eq!(session.history_bytes(), counted);
}

/// 写したクリップも、中身より大きな容量を履歴に持たない。
#[test]
fn a_copied_clip_in_the_history_holds_no_spare_capacity() {
    let mut session = Session::demo();
    let (track, scene) = (1.into(), 1.into());
    let commands = [
        Command::SceneAdd {
            name: "S".to_owned(),
        },
        Command::NoteAdd {
            track,
            scene,
            pitch: 60,
            start: 0.0,
            length: 1.0,
            velocity: 100,
        },
        Command::ClipDuplicate { track, scene },
    ];
    for command in &commands {
        session.dispatch(command).expect("edit");
    }
    let entry = session.history.undo.back().expect("entry");
    let [Change::Slot {
        after: Some(copy), ..
    }] = entry.changes.as_slice()
    else {
        panic!("{:?}", entry.changes);
    };
    assert!(matches!(&copy.content, ClipContent::Notes(notes)
        if notes.len() == 5 && notes.capacity() == notes.len()));
}

/// まとめた変更は、2 つを続けて適用したのと同じ。まとめられないものは `None`。
#[test]
fn two_changes_become_one_only_when_the_one_does_exactly_what_the_two_do() {
    let tempo = |before: f64, after: f64| Change::Tempo { before, after };
    assert_eq!(
        tempo(120.0, 100.0).followed_by(&tempo(100.0, 90.0)),
        Some(tempo(120.0, 90.0))
    );
    assert_eq!(
        tempo(120.0, 100.0).followed_by(&tempo(110.0, 90.0)),
        None,
        "値がつながっていない"
    );
    let length = |scene: usize, before: f64, after: f64| Change::ClipLength {
        track: 1,
        at: ClipAt::Scene(scene),
        before,
        after,
    };
    assert_eq!(
        length(1, 4.0, 8.0).followed_by(&length(1, 8.0, 2.0)),
        Some(length(1, 4.0, 2.0))
    );
    assert_eq!(length(1, 4.0, 8.0).followed_by(&length(2, 8.0, 2.0)), None);
    assert_eq!(length(1, 4.0, 8.0).followed_by(&tempo(8.0, 2.0)), None);
    let param = |param: ParamId, before: f32, after: f32| Change::Param {
        track_id: Host::Track(TrackId::from_raw(1)),
        device_id: DeviceId::from_raw(5),
        param,
        before: before.into(),
        after: after.into(),
    };
    let gain = |before: f32, after: f32| param(ParamId::GainDb, before, after);
    assert_eq!(
        gain(0.0, 4.0).followed_by(&gain(4.0, 5.0)),
        Some(gain(0.0, 5.0))
    );
    assert_eq!(
        gain(0.0, 4.0).followed_by(&param(ParamId::CutoffHz, 4.0, 6.0)),
        None,
        "同じデバイスでも、別のパラメータ"
    );
    assert_eq!(
        gain(0.0, 0.0).followed_by(&gain(-0.0, 1.0)),
        None,
        "0.0 と -0.0 はつながっていない"
    );
    assert_eq!(
        gain(0.0, 4.0).followed_by(&gain(4.0, 4.0)),
        Some(gain(0.0, 4.0)),
        "値を変えなかった変更は、同じパラメータの続きになる"
    );
    assert_eq!(
        gain(0.0, 4.0).followed_by(&param(ParamId::CutoffHz, 4.0, 4.0)),
        None,
        "値を変えなくても、別のパラメータの続きにはならない"
    );
    let other_device = Change::Param {
        track_id: Host::Track(TrackId::from_raw(1)),
        device_id: DeviceId::from_raw(4),
        param: ParamId::GainDb,
        before: 4.0.into(),
        after: 5.0.into(),
    };
    assert_eq!(gain(0.0, 4.0).followed_by(&other_device), None);
}

#[test]
fn a_change_that_does_not_fit_the_project_is_refused_and_changes_nothing() {
    let mut project = Project::demo();
    let before = project.clone();
    let changes = vec![
        Change::Tempo {
            before: 174.0,
            after: 100.0,
        },
        Change::Tempo {
            before: 999.0,
            after: 120.0,
        },
    ];
    let error = apply_all(&changes, &mut project, Direction::Forward).expect_err("mismatch");
    assert!(matches!(error, CommandError::BrokenHistory(_)), "{error}");
    assert_eq!(project, before, "先に適用した変更も戻る");
}
