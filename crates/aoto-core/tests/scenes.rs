//! シーンを挿す・名前を変える・消す・動かす・複製する (#369): 行のクリップ、ID、名指し、割り当て、再生、取り消し。

#![cfg(test)]

use aoto_core::strategies::{any_command, audio_clips, relocation, scenery};
use aoto_core::{
    ActiveReport, Clip, ClipId, ClipOrigin, ClipRef, Command, CommandError, FollowDeed, FollowUnit,
    LaneReport, LaunchAction, LaunchReport, Project, SceneDeed, SceneFollowUnit, SceneId, SceneRef,
    Session, TimeSignature,
};
use proptest::prelude::*;
use serde_json::json;

fn run(session: &mut Session, commands: &[Command]) {
    for command in commands {
        let done = session.dispatch(command);
        done.unwrap_or_else(|error| panic!("{command:?}: {error}"));
    }
}

fn command(value: serde_json::Value) -> Command {
    serde_json::from_value(value.clone()).unwrap_or_else(|error| panic!("{value}: {error}"))
}

/// トラック 1 と 2、リターン 3。シーンは A から D。トラック 1 は A・B・D に、トラック 2 は B に、ノートのあるクリップ。
fn stage() -> Session {
    let mut session = Session::default();
    let mut commands = vec![
        json!({"type": "track_add", "name": "one"}),
        json!({"type": "track_add", "name": "two"}),
        json!({"type": "return_add", "name": "three"}),
    ];
    for name in ["A", "B", "C", "D"] {
        commands.push(json!({"type": "scene_add", "name": name}));
    }
    for (track, scene, name) in [(1, 1, "a"), (1, 2, "b"), (1, 4, "d"), (2, 2, "other")] {
        commands.push(json!({"type": "clip_set", "track": track, "scene": scene, "name": name}));
        commands.push(
            json!({"type": "note_add", "track": track, "scene": scene, "pitch": 60,
            "start": 0.0, "length": 1.0, "velocity": 100}),
        );
    }
    let commands: Vec<Command> = commands.into_iter().map(command).collect();
    run(&mut session, &commands);
    session
}

/// 行ごとに、シーンの名前と、トラック 1・2 のクリップの名前 (空なら `-`)。
fn rows(session: &Session) -> Vec<String> {
    let project = session.project();
    let name = |track: usize, row: usize| {
        let clip = project.tracks[track].clips[row].as_ref();
        clip.map_or("-", |clip| &clip.name)
    };
    let rows = project.scenes.iter().enumerate();
    rows.map(|(row, scene)| format!("{} {} {}", scene.name, name(0, row), name(1, row)))
        .collect()
}

fn clip(session: &Session, track: usize, scene: usize) -> &Clip {
    let slot = &session.project().tracks[track - 1].clips[scene - 1];
    slot.as_ref().expect("a clip")
}

fn scene(session: &Session, number: usize) -> SceneId {
    session.project().scenes[number - 1].id
}

fn shift(scene: usize, position: usize) -> Command {
    Command::SceneMove {
        scene: scene.into(),
        position,
    }
}

fn remove(scene: usize) -> Command {
    Command::SceneRemove {
        scene: scene.into(),
    }
}

fn duplicate(scene: usize) -> Command {
    Command::SceneDuplicate {
        scene: scene.into(),
    }
}

fn insert(position: usize) -> Command {
    Command::SceneInsert {
        position,
        name: "new".to_owned(),
    }
}

/// トラック 1 の `scene` に、`a` か `b` をするフォローアクションを付ける。
fn follow(scene: usize, a: FollowDeed<ClipRef>, b: FollowDeed<ClipRef>) -> Command {
    Command::ClipSetFollow {
        track: 1.into(),
        scene: scene.into(),
        count: 1,
        unit: FollowUnit::Loops,
        a,
        chance_a: 50,
        b,
        chance_b: 50,
    }
}

fn named(scene: usize) -> FollowDeed<ClipRef> {
    FollowDeed::Clip { clip: scene.into() }
}

fn deeds(session: &Session, scene: usize) -> [FollowDeed<ClipId>; 2] {
    let follow = clip(session, 1, scene).launch.follow.expect("follow");
    [follow.a, follow.b]
}

