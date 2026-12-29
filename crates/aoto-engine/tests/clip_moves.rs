//! クリップを移す・写す・複製する (#147) とき、鳴っている音がどうなるかを、エンジンを通して確かめる。ノートのクリップも、
//! オーディオクリップも、同じ決まり:
//!
//! - 同じトラックの中で移したクリップは、何もなかったように鳴り続け、待っている起動も、そのまま始まる。
//! - 別のトラックへ移したクリップは、消したのと同じに止まる。Undo しても、ひとりでに鳴り出さない。
//! - 写しは、もとと 1 ビットも違わない音を出し、鳴っている音には触らない。

#![cfg(test)]

mod sampler_support;

use aoto_core::{ClipRef, Command, FollowDeed, FollowUnit, LaunchQuantize};
use aoto_engine::Engine;
use proptest::prelude::*;
use sampler_support::*;

const STEREO: usize = 2;
/// 120 BPM の 1 拍。
const BEAT: usize = 24_000;

/// ノートのトラック 1 と 3、オーディオトラック 2 と 4。クリップは 1 と 2 の、シーン 1 と 2。シーンは 4 つ。
fn studio() -> Studio {
    let mut studio = Studio::new(2.0, &[(45, 0.0, 1.9, 100), (57, 0.5, 0.4, 90)]);
    let named = |name: &str| name.to_owned();
    studio.run(&[
        Command::AudioTrackAdd {
            name: named("Loops"),
        },
        Command::TrackAdd {
            name: named("Other"),
        },
        Command::AudioTrackAdd {
            name: named("Other loops"),
        },
        Command::SceneAdd { name: named("B") },
        Command::SceneAdd { name: named("C") },
        Command::SceneAdd { name: named("D") },
        Command::ClipSet {
            track: 1.into(),
            scene: 2.into(),
            name: named("Second"),
        },
        Command::NoteAdd {
            track: 1.into(),
            scene: 2.into(),
            pitch: 52,
            start: 0.0,
            length: 3.0,
            velocity: 100,
        },
    ]);
    for (scene, cycles) in [(1usize, 0.002), (2, 0.003)] {
        let wave = |n: u32| 0.5 * (std::f64::consts::TAU * cycles * f64::from(n)).sin();
        let asset = studio.add(sound(SR, &[(0..96_000).map(wave).collect()]));
        studio.run(&[Command::ClipSetAudio {
            track: 2.into(),
            scene: scene.into(),
            asset: asset.into(),
            name: None,
        }]);
    }
    studio
}

/// ノートのトラックと、オーディオトラック。
const KINDS: [usize; 2] = [1, 2];

fn at(scene: usize) -> ClipRef {
    ClipRef::from(scene)
}

fn launch(track: usize, scene: usize) -> Command {
    Command::ClipLaunch {
        track: track.into(),
        scene: at(scene),
    }
}

fn shift(track: usize, scene: usize, to_track: usize, to_scene: usize) -> Command {
    Command::ClipMove {
        track: track.into(),
        scene: at(scene),
        to_track: to_track.into(),
        to_scene: to_scene.into(),
    }
}

fn copy(track: usize, scene: usize, to_track: usize, to_scene: usize) -> Command {
    Command::ClipCopy {
        track: track.into(),
        scene: at(scene),
        to_track: to_track.into(),
        to_scene: to_scene.into(),
    }
}

fn clear(track: usize, scene: usize) -> Command {
    Command::ClipClear {
        track: track.into(),
        scene: at(scene),
    }
}

/// 台本 (コマンドの組と、そのあと鳴らすフレーム数) を、1 つのエンジンで通して鳴らす。左の音。
fn play(script: &[(&[Command], usize)]) -> Vec<f32> {
    let mut studio = studio();
    let mut engine = Engine::new(SR);
    let mut heard = Vec::new();
    for (commands, frames) in script {
        studio.run(commands);
        let mut out = vec![0.0_f32; frames * STEREO];
        engine.render(&studio.plan(), &mut out);
        heard.extend(out.iter().step_by(STEREO).copied());
    }
    heard
}

