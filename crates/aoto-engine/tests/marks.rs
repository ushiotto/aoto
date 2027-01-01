//! 演奏の印 (`aoto_engine::marks`): トラックの音の出所が替わったことが、起きたフレームと拍で、1 つも欠けずに出ること。

#![cfg(test)]

use std::collections::{BTreeMap, BTreeSet};

use aoto_core::{
    Beats, ClipId, ClipOrigin, Command, EnvelopeTarget, FollowDeed, FollowUnit, Generation,
    LaunchQuantize, LineHome, MixParam, SampleRate, Session, SongPosition, TakeEnd, TrackId,
    MAX_BPM, MAX_TRACKS,
};
use aoto_engine::launch::Source;
use aoto_engine::marks::{most_marks, Marked, Played, PlayedMark, MARKED_FRAMES};
use aoto_engine::plan::RenderPlan;
use aoto_engine::record::AskedAt;
use aoto_engine::{Engine, Play};
use assert_no_alloc::{assert_no_alloc, AllocDisabler};
use proptest::prelude::*;

#[global_allocator]
static ALLOCATOR: AllocDisabler = AllocDisabler;

const SR: u32 = 48_000;
/// 120 BPM、48 kHz での 1 拍。
const BEAT: usize = 24_000;
const SCENES: usize = 3;

#[derive(Debug, Clone)]
enum Step {
    /// 編集か再生のコマンド。計画が届く。
    Do(Command),
    /// 印を頼む (いまの再生の世代で)。
    Mark,
    Finish,
    /// 別の文書。
    Open,
}

fn launch(track: usize, scene: usize) -> Command {
    Command::ClipLaunch {
        track: track.into(),
        scene: scene.into(),
    }
}

fn stop(track: usize) -> Command {
    Command::TrackStop {
        track: track.into(),
    }
}

fn back(track: usize) -> Command {
    Command::ArrangeReturn {
        track: Some(track.into()),
        now: false,
    }
}

fn seek(beats: f64) -> Command {
    Command::TransportSeek {
        position: SongPosition::Beats(beats),
    }
}

fn follow(track: usize, scene: usize, a: FollowDeed<aoto_core::ClipRef>) -> Command {
    Command::ClipSetFollow {
        track: track.into(),
        scene: scene.into(),
        count: 1,
        unit: FollowUnit::Loops,
        a,
        chance_a: 100,
        b: FollowDeed::Nothing,
        chance_b: 0,
    }
}

/// `tracks` 本のトラックに、`beats` 拍のクリップが 3 つずつ。トラック 1 には、曲の配置が拍 0 から 2 まである。境界は 1 拍。
fn band(tracks: usize, beats: f64) -> Session {
    let mut session = Session::default();
    let quantize = LaunchQuantize::Quarter;
    let mut all = vec![Command::LaunchSetQuantize { quantize }];
    all.extend((0..SCENES).map(|at| Command::SceneAdd {
        name: format!("S{at}"),
    }));
    for track in 1..=tracks {
        all.push(Command::TrackAdd {
            name: format!("T{track}"),
        });
        for scene in 1..=SCENES {
            all.push(Command::ClipSet {
                track: track.into(),
                scene: scene.into(),
                name: format!("{track}/{scene}"),
            });
            all.push(Command::ClipSetLength {
                track: track.into(),
                scene: scene.into(),
                beats,
            });
        }
    }
    all.push(Command::ArrangeAdd {
        track: 1.into(),
        scene: 1.into(),
        start: SongPosition::Beats(0.0),
        length: Some(2.0),
    });
    for command in all {
        let done = session.dispatch(&command);
        done.unwrap_or_else(|error| panic!("{command:?}: {error}"));
    }
    session
}

/// 印だけから組み立て直した、いま鳴っているもの。
#[derive(Default)]
struct Told {
    begun: bool,
    ended: bool,
    now: BTreeMap<TrackId, Played>,
    /// 前に見比べたときの、曲を鳴らしているトラックの世代と、そのあとで、もう 1 度曲に戻ったもの。
    songs: BTreeMap<TrackId, u64>,
    returned: BTreeSet<TrackId>,
}

