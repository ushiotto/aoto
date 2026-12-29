//! 演奏して、印から曲に並べて、曲を書き出すと、演奏したときと同じ音がする (#51)。

#![cfg(test)]

use aoto_app::performance::Performance;
use aoto_core::{
    Beats, Command, CommandError, FollowDeed, FollowUnit, Generation, LaunchQuantize, Performed,
    SceneDeed, SceneFollowUnit, Session, SongPosition, TICKS_PER_BEAT,
};
use aoto_engine::plan::RenderPlan;
use aoto_engine::record::AskedAt;
use aoto_engine::{Engine, Play};
use proptest::prelude::*;

const SR: u32 = 48_000;
const BEAT: usize = 24_000;
const TRACKS: usize = 2;
const SCENES: usize = 3;
/// クリップを消してから、音がすっかり消えるまで (リリースの 5 ms)。
const TAIL: usize = 240;

fn launch(track: usize, scene: usize) -> Command {
    Command::ClipLaunch {
        track: track.into(),
        scene: scene.into(),
    }
}

/// 高さと長さの違うクリップが、トラックごとに 3 つ。トラック 1 には、もとの曲もある。
fn band() -> Session {
    let mut session = Session::default();
    let mut all: Vec<Command> = (1..=SCENES)
        .map(|at| Command::SceneAdd {
            name: format!("S{at}"),
        })
        .collect();
    for track in 1..=TRACKS {
        all.push(Command::TrackAdd {
            name: format!("T{track}"),
        });
        for scene in 1..=SCENES {
            let track = track.into();
            all.push(Command::ClipSet {
                track,
                scene: scene.into(),
                name: format!("{scene}"),
            });
            all.push(Command::ClipSetLength {
                track,
                scene: scene.into(),
                beats: scene as f64,
            });
            for beat in 0..scene {
                all.push(Command::NoteAdd {
                    track,
                    scene: scene.into(),
                    pitch: u8::try_from(48 + 5 * scene + beat).expect("a pitch"),
                    start: beat as f64,
                    length: 0.75,
                    velocity: 100,
                });
            }
        }
    }
    all.push(Command::ArrangeAdd {
        track: 1.into(),
        scene: 2.into(),
        start: SongPosition::Beats(0.0),
        length: Some(12.0),
    });
    for command in all {
        session.dispatch(&command).expect("command");
    }
    // 演奏のあいだの Undo は、演奏のあいだの編集だけを戻す。
    session.without_history()
}

/// 1/16 拍 (配置の長さの下限) に届かずに終わったクリップの、鳴り始めと終わりのフレーム。曲には置けない (`aoto-core/src/performed.rs`)。
fn too_short(performed: &[Performed]) -> Vec<(usize, usize)> {
    let all = performed.iter().flat_map(|own| &own.stretches);
    let played = all.filter(|own| own.clip.is_some());
    let frame = |at: Beats| {
        let frames = at.ticks() * BEAT as u64;
        usize::try_from((frames + TICKS_PER_BEAT / 2) / TICKS_PER_BEAT).expect("a short song")
    };
    let frames = played.map(|own| (frame(own.start), frame(own.end)));
    frames
        .filter(|(start, end)| end - start < BEAT / 16)
        .collect()
}

/// 演奏と曲が、1 ビットも違わないか。違ってよいのは、短すぎて置けなかったクリップと、その余韻のあいだだけ。
fn differs(sound: &[f32], song: &[f32], short: &[(usize, usize)]) -> Option<(usize, f32, f32)> {
    let left_out = |at: usize| {
        let mut all = short.iter();
        all.any(|(start, end)| (*start..end + TAIL).contains(&at))
    };
    let pairs = sound.iter().zip(song).enumerate();
    let mut pairs = pairs.filter(|(at, (a, b))| a.to_bits() != b.to_bits() && !left_out(at / 2));
    pairs.next().map(|(at, (a, b))| (at / 2, *a, *b))
}