/// 音が 1 ビットも違わないか。違えば、最初に違うフレームを言う。
fn assert_same(name: &str, heard: &[f32], expected: &[f32]) {
    assert_eq!(heard.len(), expected.len());
    let bits = |x: &f32| x.to_bits();
    let differs = (0..heard.len()).find(|n| bits(&heard[*n]) != bits(&expected[*n]));
    assert_eq!(differs, None, "{name}");
}

fn is_heard(samples: &[f32]) -> bool {
    samples.iter().any(|x| x.abs() > 1e-3)
}

/// 隣り合うフレームの差の、いちばん大きいもの。
fn steepest(samples: &[f32]) -> f32 {
    let steps = samples.windows(2).map(|pair| (pair[1] - pair[0]).abs());
    steps.fold(0.0, f32::max)
}

#[test]
fn a_clip_moved_within_its_track_goes_on_sounding() {
    for track in KINDS {
        let start = [launch(track, 1)];
        let still = play(&[(&start, 4 * BEAT)]);
        assert!(is_heard(&still[3 * BEAT..]));
        // 動かして、動いた先のまま周の頭を越え、Undo し、Redo する。
        let moved = play(&[
            (&start, 10_000),
            (&[shift(track, 1, track, 4)], 2 * BEAT),
            (&[Command::Undo], 10_000),
            (&[Command::Redo], 2 * BEAT - 20_000),
        ]);
        assert_same(&format!("track {track}"), &moved, &still);
    }
}

#[test]
fn a_waiting_clip_moved_within_its_track_starts_on_its_boundary() {
    let quarter = Command::LaunchSetQuantize {
        quantize: LaunchQuantize::Quarter,
    };
    for track in KINDS {
        let start = [quarter.clone(), launch(track, 1)];
        let waiting = [launch(track, 2)];
        let still = play(&[(&start, 10_000), (&waiting, 3 * BEAT)]);
        let first_only = play(&[(&start, 10_000), (&[], 3 * BEAT)]);
        assert_ne!(still, first_only);
        for script in [
            [shift(track, 2, track, 4)].as_slice(),
            &[shift(track, 2, track, 4), Command::Undo],
            // 鳴っているほうを動かしても、替わる。
            &[shift(track, 1, track, 4)],
        ] {
            let moved = play(&[
                (&start, 10_000),
                (&waiting, 5_000),
                (script, 3 * BEAT - 5_000),
            ]);
            assert_same(&format!("track {track}: {script:?}"), &moved, &still);
        }
    }
}

/// 別のトラックへ移すと、もとのトラックでは消したのと同じ。止まりぎわに段差はなく、鳴りっぱなしにもならず、行き先では鳴り出さない。
#[test]
fn a_clip_moved_to_another_track_stops_as_if_it_were_deleted() {
    for track in KINDS {
        let start = [launch(track, 1)];
        let across = [shift(track, 1, track + 2, 3)];
        let gone = [clear(track, 1)];
        let moved = play(&[(&start, 10_000), (&across, 8 * BEAT)]);
        let deleted = play(&[(&start, 10_000), (&gone, 8 * BEAT)]);
        assert_same(&format!("track {track}"), &moved, &deleted);
        assert!(is_heard(&moved[..10_000]));
        assert!(moved[7 * BEAT..].iter().all(|x| *x == 0.0), "track {track}");
        let whole = play(&[(&start, 4 * BEAT)]);
        let (cut, usual) = (steepest(&moved[9_000..]), steepest(&whole));
        assert!(cut <= usual * 1.5, "track {track}: {cut} / {usual}");
    }
}