impl Told {
    fn hear(&mut self, mark: &PlayedMark) {
        assert!(!self.ended, "終わりのあとに {mark:?}");
        match mark.what {
            Marked::Began => self.begun = true,
            Marked::Source { track, now } => {
                assert!(self.begun, "始まりの前に {mark:?}");
                let before = self.now.insert(track, now);
                self.songs.remove(&track);
                assert_ne!(before.unwrap_or(Played::Song), now, "替わっていない");
            }
            Marked::Returned { track } => {
                let before = self.now.get(&track).copied().unwrap_or(Played::Song);
                assert_eq!(before, Played::Song, "曲を鳴らしていないのに {mark:?}");
                self.returned.insert(track);
            }
            Marked::Wrapped { end } => {
                let by = Beats::from_ticks(end.ticks() - mark.beat.ticks());
                for played in self.now.values_mut() {
                    if let Played::Clip { origin, .. } = played {
                        *origin = ClipOrigin::from_ticks(
                            origin.ticks() - i64::try_from(by.ticks()).expect("small"),
                        );
                    }
                }
            }
            Marked::Ended(_) => self.ended = true,
        }
    }

    /// エンジンの報告と同じか。
    fn check(&mut self, engine: &Engine) {
        if !self.begun || self.ended {
            return;
        }
        let lanes = engine.launches().lanes;
        let real: BTreeMap<TrackId, Source> = lanes
            .iter()
            .flatten()
            .map(|own| (own.track, own.lane.source))
            .collect();
        for (track, source) in &real {
            let told = self.now.get(track).copied().unwrap_or(Played::Song);
            match (told, source) {
                (Played::Song, Source::Song { .. }) | (Played::Stopped, Source::Stopped) => {}
                (
                    Played::Clip {
                        clip,
                        origin,
                        launch,
                    },
                    Source::Session(active),
                ) => {
                    assert_eq!((origin, launch), (active.origin, active.launch));
                    assert!(active.moved.is_none_or(|moved| moved == clip));
                }
                _ => panic!("印では {told:?}、エンジンでは {source:?}"),
            }
        }
        // 報告にないのは、消えたトラックか、曲から 1 度も離れていないトラック。消えて戻れば、はじめから: 前の世代とは比べない。
        self.songs.retain(|track, _| real.contains_key(track));
        for (track, source) in &real {
            let Source::Song { launch } = source else {
                continue;
            };
            if let Some(before) = self.songs.insert(*track, *launch) {
                assert_eq!(before != *launch, self.returned.contains(track), "{track}");
            }
        }
        self.returned.clear();
        for (track, told) in &self.now {
            assert!(
                *told == Played::Song || real.contains_key(track),
                "{track}: {told:?}"
            );
        }
    }
}

/// `steps` を、それぞれのフレームで通しながら鳴らして、出た印を集める。ブロックごとに、報告と見比べる。
fn play(
    session: &Session,
    steps: &[(usize, Step)],
    frames: usize,
    sizes: &[usize],
) -> Vec<PlayedMark> {
    let mut session = session.clone();
    let mut generation = Generation::FIRST;
    let mut engine = Engine::playing(SR, Play::Song);
    let mut steps = steps.iter().peekable();
    let mut sizes = sizes.iter().cycle();
    let plan_of = |session: &Session, generation| {
        RenderPlan::new(generation, session.project(), session.runtime(), SR)
    };
    let mut plan = plan_of(&session, generation);
    let (mut found, mut told) = (Vec::new(), Told::default());
    let mut done = 0;
    while done < frames {
        while let Some((_, step)) = steps.next_if(|(frame, _)| *frame <= done) {
            match step {
                Step::Do(command) => {
                    // でたらめに選んだものは、断られてよい。
                    let _ = session.dispatch(command);
                    plan = plan_of(&session, generation);
                }
                Step::Mark => {
                    // 前の頼みは、印なしで忘れられる。
                    told = Told::default();
                    let transport = session.runtime().transport();
                    engine.mark_played(AskedAt {
                        document: generation,
                        starts: transport.starts(),
                        seeks: transport.seeks(),
                        stops: transport.stops(),
                    });
                }
                Step::Finish => engine.stop_marking(),
                Step::Open => {
                    generation = generation.next();
                    plan = plan_of(&session, generation);
                }
            }
        }
        let until = steps.peek().map_or(frames, |(frame, _)| *frame);
        let len = (*sizes.next().expect("a size")).min(until - done);
        let mut out = vec![0.0; len * 2];
        assert_no_alloc(|| engine.render(&plan, &mut out));
        for mark in engine.played_marks() {
            told.hear(mark);
            found.push(*mark);
        }
        told.check(&engine);
        done += len;
    }
    found
}