/// 1 段の編集で、Undo と Redo は、どちらの状態へも ID まで戻る。
fn one_step(session: &mut Session, command: &Command) {
    let before = session.project().clone();
    let depth = session.undo_depth();
    run(session, std::slice::from_ref(command));
    let after = session.project().clone();
    assert_eq!(session.undo_depth(), depth + 1);
    assert_eq!(after.validate(), Ok(()));
    run(session, &[Command::Undo]);
    assert_eq!(*session.project(), before);
    run(session, &[Command::Redo]);
    assert_eq!(*session.project(), after);
    assert_eq!(session.validate_history(), Ok(()));
}

#[test]
fn a_scene_takes_its_whole_row_with_it() {
    for (from, to, expected) in [
        (1, 3, ["B b other", "C - -", "A a -", "D d -"]),
        (4, 1, ["D d -", "A a -", "B b other", "C - -"]),
        (2, 4, ["A a -", "C - -", "D d -", "B b other"]),
        (3, 2, ["A a -", "C - -", "B b other", "D d -"]),
    ] {
        let mut session = stage();
        let id = scene(&session, from);
        one_step(&mut session, &shift(from, to));
        assert_eq!(rows(&session), expected, "{from} -> {to}");
        assert_eq!(scene(&session, to), id);
    }
}

#[test]
fn a_scene_goes_in_at_any_place_and_takes_a_name() {
    let mut session = stage();
    one_step(&mut session, &insert(2));
    assert_eq!(
        rows(&session),
        ["A a -", "new - -", "B b other", "C - -", "D d -"]
    );
    one_step(&mut session, &insert(6));
    assert_eq!(session.project().scenes[5].name, "new");
    let rename = Command::SceneRename {
        scene: scene(&session, 3).into(),
        name: "chorus".to_owned(),
    };
    one_step(&mut session, &rename);
    assert_eq!(rows(&session)[2], "chorus b other");
}

#[test]
fn a_duplicate_is_the_same_row_right_below_under_new_ids() {
    let mut session = stage();
    run(&mut session, &[follow(2, named(2), named(4))]);
    let (own, next) = (clip(&session, 1, 2).id, clip(&session, 1, 4).id);
    one_step(&mut session, &duplicate(2));
    assert_eq!(
        rows(&session),
        ["A a -", "B b other", "B b other", "C - -", "D d -"]
    );
    let copy = clip(&session, 1, 3);
    assert_ne!(copy.id, own);
    assert_ne!(copy.notes()[0].id, clip(&session, 1, 2).notes()[0].id);
    assert_ne!(scene(&session, 2), scene(&session, 3));
    // 自分を指していた写しは写しを、ほかを指していた写しは、同じものを。もとは、もとのまま。
    let to = |clip| FollowDeed::Clip { clip };
    assert_eq!(deeds(&session, 3), [to(copy.id), to(next)]);
    assert_eq!(deeds(&session, 2), [to(own), to(next)]);
}

#[test]
fn removing_a_scene_takes_its_clips_and_the_names_of_them() {
    let mut session = stage();
    let kept = clip(&session, 1, 4).id;
    run(&mut session, &[follow(1, named(2), named(4))]);
    one_step(&mut session, &remove(2));
    assert_eq!(rows(&session), ["A a -", "C - -", "D d -"]);
    assert_eq!(
        deeds(&session, 1),
        [FollowDeed::Nothing, FollowDeed::Clip { clip: kept }]
    );
}

/// 最後の 1 つも消せる: シーンのないプロジェクトは、はじめからある。
#[test]
fn every_scene_can_go_and_come_back() {
    let mut session = stage();
    let before = session.project().clone();
    run(&mut session, &[remove(1), remove(1), remove(1), remove(1)]);
    assert_eq!(session.project().scenes, []);
    assert_eq!(session.project().validate(), Ok(()));
    run(&mut session, &vec![Command::Undo; 4]);
    assert_eq!(*session.project(), before);
}