#[test]
fn undoing_a_move_to_another_track_starts_nothing() {
    for track in KINDS {
        let start = [launch(track, 1)];
        let across = [shift(track, 1, track + 2, 3)];
        let undone = play(&[
            (&start, 10_000),
            (&across, 2_000),
            (&[Command::Undo], 8 * BEAT),
        ]);
        let left = play(&[(&start, 10_000), (&across, 2_000), (&[], 8 * BEAT)]);
        assert_same(&format!("track {track}"), &undone, &left);
        // もう 1 度起動すれば、もとのスロットから鳴る。
        let again = play(&[
            (&start, 10_000),
            (&across, 2_000),
            (&[Command::Undo], 8 * BEAT),
            // 起動は、次の小節の頭を待つ。
            (&start, 5 * BEAT),
        ]);
        assert!(is_heard(&again[8 * BEAT + 12_000..]), "track {track}");
    }
}

/// 待っているクリップを別のトラックへ移すと、その起動は取り消され、鳴っているクリップは鳴り続ける。
#[test]
fn a_waiting_clip_moved_to_another_track_never_starts() {
    let quarter = Command::LaunchSetQuantize {
        quantize: LaunchQuantize::Quarter,
    };
    for track in KINDS {
        let start = [quarter.clone(), launch(track, 1)];
        let waiting = [launch(track, 2)];
        let across = [shift(track, 2, track + 2, 3)];
        for rest in [&[][..], &[Command::Undo]] {
            let moved = play(&[
                (&start, 10_000),
                (&waiting, 5_000),
                (&across, 100),
                (rest, 3 * BEAT),
            ]);
            let first_only = play(&[(&start, 15_100), (&[], 3 * BEAT)]);
            assert_same(&format!("track {track}: {rest:?}"), &moved, &first_only);
        }
    }
}

#[test]
fn a_copy_sounds_exactly_as_the_original() {
    for track in KINDS {
        let original = play(&[(&[launch(track, 1)], 5 * BEAT)]);
        assert!(is_heard(&original[4 * BEAT..]));
        let duplicate = Command::ClipDuplicate {
            track: track.into(),
            scene: at(1),
        };
        for (name, commands) in [
            ("copy", [copy(track, 1, track, 4), launch(track, 4)]),
            // 音作りが同じ、別のトラック。
            (
                "other track",
                [copy(track, 1, track + 2, 1), launch(track + 2, 1)],
            ),
            ("duplicate", [duplicate, launch(track, 3)]),
            (
                "move",
                [shift(track, 1, track + 2, 1), launch(track + 2, 1)],
            ),
        ] {
            let heard = play(&[(&commands, 5 * BEAT)]);
            assert_same(&format!("track {track}: {name}"), &heard, &original);
        }
    }
}

#[test]
fn copying_a_sounding_clip_changes_nothing_that_sounds() {
    for track in KINDS {
        let start = [launch(track, 1)];
        let still = play(&[(&start, 3 * BEAT)]);
        let copied = play(&[
            (&start, 10_000),
            (&[copy(track, 1, track, 4)], BEAT),
            (&[copy(track, 1, track + 2, 4)], 5_000),
            (&[Command::Undo, Command::Undo], 2 * BEAT - 15_000),
        ]);
        assert_same(&format!("track {track}"), &copied, &still);
    }
}