const START: Step = Step::Do(Command::TransportStart);

/// 印を短く書いたもの: フレーム、拍、起きたこと。クリップは、シーンの番号と頭の拍で。
type Seen = (usize, f64, String);

fn short(session: &Session, marks: &[PlayedMark]) -> Vec<Seen> {
    let scene_of = |id: ClipId| {
        let mut tracks = session.project().tracks.iter();
        let found = tracks.find_map(|track| {
            let mut clips = track.clips.iter();
            clips.position(|own| own.as_ref().is_some_and(|own| own.id == id))
        });
        found.expect("a clip of the session") + 1
    };
    let number = |id: TrackId| {
        let mut tracks = session.project().tracks.iter();
        tracks.position(|own| own.id == id).expect("a track") + 1
    };
    let what = |mark: &PlayedMark| match mark.what {
        Marked::Began => "began".to_owned(),
        Marked::Wrapped { end } => format!("wrapped at {}", end.to_f64()),
        Marked::Ended(why) => format!("ended: {}", why.name()),
        Marked::Returned { track } => format!("{} song again", number(track)),
        Marked::Source { track, now } => match now {
            Played::Song => format!("{} song", number(track)),
            Played::Stopped => format!("{} stopped", number(track)),
            Played::Clip { clip, origin, .. } => {
                let scene = scene_of(clip);
                format!("{} scene {scene} from {}", number(track), origin.to_f64())
            }
        },
    };
    let marks = marks.iter();
    marks
        .map(|mark| {
            let frame = usize::try_from(mark.frame.get()).expect("small");
            (frame, mark.beat.to_f64(), what(mark))
        })
        .collect()
}

fn seen(session: &Session, steps: &[(usize, Step)], frames: usize) -> Vec<Seen> {
    let marks = play(session, steps, frames, &[512]);
    for sizes in [&[4096, 3, 77][..], &[1_000]] {
        assert_eq!(marks, play(session, steps, frames, sizes), "{sizes:?}");
    }
    short(session, &marks)
}

fn expect(found: &[Seen], expected: &[(usize, f64, &str)]) {
    let found: Vec<(usize, f64, &str)> = found
        .iter()
        .map(|(frame, beat, what)| (*frame, *beat, what.as_str()))
        .collect();
    assert_eq!(found, expected);
}

#[test]
fn a_launch_a_stop_and_a_return_are_told_on_their_boundary() {
    let session = band(2, 4.0);
    let steps = [
        (0, START),
        (0, Step::Mark),
        (100, Step::Do(launch(2, 1))),
        (BEAT + 100, Step::Do(launch(2, 3))),
        (2 * BEAT + 100, Step::Do(stop(2))),
        (3 * BEAT + 100, Step::Do(back(2))),
        (5 * BEAT + 100, Step::Finish),
    ];
    // トラック 1 は曲を鳴らし続ける: 配置の終わりを越えても、印は付かない。
    expect(
        &seen(&session, &steps, 6 * BEAT),
        &[
            (0, 0.0, "began"),
            (BEAT, 1.0, "2 scene 1 from 1"),
            (2 * BEAT, 2.0, "2 scene 3 from 2"),
            (3 * BEAT, 3.0, "2 stopped"),
            (4 * BEAT, 4.0, "2 song"),
            (5 * BEAT + 100, 5.0 + 100.0 / 24_000.0, "ended: asked"),
        ],
    );
}