/// `steps` をそれぞれのフレームでしながら鳴らした音と、並べたあとの文書と、短すぎて置けなかったもの。
fn perform(steps: &[(usize, Command)], frames: usize) -> (Vec<f32>, Session, Vec<(usize, usize)>) {
    let mut session = band();
    session.dispatch(&Command::TransportStart).expect("start");
    let mut engine = Engine::playing(SR, Play::Song);
    let transport = session.runtime().transport();
    engine.mark_played(AskedAt {
        document: Generation::FIRST,
        starts: transport.starts(),
        seeks: transport.seeks(),
        stops: transport.stops(),
    });
    let mut performance = Performance::default();
    let mut sound = Vec::new();
    let mut steps = steps.iter().peekable();
    let mut done = 0;
    while done < frames {
        while let Some((_, command)) = steps.next_if(|(at, _)| *at <= done) {
            // 消えたクリップの起動などは、断られてよい。
            let _ = session.dispatch(command);
        }
        let until = steps.peek().map_or(frames, |(at, _)| *at).min(frames);
        let mut out = vec![0.0; (until - done).min(4096) * 2];
        let plan = RenderPlan::new(Generation::FIRST, session.project(), session.runtime(), SR);
        engine.render(&plan, &mut out);
        engine
            .played_marks()
            .iter()
            .for_each(|mark| performance.hear(mark));
        performance.keep_copies(session.project());
        done += out.len() / 2;
        sound.extend(out);
    }
    engine.stop_marking();
    let plan = RenderPlan::new(Generation::FIRST, session.project(), session.runtime(), SR);
    engine.render(&plan, &mut [0.0; 2]);
    engine
        .played_marks()
        .iter()
        .for_each(|mark| performance.hear(mark));
    assert!(performance.ended().is_some());
    let performed = performance.performed(session.project());
    let short = too_short(&performed);
    // 置けなかったものは、短すぎた区間だけで、どれも、そう報告される。
    let laying = session.project().would_lay(&performed).expect("would lay");
    assert_eq!(laying.left_out, short.len(), "{performed:?}");
    if !performed.is_empty() {
        // 曲が空のトラックを止めただけなら、変えるものがない。
        match session.perform(&performed, &[]) {
            Ok(_) | Err(CommandError::EmptyBatch) => {}
            Err(error) => panic!("perform: {error}"),
        }
        session.project().validate().expect("valid");
    }
    (sound, session, short)
}

/// 曲だけを、頭から鳴らした音。
fn song(session: &Session, frames: usize) -> Vec<f32> {
    let mut runtime = Session::default();
    let start = Command::TransportStart;
    runtime.dispatch(&start).expect("start");
    let mut engine = Engine::playing(SR, Play::Song);
    let plan = RenderPlan::new(Generation::FIRST, session.project(), runtime.runtime(), SR);
    let mut out = vec![0.0; frames * 2];
    engine.render(&plan, &mut out);
    out
}

fn first_difference(a: &[f32], b: &[f32]) -> Option<(usize, f32, f32)> {
    let pairs = a.iter().zip(b).enumerate();
    let mut pairs = pairs.filter(|(_, (a, b))| a.to_bits() != b.to_bits());
    pairs.next().map(|(at, (a, b))| (at / 2, *a, *b))
}

fn any_step() -> impl Strategy<Value = Command> {
    let deed = prop_oneof![
        Just(FollowDeed::Next),
        Just(FollowDeed::Again),
        Just(FollowDeed::Stop),
        Just(FollowDeed::Other),
    ];
    let quantize = prop_oneof![Just(LaunchQuantize::Quarter), Just(LaunchQuantize::Bar)];
    prop_oneof![
        6 => (1..=TRACKS, 1..=SCENES).prop_map(|(track, scene)| launch(track, scene)),
        2 => (1..=TRACKS).prop_map(|track| Command::TrackStop { track: track.into() }),
        2 => (1..=TRACKS).prop_map(|track| Command::ArrangeReturn {
            track: Some(track.into()),
            now: false,
        }),
        2 => (1..=TRACKS, 1..=SCENES, deed).prop_map(|(track, scene, a)| Command::ClipSetFollow {
            track: track.into(),
            scene: scene.into(),
            count: 1,
            unit: FollowUnit::Loops,
            a,
            chance_a: 100,
            b: FollowDeed::Nothing,
            chance_b: 0,
        }),
        1 => quantize.prop_map(|quantize| Command::LaunchSetQuantize { quantize }),
        // 行ごと起動し、行ごと移る (#123)。
        2 => (1..=SCENES).prop_map(|scene| Command::SceneLaunch { scene: scene.into() }),
        2 => (1..=SCENES, 1u16..4, any::<bool>()).prop_map(|(scene, count, stops)| Command::SceneSetFollow {
            scene: scene.into(),
            count,
            unit: SceneFollowUnit::Beats,
            a: if stops { SceneDeed::Stop } else { SceneDeed::Next },
            chance_a: 40,
            b: SceneDeed::Next,
            chance_b: 60,
        }),
        // 鳴っているクリップが消えて、写しから並ぶ。消えたトラックは、曲からも消えるので、音は比べられない (`aoto-core/tests/performed.rs`)。
        2 => (1..=TRACKS, 1..=SCENES).prop_map(|(track, scene)| Command::ClipClear {
            track: track.into(),
            scene: scene.into(),
        }),
        // 行を動かす・消す・複製する (#369)。鳴っているものはクリップの ID で覚えるので、行の番号がずれても、鳴ったものが並ぶ。
        1 => (1..=SCENES, 1..=SCENES)
            .prop_map(|(scene, position)| Command::SceneMove { scene: scene.into(), position }),
        1 => (1..=SCENES).prop_map(|scene| Command::SceneRemove { scene: scene.into() }),
        1 => (1..=SCENES).prop_map(|scene| Command::SceneDuplicate { scene: scene.into() }),
        // トラックを動かす (#369)。複製は、足したトラックが曲の頭から鳴るので、音は比べられない。
        1 => (1..=TRACKS, 1..=TRACKS)
            .prop_map(|(track, position)| Command::TrackMove { track: track.into(), position }),
        1 => Just(Command::Undo),
    ]
}