/// サンプラーを鳴らすノートも、クリップを移すあいだ途切れず、写しは同じ音。
#[test]
fn a_sampler_plays_on_through_a_move_and_plays_a_copy_alike() {
    let wave = |n: u32| 0.5 * (std::f64::consts::TAU * 0.002 * f64::from(n)).sin();
    let play = |edit: &dyn Fn(&mut Studio)| {
        let pcm = sound(SR, &[(0..96_000).map(wave).collect()]);
        let mut studio = Studio::playing(pcm, 2.0, &[(60, 0.0, 1.9, 100)]);
        studio.set(aoto_core::ParamId::SmpGainDb, -3.0);
        studio.run(&[Command::SceneAdd {
            name: "B".to_owned(),
        }]);
        let mut engine = Engine::new(SR);
        let mut heard = Vec::new();
        for frames in [10_000, 3 * BEAT] {
            let mut out = vec![0.0_f32; frames * STEREO];
            engine.render(&studio.plan(), &mut out);
            heard.extend(out);
            edit(&mut studio);
        }
        heard
    };
    let still = play(&|_| {});
    assert!(is_heard(&still));
    let moved = play(&|studio| {
        let _ = studio.session.dispatch(&shift(1, 1, 1, 2));
    });
    assert_same("moved", &moved, &still);
    let copied = {
        let pcm = sound(SR, &[(0..96_000).map(wave).collect()]);
        let mut studio = Studio::new(2.0, &[(60, 0.0, 1.9, 100)]);
        let asset = studio.add(pcm);
        studio.run(&[
            Command::TrackSetSample {
                track: 1.into(),
                asset: asset.into(),
            },
            Command::SceneAdd {
                name: "B".to_owned(),
            },
            copy(1, 1, 1, 2),
            launch(1, 2),
        ]);
        studio.set(aoto_core::ParamId::SmpGainDb, -3.0);
        let mut out = vec![0.0_f32; (10_000 + 3 * BEAT) * STEREO];
        Engine::new(SR).render(&studio.plan(), &mut out);
        out
    };
    assert_same("copied", &copied, &still);
}

/// シーンの並びを変える編集。順で選ぶフォローアクションがなければ、どれも、鳴っている音に関わらない。`copies` なら、複製も。
///
/// 複製は、くじを引く曲では、次の起動のくじを変える: クリップが増えると起動の世代が進み、くじは世代から引く (`clip-duplicate` と同じ)。
fn rearranging(copies: bool) -> impl Strategy<Value = Command> {
    let row = || 1_usize..5;
    let name = || "x".to_owned();
    prop_oneof![
        6 => (row(), row()).prop_map(|(scene, position)| Command::SceneMove {
            scene: scene.into(),
            position,
        }),
        1 => row().prop_map(move |position| Command::SceneInsert { position, name: name() }),
        1 => row().prop_map(move |scene| Command::SceneRename { scene: scene.into(), name: name() }),
        u32::from(copies) * 2 => row().prop_map(|scene| Command::SceneDuplicate {
            scene: scene.into(),
        }),
        2 => Just(Command::Undo),
    ]
}

/// 名指しで移り続ける曲。`dice` なら、くじで「もう一度」にもなる。
fn restless(dice: bool) -> Vec<Command> {
    let deed = |scene: usize| FollowDeed::Clip { clip: at(scene) };
    let mut commands = vec![Command::LaunchSetQuantize {
        quantize: LaunchQuantize::Quarter,
    }];
    for (track, scene, other) in [(1, 1, 2), (1, 2, 1), (2, 1, 2), (2, 2, 1)] {
        commands.push(Command::ClipSetFollow {
            track: track.into(),
            scene: at(scene),
            count: 1,
            unit: FollowUnit::Beats,
            a: deed(other),
            chance_a: if dice { 60 } else { 100 },
            b: FollowDeed::Again,
            chance_b: if dice { 40 } else { 0 },
        });
    }
    // 曲も鳴らす: もう 1 本のトラックに置く。
    commands.push(copy(1, 1, 3, 1));
    commands.push(Command::ArrangeAdd {
        track: 3.into(),
        scene: at(1),
        start: aoto_core::SongPosition::Beats(0.0),
        length: Some(8.0),
    });
    commands
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(24))]

    /// シーンをいつ、何度動かしても、鳴っているもの・待っているもの・これから移る先の音が、1 ビットも変わらない。くじの当たりも。
    #[test]
    fn rearranging_scenes_changes_no_sound(
        edits in prop::collection::vec((rearranging(false), 1_usize..30_000), 1..10),
    ) {
        let still = listen(&edits, true, false);
        prop_assert!(is_heard(&still));
        assert_same("scenes", &listen(&edits, true, true), &still);
    }

    /// くじを引かなければ、複製しても同じ。
    #[test]
    fn duplicating_scenes_changes_no_sound(
        edits in prop::collection::vec((rearranging(true), 1_usize..30_000), 1..10),
    ) {
        assert_same("scenes", &listen(&edits, false, true), &listen(&edits, false, false));
    }
}