/// 割り当ては、シーンとスロットについて動く。消せば一緒に消えて、そう言う。写しには付かない。
#[test]
fn mappings_follow_their_scene_and_go_with_it() {
    let mut session = stage();
    let cc = |number: u8| json!({"input": null, "channel": 1, "control": {"cc": number}});
    let targets = [
        json!({"type": "scene_launch", "scene": 2}),
        json!({"type": "clip_launch", "track": 2, "scene": 2}),
        // 空のスロットも、行と一緒に。
        json!({"type": "clip_launch", "track": 2, "scene": 3}),
        json!({"type": "scene_launch", "scene": 1}),
    ];
    let mapped = (1..).zip(targets).map(|(number, target)| {
        command(json!({"type": "mapping_add", "source": cc(number), "target": target}))
    });
    run(&mut session, &mapped.collect::<Vec<_>>());
    let before = session.project().mappings.clone();
    one_step(&mut session, &shift(2, 4));
    one_step(&mut session, &duplicate(4));
    assert_eq!(session.project().mappings, before);
    one_step(&mut session, &remove(4));
    assert_eq!(session.project().mappings, before[2..]);
    run(&mut session, &[Command::Undo, remove(4)]);
    assert_eq!(session.aftermath().dropped_mappings.len(), 2);
}

/// 曲に置いたものは写しなので、もとの行がどうなっても変わらない。
#[test]
fn the_song_does_not_change_with_the_scenes() {
    let mut session = stage();
    let put = json!({"type": "arrange_add", "track": 1, "scene": 2, "start": 0.0, "length": 4.0});
    run(&mut session, &[command(put)]);
    let song = session.project().tracks[0].song.clone();
    assert_eq!(song.len(), 1);
    for edit in [shift(2, 1), duplicate(1), insert(1), remove(2), remove(2)] {
        one_step(&mut session, &edit);
        assert_eq!(session.project().tracks[0].song, song, "{edit:?}");
    }
}

/// 起動の依頼は、クリップを ID で指す。行を消せば、クリップを消したときと同じに終わり、Undo で鳴り出さない。
#[test]
fn a_launched_row_goes_on_when_moved_and_ends_when_removed() {
    let mut session = stage();
    // 線のある音量を手で動かし、鳴っているあいだの上書きにする。
    let line = json!({"type": "envelope_set", "track": 1, "scene": 2,
        "target": {"type": "track_mix", "param": "volume_db"},
        "points": [{"beat": 0.0, "value": -6.0, "shape": "linear"}]});
    let hand = json!({"type": "track_set_mix", "track": 1, "param": "volume_db", "value": -3.0});
    let launch = Command::SceneLaunch { scene: 2.into() };
    run(&mut session, &[command(line), launch]);
    // エンジンが、2 つとも鳴らしはじめた。
    let sounding = |own: &aoto_core::LaunchRequest| LaneReport {
        track: own.track,
        active: Some(ActiveReport {
            launch: own.launch,
            origin: ClipOrigin::SONG_START,
            counted: aoto_core::Beats::ZERO,
            moved: None,
        }),
        song: None,
        queued: None,
    };
    let report = LaunchReport {
        row: aoto_core::RowReport::default(),
        applied: session.runtime().launches(),
        lanes: session.runtime().requests().iter().map(sounding).collect(),
    };
    session.settle_launches(&report, false);
    run(&mut session, &[command(hand)]);
    let requests = session.runtime().requests().to_vec();
    let hands = session.runtime().overrides().to_vec();
    assert_eq!((requests.len(), hands.len()), (2, 1));
    run(&mut session, &[shift(2, 4), duplicate(4), insert(1)]);
    assert_eq!(session.runtime().requests(), requests);
    assert_eq!(session.runtime().overrides(), hands);
    let mut cleared = session.clone();
    run(&mut session, &[remove(5)]);
    for track in [1, 2] {
        let gone = Command::ClipClear {
            track: track.into(),
            scene: 5.into(),
        };
        run(&mut cleared, &[gone]);
    }
    assert_eq!(session.runtime().requests(), cleared.runtime().requests());
    assert_eq!(session.runtime().overrides(), cleared.runtime().overrides());
    run(&mut session, &[Command::Undo]);
    let mut left = session.runtime().requests().iter();
    assert!(left.all(|own| own.action == LaunchAction::Cancelled));
}