#[test]
fn a_launched_clip_sounds_the_same_from_the_song() {
    let steps = [
        (
            0,
            Command::LaunchSetQuantize {
                quantize: LaunchQuantize::Quarter,
            },
        ),
        (100, launch(2, 3)),
        (2 * BEAT + 100, launch(1, 1)),
        (5 * BEAT + 100, Command::TrackStop { track: 2.into() }),
    ];
    let (sound, session, short) = perform(&steps, 8 * BEAT);
    assert_eq!(short, []);
    assert!(sound.iter().any(|x| *x != 0.0));
    assert_eq!(first_difference(&sound, &song(&session, 8 * BEAT)), None);
}

/// 録っているあいだに、鳴っている行を動かし、複製し、消す (#369)。並ぶのは、鳴ったとおりのもの。
#[test]
fn rows_changed_during_the_performance_lay_what_sounded() {
    let quarter = LaunchQuantize::Quarter;
    let steps = [
        (0, Command::LaunchSetQuantize { quantize: quarter }),
        (100, launch(1, 1)),
        (100, launch(2, 3)),
        // 鳴っている行 1 を末尾へ。行 1 は、もとの行 2 になる。
        (
            2 * BEAT + 100,
            Command::SceneMove {
                scene: 1.into(),
                position: 3,
            },
        ),
        (3 * BEAT + 100, launch(1, 1)),
        // 鳴っている行の写しを、すぐ下に。写し (行 2) を起動する。
        (4 * BEAT + 100, Command::SceneDuplicate { scene: 1.into() }),
        (5 * BEAT + 100, launch(1, 2)),
        // 鳴っている写しと、トラック 2 が鳴らしている行 (いまは 2) を消す。
        (7 * BEAT + 100, Command::SceneRemove { scene: 2.into() }),
        (8 * BEAT + 100, Command::SceneRemove { scene: 2.into() }),
    ];
    let (sound, session, short) = perform(&steps, 10 * BEAT);
    assert_eq!(short, []);
    assert_eq!(first_difference(&sound, &song(&session, 10 * BEAT)), None);
    let project = session.project();
    let laid = |track: usize| -> Vec<&str> {
        let song = &project.tracks[track].song;
        song.iter().map(|own| own.clip.name.as_str()).collect()
    };
    // クリップの名前は、はじめの行の番号。端の 2 つは、演奏の前と後に残った、もとの曲。
    assert_eq!(laid(0), ["2", "1", "2", "2", "2"]);
    assert_eq!(laid(1), ["3"]);
    assert_eq!(project.scenes.len(), 2);
}