/// 1 行めを起動し、`edits` のフレーム数ずつ鳴らす。`edited` なら、その前に編集する。4 つめで、2 行めだったシーンも起動する。
fn listen(edits: &[(Command, usize)], dice: bool, edited: bool) -> Vec<f32> {
    let mut studio = studio();
    studio.run(&restless(dice));
    studio.run(&[Command::SceneLaunch { scene: 1.into() }]);
    let second = studio.session.project().scenes[1].id;
    let mut engine = Engine::new(SR);
    let mut heard = Vec::new();
    // 編集の Undo が、上の支度まで取り消さないように。
    let floor = studio.session.undo_depth();
    let last = [(Command::Undo, 3 * BEAT)];
    for (number, (edit, frames)) in edits.iter().chain(&last).enumerate() {
        if edited && (*edit != Command::Undo || studio.session.undo_depth() > floor) {
            // 並びの外の番号は、断られてよい。
            let _ = studio.session.dispatch(edit);
        }
        if number == 3 {
            let scene = second.into();
            studio.run(&[Command::SceneLaunch { scene }]);
        }
        let mut out = vec![0.0_f32; frames * STEREO];
        engine.render(&studio.plan(), &mut out);
        heard.extend(out);
    }
    heard
}

/// 鳴っている行を消すと、その行のクリップを 1 つずつ消したのと同じ音で終わり、Undo では鳴り出さない。
#[test]
fn a_removed_scene_ends_as_its_clips_would() {
    let start = [Command::SceneLaunch { scene: 1.into() }];
    let remove = [Command::SceneRemove { scene: 1.into() }];
    let gone = play(&[(&start, 10_000), (&remove, 8 * BEAT)]);
    let cleared = play(&[(&start, 10_000), (&[clear(1, 1), clear(2, 1)], 8 * BEAT)]);
    assert_same("removed", &gone, &cleared);
    assert!(is_heard(&gone[..10_000]));
    assert!(gone[7 * BEAT..].iter().all(|x| *x == 0.0));
    let undone = play(&[
        (&start, 10_000),
        (&remove, 2_000),
        (&[Command::Undo], 8 * BEAT - 2_000),
    ]);
    assert_same("undone", &undone, &gone);
}

/// 複製した行は、もとと同じ音。「次」は、動かしたあとの並びで選ぶ。
#[test]
fn a_duplicated_scene_sounds_the_same_and_next_follows_the_new_order() {
    let row = |scene: usize| Command::SceneLaunch {
        scene: scene.into(),
    };
    let original = play(&[(&[row(1)], 5 * BEAT)]);
    let copied = play(&[(
        &[Command::SceneDuplicate { scene: 1.into() }, row(2)],
        5 * BEAT,
    )]);
    assert_same("duplicate", &copied, &original);

    let next = Command::ClipSetFollow {
        track: 1.into(),
        scene: at(1),
        count: 1,
        unit: FollowUnit::Beats,
        a: FollowDeed::Next,
        chance_a: 100,
        b: FollowDeed::Nothing,
        chance_b: 0,
    };
    // いちばん下へ動かすと、組にひとりなので、「次」は自分の頭から。
    let down = Command::SceneMove {
        scene: 1.into(),
        position: 4,
    };
    let start = [next, launch(1, 1)];
    let as_before = play(&[(&start, 10_000), (&[], 3 * BEAT)]);
    let moved = play(&[(&start, 10_000), (&[down], 3 * BEAT)]);
    let same = as_before.iter().zip(&moved).take_while(|(a, b)| a == b);
    let same = same.count();
    assert!((BEAT..BEAT + 100).contains(&same), "{same}");
}