/// `scene` に、`a` か `b` をするフォローアクションを付ける。
fn follow_row(scene: usize, a: SceneDeed<SceneRef>, b: SceneDeed<SceneRef>) -> Command {
    Command::SceneSetFollow {
        scene: scene.into(),
        count: 4,
        unit: SceneFollowUnit::Bars,
        a,
        chance_a: 60,
        b,
        chance_b: 40,
    }
}

fn to(scene: usize) -> SceneDeed<SceneRef> {
    SceneDeed::Scene {
        scene: scene.into(),
    }
}

fn row_deeds(session: &Session, scene: usize) -> [SceneDeed<SceneId>; 2] {
    let follow = session.project().scenes[scene - 1].follow.expect("follow");
    [follow.a, follow.b]
}

#[test]
fn a_row_names_scenes_by_id_and_forgets_the_removed_ones() {
    let mut session = stage();
    let [b, d] = [2, 4].map(|own| SceneDeed::Scene {
        scene: scene(&session, own),
    });
    one_step(&mut session, &follow_row(1, to(2), to(4)));
    one_step(&mut session, &follow_row(4, to(4), SceneDeed::Next));
    assert_eq!(row_deeds(&session, 1), [b, d]);
    // 動かしても、指すものは変わらない。
    one_step(&mut session, &shift(4, 1));
    assert_eq!(row_deeds(&session, 2), [b, d]);
    // 自分への名指しは、写しでは写しを指す。ほかへの名指しは、同じものを。
    one_step(&mut session, &duplicate(1));
    let copy = SceneDeed::Scene {
        scene: scene(&session, 2),
    };
    assert_eq!(row_deeds(&session, 2), [copy, SceneDeed::Next]);
    one_step(&mut session, &duplicate(3));
    assert_eq!(row_deeds(&session, 4), [b, d]);
    // 消えたものへの名指しだけが、「何もしない」になる。
    one_step(&mut session, &remove(1));
    assert_eq!(row_deeds(&session, 2), [b, SceneDeed::Nothing]);
    assert_eq!(row_deeds(&session, 3), [b, SceneDeed::Nothing]);
    let clear = Command::SceneClearFollow { scene: 2.into() };
    one_step(&mut session, &clear);
    assert_eq!(session.project().scenes[1].follow, None);
}

#[test]
fn a_row_that_names_nothing_or_waits_for_nothing_is_refused() {
    let mut session = stage();
    let before = session.project().clone();
    let set = |count, chance_a, a| Command::SceneSetFollow {
        scene: 1.into(),
        count,
        unit: SceneFollowUnit::Beats,
        a,
        chance_a,
        b: SceneDeed::Nothing,
        chance_b: 0,
    };
    for (command, why) in [
        (set(0, 100, SceneDeed::Next), "1 to 1024 beats or bars"),
        (set(1_025, 100, SceneDeed::Next), "1 to 1024 beats or bars"),
        (set(1, 101, SceneDeed::Next), "must be 0 to 100"),
        (set(1, 0, SceneDeed::Next), "scene-clear-follow"),
        (set(1, 100, to(5)), "5"),
    ] {
        let error = session.dispatch(&command).expect_err("refused");
        assert!(error.to_string().contains(why), "{error}");
        assert_eq!(*session.project(), before);
    }
    let words = |text: &str| text.parse::<SceneDeed<SceneRef>>();
    assert_eq!(words("other"), Ok(SceneDeed::Other));
    assert_eq!(words("3"), Ok(to(3)));
    assert!(words("clip:3").is_err());
}

/// 短い拍子でも、間隔は 1 拍より短くならず、小節の頭で起きる。
#[test]
fn a_row_waits_at_least_one_beat() {
    let mut session = stage();
    let bars = |count| Command::SceneSetFollow {
        scene: 1.into(),
        count,
        unit: SceneFollowUnit::Bars,
        a: SceneDeed::Next,
        chance_a: 100,
        b: SceneDeed::Nothing,
        chance_b: 0,
    };
    let every = |session: &mut Session, count, (numerator, denominator)| {
        run(session, &[bars(count)]);
        let signature = TimeSignature::new(numerator, denominator).expect("a signature");
        let follow = session.project().scenes[0].follow.expect("follow");
        follow.every(signature).to_f64()
    };
    assert!((every(&mut session, 2, (4, 4)) - 8.0).abs() < 1e-9);
    assert!((every(&mut session, 1, (1, 16)) - 1.0).abs() < 1e-9);
    assert!((every(&mut session, 1, (3, 16)) - 1.5).abs() < 1e-9);
}