/// 曲を鳴らしているトラックを曲に戻すと、鳴るものは替わらないが、手の値を線が取り返す境界に、印が付く。頼むたびに 1 つ。
#[test]
fn giving_back_a_track_that_plays_the_song_is_told_on_its_boundary() {
    let mut session = band(2, 4.0);
    let pan = MixParam::Pan;
    let line = Command::EnvelopeSet {
        track: 1.into(),
        scene: LineHome::Song,
        target: EnvelopeTarget::TrackMix { param: pan },
        points: vec!["0:0.25".parse().expect("a point")],
    };
    session.dispatch(&line).expect("a line");
    let turn = |value| {
        Step::Do(Command::TrackSetMix {
            track: 1.into(),
            param: pan,
            value,
        })
    };
    let steps = [
        (0, Step::Do(back(1))),
        (0, START),
        (0, Step::Mark),
        (BEAT, turn(0.5)),
        (BEAT + 100, Step::Do(back(1))),
        (2 * BEAT + 50, turn(-0.5)),
        (2 * BEAT + 100, Step::Do(back(1))),
        (2 * BEAT + 200, Step::Do(launch(2, 1))),
    ];
    // 録り始めたときに、もう戻っていたものは、言わない。
    expect(
        &seen(&session, &steps, 6 * BEAT),
        &[
            (0, 0.0, "began"),
            (2 * BEAT, 2.0, "1 song again"),
            (3 * BEAT, 3.0, "1 song again"),
            (3 * BEAT, 3.0, "2 scene 1 from 3"),
        ],
    );
}

/// 境界がフレームの途中にあるテンポでも、拍は境界ちょうどで、フレームはそれを含むもの。
#[test]
fn the_beat_is_the_boundary_even_between_two_frames() {
    let mut session = band(1, 4.0);
    session
        .dispatch(&Command::TempoSet { bpm: 133.7 })
        .expect("tempo");
    let steps = [
        (0, START),
        (0, Step::Mark),
        (10, Step::Do(launch(1, 2))),
        (30_000, Step::Do(stop(1))),
    ];
    let found = seen(&session, &steps, 3 * BEAT);
    let beats: Vec<(f64, &str)> = found.iter().map(|own| (own.1, own.2.as_str())).collect();
    let expected = [
        (0.0, "began"),
        (1.0, "1 scene 2 from 1"),
        (2.0, "1 stopped"),
    ];
    assert_eq!(beats, expected);
    let frame = 48_000.0 * 60.0 / 133.7;
    assert!((found[1].0 as f64 - frame).abs() < 1.0, "{}", found[1].0);
}

/// 起動してあるものは、録り始めたところで印になる。同じクリップの起動し直しも、違うもの。
#[test]
fn what_already_sounds_is_told_first_and_a_retrigger_counts() {
    let session = band(3, 4.0);
    let steps = [
        (0, Step::Do(launch(2, 1))),
        (0, Step::Do(stop(3))),
        (BEAT / 2, Step::Mark),
        (3 * BEAT + 10, Step::Do(launch(2, 1))),
    ];
    expect(
        &seen(&session, &steps, 5 * BEAT),
        &[
            (BEAT / 2, 0.5, "began"),
            (BEAT / 2, 0.5, "2 scene 1 from 0"),
            (BEAT / 2, 0.5, "3 stopped"),
            (4 * BEAT, 4.0, "2 scene 1 from 4"),
        ],
    );
}

#[test]
fn follow_actions_are_told_and_staying_is_not() {
    let mut session = band(1, 1.0);
    let steps = [
        follow(1, 1, FollowDeed::Next),
        follow(1, 2, FollowDeed::Again),
    ];
    for command in steps {
        session.dispatch(&command).expect("follow");
    }
    let steps = [
        (0, Step::Do(launch(1, 1))),
        (0, Step::Mark),
        (2 * BEAT + 10, Step::Do(follow(1, 2, FollowDeed::Nothing))),
        (4 * BEAT + 10, Step::Do(follow(1, 2, FollowDeed::Stop))),
    ];
    expect(
        &seen(&session, &steps, 6 * BEAT),
        &[
            (0, 0.0, "began"),
            (0, 0.0, "1 scene 1 from 0"),
            (BEAT, 1.0, "1 scene 2 from 1"),
            (2 * BEAT, 2.0, "1 scene 2 from 2"),
            (5 * BEAT, 5.0, "1 stopped"),
        ],
    );
}