/// 1/16 拍 (1,500 フレーム) に 1 フレームでも足りずに消えたクリップは、置けず、そう報告される。届いていれば、同じ音が残る。
/// 鳴っているものを消すどの操作でも、境は同じ。次の拍を待つ操作では、短くならない。
#[test]
fn only_a_blip_shorter_than_a_placement_is_left_out() {
    let track = aoto_core::TrackRef::from(1);
    let cuts = [
        Command::ClipClear {
            track,
            scene: 1.into(),
        },
        Command::SceneRemove { scene: 1.into() },
        Command::TrackStopNow { track },
    ];
    let waits = [Command::TrackStop { track }, launch(1, 2)];
    let play = |after: usize, what: &Command| {
        let quantize = LaunchQuantize::Quarter;
        let steps = [
            (0, Command::LaunchSetQuantize { quantize }),
            (4 * BEAT + 1, launch(1, 1)),
            (5 * BEAT + after, what.clone()),
        ];
        let (sound, session, short) = perform(&steps, 12 * BEAT);
        (sound, song(&session, 12 * BEAT), short)
    };
    for what in &cuts {
        for after in [1, 100, 1_499] {
            let (sound, song, short) = play(after, what);
            assert_eq!(short, [(5 * BEAT, 5 * BEAT + after)], "{what:?}");
            assert!(first_difference(&sound, &song).is_some(), "{what:?}");
            assert_eq!(differs(&sound, &song, &short), None, "{what:?}");
        }
    }
    let long = cuts.iter().flat_map(|what| [(1_500, what), (3_000, what)]);
    for (after, what) in long.chain(waits.iter().map(|what| (1, what))) {
        let (sound, song, short) = play(after, what);
        assert_eq!(short, [], "{what:?}");
        assert_eq!(first_difference(&sound, &song), None, "{what:?}");
    }
}

/// ループしたら、最後の周が残る。前の周の余韻が消えたあとは、最後の周と同じ音。
#[test]
fn the_last_turn_of_a_loop_is_what_the_song_keeps() {
    let quarter = LaunchQuantize::Quarter;
    let steps = [
        (0, Command::LaunchSetQuantize { quantize: quarter }),
        (
            0,
            Command::LoopSet {
                start: SongPosition::Beats(0.0),
                end: SongPosition::Beats(4.0),
            },
        ),
        (0, Command::LoopSetEnabled { enabled: true }),
        (100, launch(1, 1)),
        (100, launch(2, 3)),
        (4 * BEAT + 100, launch(1, 3)),
        (6 * BEAT + 100, Command::TrackStop { track: 2.into() }),
    ];
    let (sound, session, short) = perform(&steps, 8 * BEAT);
    assert_eq!(short, []);
    let last = &sound[2 * 5 * BEAT..];
    assert!(last.iter().any(|x| *x != 0.0));
    let song = song(&session, 4 * BEAT);
    assert_eq!(first_difference(last, &song[2 * BEAT..]), None);
}

/// 境の 1 フレームだけ鳴ったクリップは、短すぎて置けない。余韻は曲に入らず、そのほかは同じ音。
#[test]
fn a_clip_that_sounded_for_one_frame_is_left_out_with_its_tail() {
    let quarter = LaunchQuantize::Quarter;
    let other = Command::ClipSetFollow {
        track: 1.into(),
        scene: 1.into(),
        count: 1,
        unit: FollowUnit::Loops,
        a: FollowDeed::Other,
        chance_a: 100,
        b: FollowDeed::Nothing,
        chance_b: 0,
    };
    let steps = [
        (0, Command::LaunchSetQuantize { quantize: quarter }),
        (0, launch(1, 1)),
        (0, Command::SceneRemove { scene: 2.into() }),
        (3 * BEAT + 1, other),
        (
            4 * BEAT + 1,
            Command::ClipClear {
                track: 1.into(),
                scene: 2.into(),
            },
        ),
    ];
    let (sound, session, short) = perform(&steps, 12 * BEAT);
    assert_eq!(short, [(4 * BEAT, 4 * BEAT + 1)]);
    assert_eq!(differs(&sound, &song(&session, 12 * BEAT), &short), None);
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn the_song_sounds_like_the_performance(
        steps in prop::collection::vec((0..10 * BEAT, any_step()), 1..12),
    ) {
        let mut steps = steps;
        steps.sort_by_key(|(at, _)| *at);
        steps.insert(0, (0, Command::LaunchSetQuantize { quantize: LaunchQuantize::Quarter }));
        let (sound, session, short) = perform(&steps, 12 * BEAT);
        prop_assert_eq!(differs(&sound, &song(&session, 12 * BEAT), &short), None);
    }
}