#[test]
fn a_place_or_a_scene_that_is_not_there_is_refused() {
    let mut session = stage();
    let gone = SceneRef::from(9);
    let nowhere = |position, last| CommandError::NoSuchScenePlace { position, last };
    let rename = Command::SceneRename {
        scene: gone,
        name: String::new(),
    };
    for (command, expected) in [
        (insert(0), nowhere(0, 5)),
        (insert(6), nowhere(6, 5)),
        (shift(1, 0), nowhere(0, 4)),
        (shift(1, 5), nowhere(5, 4)),
        (shift(9, 1), CommandError::NoSuchScene(gone)),
        (remove(9), CommandError::NoSuchScene(gone)),
        (duplicate(9), CommandError::NoSuchScene(gone)),
        (rename, CommandError::NoSuchScene(gone)),
    ] {
        let before = session.clone();
        assert_eq!(session.dispatch(&command), Err(expected), "{command:?}");
        assert_eq!(session, before, "{command:?}");
    }
}

/// 動かした段は、行の中身を履歴に持たない。大きなクリップがあっても、小さい。
#[test]
fn a_move_keeps_no_clip_in_the_history() {
    let mut session = stage();
    let notes: Vec<_> = (0..1000)
        .map(|at| json!({"pitch": 60, "start": f64::from(at) / 500.0, "length": 0.1, "velocity": 100}))
        .collect();
    let many = json!({"type": "notes_add", "track": 1, "scene": 2, "notes": notes});
    run(&mut session, &[command(many)]);
    let before = session.history_bytes();
    run(&mut session, &[shift(2, 4)]);
    assert!(session.history_bytes() - before < 1000);
    // まとめて実行しても同じ。
    let batch = [shift(4, 1), shift(1, 3), shift(2, 4)];
    session.transact(&batch, None, None).expect("batch");
    assert!(session.history_bytes() - before < 4000);
}

/// クリップ・シーンの ID と名前の、トラックごとの組。並びは見ない。
fn contents(project: &Project) -> Vec<(SceneId, Vec<Option<Clip>>)> {
    let rows = project.scenes.iter().enumerate();
    let mut rows: Vec<_> = rows
        .map(|(row, scene)| {
            let tracks = project.tracks.iter();
            let clips = tracks.map(|track| track.clips.get(row).cloned().flatten());
            (scene.id, clips.collect())
        })
        .collect();
    rows.sort_by_key(|(id, _)| *id);
    rows
}

proptest! {
    #![proptest_config(aoto_cases::usual(256))]

    /// 動かしても、どの行も中身ごとそのまま。並びのほかは、何も変わらない。
    #[test]
    fn moving_changes_only_the_order(
        commands in prop::collection::vec(prop_oneof![relocation(), scenery()], 0..20),
        moves in prop::collection::vec((1_usize..7, 1_usize..7), 1..8),
    ) {
        let mut session = stage();
        for command in &commands {
            let _ = session.dispatch(command);
        }
        let before = session.project().clone();
        for (from, to) in moves {
            let _ = session.dispatch(&shift(from, to));
        }
        let mut after = session.project().clone();
        prop_assert_eq!(contents(&after), contents(&before));
        after.scenes.clone_from(&before.scenes);
        for (track, old) in after.tracks.iter_mut().zip(&before.tracks) {
            track.clips.clone_from(&old.clips);
        }
        prop_assert_eq!(after, before);
    }

    /// ほかの編集に混ざって続いても、失敗は何も変えず、端まで Undo して Redo すると戻り、保存した履歴も読める。
    #[test]
    fn scene_edits_undo_validate_and_fail_cleanly(
        commands in prop::collection::vec(
            prop_oneof![5 => scenery(), 3 => relocation(), 1 => audio_clips(), 1 => any_command()],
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