/// 折り返しは印 1 つ。続いているクリップには付かず、折り返したフレームの起動は、ループの頭から。
#[test]
fn a_loop_turns_once_and_the_clips_go_on() {
    let mut session = band(2, 4.0);
    for command in [
        Command::LoopSet {
            start: SongPosition::Beats(0.0),
            end: SongPosition::Beats(2.0),
        },
        Command::LoopSetEnabled { enabled: true },
    ] {
        session.dispatch(&command).expect("loop");
    }
    let steps = [
        (0, Step::Do(launch(2, 1))),
        (0, Step::Mark),
        (3 * BEAT + 10, Step::Do(launch(1, 2))),
    ];
    expect(
        &seen(&session, &steps, 5 * BEAT),
        &[
            (0, 0.0, "began"),
            (0, 0.0, "2 scene 1 from 0"),
            (2 * BEAT, 0.0, "wrapped at 2"),
            (4 * BEAT, 0.0, "wrapped at 2"),
            (4 * BEAT, 0.0, "1 scene 2 from 0"),
        ],
    );
}

#[test]
fn stopping_seeking_and_another_document_end_it_on_their_frame() {
    let session = band(1, 4.0);
    for (step, why) in [
        (Step::Do(Command::TransportStop), "ended: transport_stopped"),
        (Step::Do(seek(8.0)), "ended: moved"),
        (Step::Open, "ended: document_replaced"),
        (Step::Finish, "ended: asked"),
    ] {
        let steps = [(0, START), (0, Step::Mark), (BEAT, step)];
        expect(
            &seen(&session, &steps, 3 * BEAT),
            &[(0, 0.0, "began"), (BEAT, 1.0, why)],
        );
    }
}

/// 止まっているあいだに頼めば、動き出したフレームから。その前に頭出しをしたら、移した先から。やめるのは、いつでもすぐ。
#[test]
fn asked_while_stopped_it_waits_for_the_song() {
    let session = band(1, 4.0);
    let steps = [
        (0, Step::Mark),
        (500, Step::Do(seek(2.0))),
        (1_000, START),
        (1_000, Step::Do(Command::CountInSet { bars: 0 })),
    ];
    expect(&seen(&session, &steps, BEAT), &[(1_000, 2.0, "began")]);
    let steps = [(0, Step::Mark), (500, Step::Finish)];
    expect(&seen(&session, &steps, BEAT), &[(500, 0.0, "ended: asked")]);
}

/// 出力のレートの違う計画が届いたら、時計が替わる: 終わる。
#[test]
fn a_plan_for_another_rate_ends_it() {
    let mut session = band(1, 4.0);
    session.dispatch(&Command::TransportStart).expect("start");
    let transport = session.runtime().transport();
    let mut engine = Engine::playing(SR, Play::Song);
    engine.mark_played(AskedAt {
        document: Generation::FIRST,
        starts: transport.starts(),
        seeks: transport.seeks(),
        stops: transport.stops(),
    });
    let mut out = vec![0.0; 1024];
    for rate in [SR, 44_100] {
        let plan = RenderPlan::new(
            Generation::FIRST,
            session.project(),
            session.runtime(),
            rate,
        );
        engine.render(&plan, &mut out);
    }
    let found = short(&session, engine.played_marks());
    assert_eq!(found[0].2, format!("ended: {}", TakeEnd::OutputLost.name()));
}

/// 置き場の大きさを決めた、いちばん悪い場合: すべてのトラックが、いちばん速いテンポで、1/4 拍ごとに替わり、ループも 1/4 拍で折り返す。行も 1 拍ごとに移る。
/// 4096 フレームなら足りる。それより長いブロックで足りなくなったら、黙って落とさず、終わりの印になる。
#[test]
fn the_worst_block_fits_and_a_longer_one_ends_it_loudly() {
    const LOW: u32 = 8_000;
    let mut session = band(MAX_TRACKS, 0.25);
    let mut all = vec![
        Command::TempoSet { bpm: MAX_BPM },
        Command::LoopSet {
            start: SongPosition::Beats(0.0),
            end: SongPosition::Beats(0.25),
        },
        Command::LoopSetEnabled { enabled: true },
    ];
    for track in 1..=MAX_TRACKS {
        for scene in 1..=SCENES {
            all.push(follow(track, scene, FollowDeed::Other));
        }
    }
    // 行も、いちばん短い間隔で移る。
    all.extend((1..=SCENES).map(|scene| Command::SceneSetFollow {
        scene: scene.into(),
        count: 1,
        unit: aoto_core::SceneFollowUnit::Beats,
        a: aoto_core::SceneDeed::Other,
        chance_a: 100,
        b: aoto_core::SceneDeed::Nothing,
        chance_b: 0,
    }));
    all.push(Command::SceneLaunch { scene: 1.into() });
    for command in all {
        session.dispatch(&command).expect("command");
    }
    let transport = session.runtime().transport();
    let asked = AskedAt {
        document: Generation::FIRST,
        starts: transport.starts(),
        seeks: transport.seeks(),
        stops: transport.stops(),
    };
    let most = most_marks(SampleRate::clamped(LOW));
    for (frames, fits) in [(MARKED_FRAMES, true), (3 * MARKED_FRAMES, false)] {
        // 計画の置き場を受け取れるのは、エンジン 1 つだけ。
        let plan = RenderPlan::new(Generation::FIRST, session.project(), session.runtime(), LOW);
        let mut engine = Engine::playing(LOW, Play::Song);
        engine.mark_played(asked);
        let mut out = vec![0.0; frames * 2];
        assert_no_alloc(|| engine.render(&plan, &mut out));
        let marks = engine.played_marks();
        // 34 回替わる。
        assert!(marks.len() > 34 * MAX_TRACKS, "{}", marks.len());
        assert!(marks.len() <= most);
        let last = marks.last().expect("a mark").what;
        assert_eq!(last != Marked::Ended(TakeEnd::Crowded), fits, "{frames}");
        if fits {
            assert_no_alloc(|| engine.render(&plan, &mut out));
            assert!(engine.played_marks().len() < most);
        }
    }
}

/// 頼んでも、音は 1 ビットも変わらない。
#[test]
fn asking_for_marks_never_changes_the_sound() {
    let mut session = band(2, 1.0);
    for command in [
        Command::NoteAdd {
            track: 2.into(),
            scene: 1.into(),
            pitch: 57,
            start: 0.0,
            length: 0.5,
            velocity: 100,
        },
        follow(2, 1, FollowDeed::Next),
        launch(2, 1),
    ] {
        session.dispatch(&command).expect("command");
    }
    let transport = session.runtime().transport();
    let asked = AskedAt {
        document: Generation::FIRST,
        starts: transport.starts(),
        seeks: transport.seeks(),
        stops: transport.stops(),
    };
    let sound = |marked: bool| {
        let plan = RenderPlan::new(Generation::FIRST, session.project(), session.runtime(), SR);
        let mut engine = Engine::playing(SR, Play::Song);
        if marked {
            engine.mark_played(asked);
        }
        let mut out = vec![0.0; 6 * BEAT];
        engine.render(&plan, &mut out);
        assert_eq!(!engine.played_marks().is_empty(), marked);
        out.iter().map(|x: &f32| x.to_bits()).collect::<Vec<_>>()
    };
    let plain = sound(false);
    assert!(plain.iter().any(|x| *x != 0));
    assert_eq!(plain, sound(true));
}

fn any_step() -> impl Strategy<Value = Step> {
    let deed = prop_oneof![
        Just(FollowDeed::Next),
        Just(FollowDeed::Again),
        Just(FollowDeed::Stop),
        Just(FollowDeed::Other),
        Just(FollowDeed::Nothing),
    ];
    let quantize = prop_oneof![
        Just(LaunchQuantize::None),
        Just(LaunchQuantize::Bar),
        Just(LaunchQuantize::Quarter),
    ];
    prop_oneof![
        8 => (1..=3_usize, 1..=SCENES).prop_map(|(track, scene)| Step::Do(launch(track, scene))),
        2 => (1..=3_usize).prop_map(|track| Step::Do(stop(track))),
        2 => (1..=3_usize).prop_map(|track| Step::Do(back(track))),
        3 => (1..=3_usize, 1..=SCENES, deed)
            .prop_map(|(track, scene, deed)| Step::Do(follow(track, scene, deed))),
        2 => quantize.prop_map(|quantize| Step::Do(Command::LaunchSetQuantize { quantize })),
        1 => (60.0..400.0_f64).prop_map(|bpm| Step::Do(Command::TempoSet { bpm })),
        1 => any::<bool>().prop_map(|enabled| Step::Do(Command::LoopSetEnabled { enabled })),
        // クリップが消える、戻る、トラックが消える、足される。
        1 => (1..=3_usize, 1..=SCENES).prop_map(|(track, scene)| Step::Do(Command::ClipClear {
            track: track.into(),
            scene: scene.into(),
        })),
        1 => (1..=3_usize).prop_map(|track| Step::Do(Command::TrackRemove { track: track.into() })),
        1 => Just(Step::Do(Command::TrackAdd { name: "New".to_owned() })),
        1 => Just(Step::Do(Command::Undo)),
        1 => Just(START),
        1 => Just(Step::Mark),
    ]
}

proptest! {
    #![proptest_config(aoto_cases::usual(96))]

    /// 印だけをつないだものは、いつもエンジンの報告と同じ (`play` がブロックごとに見比べる)。ブロックの切り方で、印は変わらない。
    #[test]
    fn the_marks_alone_say_what_the_engine_plays(
        steps in prop::collection::vec((0..6 * BEAT, any_step()), 1..14),
        sizes in prop::collection::vec(1..3_000_usize, 1..5),
    ) {
        let mut session = band(3, 1.0);
        session.dispatch(&Command::LoopSet {
            start: SongPosition::Beats(1.0),
            end: SongPosition::Beats(2.5),
        }).expect("loop");
        let mut all = vec![(0, START), (0, Step::Mark)];
        let mut steps = steps;
        steps.sort_by_key(|(frame, _)| *frame);
        all.extend(steps);
        let whole = play(&session, &all, 7 * BEAT, &[4096]);
        prop_assert_eq!(&whole, &play(&session, &all, 7 * BEAT, &sizes));
        let frames: Vec<_> = whole.iter().map(|mark| mark.frame).collect();
        prop_assert!(frames.is_sorted());
    }
}

/// 行が移ったところは、替わったすべてのトラックの印になる。拍は、境界の拍ちょうど。
#[test]
fn a_moved_row_marks_every_track_at_its_beat() {
    let mut session = band(3, 4.0);
    for command in [
        Command::SceneSetFollow {
            scene: 1.into(),
            count: 2,
            unit: aoto_core::SceneFollowUnit::Beats,
            a: aoto_core::SceneDeed::Next,
            chance_a: 100,
            b: aoto_core::SceneDeed::Nothing,
            chance_b: 0,
        },
        Command::SceneLaunch { scene: 1.into() },
    ] {
        session.dispatch(&command).expect("command");
    }
    let transport = session.runtime().transport();
    let mut engine = Engine::playing(SR, Play::Song);
    engine.mark_played(AskedAt {
        document: Generation::FIRST,
        starts: transport.starts(),
        seeks: transport.seeks(),
        stops: transport.stops(),
    });
    let plan = RenderPlan::new(Generation::FIRST, session.project(), session.runtime(), SR);
    let mut moved = Vec::new();
    let mut out = vec![0.0; 2 * 4_000];
    for _ in 0..30 {
        engine.render(&plan, &mut out);
        let marks = engine.played_marks().iter();
        moved.extend(marks.filter(|own| own.beat > Beats::ZERO).copied());
    }
    let second = |track: usize| {
        session.project().tracks[track].clips[1]
            .as_ref()
            .map(|own| own.id)
    };
    let expected: Vec<_> = (0..3).map(second).collect();
    let found = moved.iter().map(|own| match own.what {
        Marked::Source {
            now: Played::Clip { clip, .. },
            ..
        } => Some(clip),
        _ => None,
    });
    assert_eq!(found.collect::<Vec<_>>(), expected);
    let two = Beats::from_f64(2.0).expect("beats");
    assert!(moved.iter().all(|own| own.beat == two), "{moved:?}");
}
