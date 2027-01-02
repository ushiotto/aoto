//! 曲の次の境界を知らせること (`aoto_engine::boundary`): 同じ格子を待つ起動と同じフレームに来て、待っても、曲は 1 ビットも変わらない。

#![cfg(test)]

use aoto_core::{
    Beats, Command, Generation, Grid, LaunchQuantize, RecordEdge, Session, SongPosition, TrackId,
};
use aoto_engine::boundary::{Call, Reached};
use aoto_engine::jot::{Jot, JotOrder};
use aoto_engine::marks::{Marked, Played, PlayedMark};
use aoto_engine::plan::RenderPlan;
use aoto_engine::record::{AskedAt, RecordOrder};
use aoto_engine::{Engine, Play};
use proptest::prelude::*;

const SR: u32 = 48_000;
/// 120 BPM での 1 拍。
const BEAT: usize = 24_000;

fn run(session: &mut Session, command: &Command) {
    let done = session.dispatch(command);
    done.unwrap_or_else(|error| panic!("{command:?}: {error}"));
}

/// 鳴っているデモの曲に、起動を試すためだけの、音のないクリップを持つトラックを足したもの。そのトラックの番号と ID。
fn song(changes: &[Command]) -> (Session, usize, TrackId) {
    let mut session = Session::demo();
    run(
        &mut session,
        &Command::TrackAdd {
            name: "Oracle".to_owned(),
        },
    );
    let track = session.project().tracks.len();
    let own = Command::ClipSet {
        track: track.into(),
        scene: 1.into(),
        name: "silent".to_owned(),
    };
    run(&mut session, &own);
    for command in changes {
        run(&mut session, command);
    }
    run(&mut session, &Command::SceneLaunch { scene: 3.into() });
    let id = session.project().tracks[track - 1].id;
    (session, track, id)
}

/// 途中で頼むこと。
#[derive(Debug, Clone, Copy, PartialEq)]
enum Ask {
    Nothing,
    /// 境界を待つ。
    Listen(LaunchQuantize),
    /// 境界の、このフレーム数だけ前に知らせてもらう。
    Early(LaunchQuantize, u64),
    /// 同じ格子で、音のないクリップを起動する。
    Launch(LaunchQuantize),
}

/// 1 度鳴らして、起きたことのすべて。
#[derive(Debug, Default, PartialEq)]
struct Heard {
    sound: Vec<u32>,
    marks: Vec<PlayedMark>,
    jots: Vec<Jot>,
    edges: Vec<RecordEdge>,
}

/// いまの再生の世代で、印を頼む。
fn asked(session: &Session) -> AskedAt {
    let transport = session.runtime().transport();
    AskedAt {
        document: Generation::FIRST,
        starts: transport.starts(),
        seeks: transport.seeks(),
        stops: transport.stops(),
    }
}

/// `steps` を、それぞれのフレームで通しながら鳴らす。演奏も、弾いた鍵も、音も録っている。返すのは、起きたことと、境界が来た
/// フレームと拍 (来た回数だけ)。
fn play(
    (session, track): (&Session, usize),
    (at, ask): (usize, Ask),
    steps: &[(usize, Command)],
    frames: usize,
    sizes: &[usize],
) -> (Heard, Vec<(usize, Beats)>) {
    let mut session = session.clone();
    let plan_of = |session: &Session| {
        RenderPlan::new(Generation::FIRST, session.project(), session.runtime(), SR)
    };
    let mut plan = plan_of(&session);
    let mut engine = Engine::playing(SR, Play::Song);
    let transport = session.runtime().transport();
    let when = RecordOrder {
        document: Generation::FIRST,
        starts: transport.starts(),
        seeks: transport.seeks(),
        stops: transport.stops(),
        start: Grid::Bar,
        stop: Grid::Bar,
        punch: None,
    };
    engine.mark_played(asked(&session));
    engine.record(when);
    engine.jot_down(JotOrder {
        when,
        track: session.project().tracks[0].id,
        into: None,
    });
    let mut steps = steps.iter().peekable();
    let mut sizes = sizes.iter().cycle();
    let (mut heard, mut reached) = (Heard::default(), Vec::new());
    let mut waiting = None;
    let mut ask = Some(ask);
    let mut done = 0;
    while done < frames {
        while let Some((_, command)) = steps.next_if(|(frame, _)| *frame <= done) {
            // でたらめに選んだものは、断られてよい。
            let _ = session.dispatch(command);
            plan = plan_of(&session);
            // 頭出しは、前の頼みの印を終わらせる。
            engine.mark_played(asked(&session));
        }
        if let Some(ask) = ask.take_if(|_| at <= done) {
            match ask {
                Ask::Nothing => {}
                Ask::Listen(quantize) => {
                    waiting = Some(Call::from(quantize.grid()));
                    engine.listen_for(waiting);
                }
                Ask::Early(quantize, ahead) => {
                    let grid = quantize.grid();
                    waiting = Some(Call { grid, ahead });
                    engine.listen_for(waiting);
                }
                Ask::Launch(quantize) => {
                    run(&mut session, &Command::LaunchSetQuantize { quantize });
                    let (track, scene) = (track.into(), 1.into());
                    run(&mut session, &Command::ClipLaunch { track, scene });
                    plan = plan_of(&session);
                }
            }
        }
        let next = steps.peek().map_or(frames, |(frame, _)| *frame);
        let next = if ask.is_some() { next.min(at) } else { next };
        let len = (*sizes.next().expect("a size")).min(next.min(frames) - done);
        // 計画が替わらなければ、前もって言える。
        let is_same = engine.adopted() == Some(plan.stamp());
        let ahead = waiting
            .filter(|_| is_same)
            .map(|call| engine.boundary_ahead(&plan, call));
        let mut out = vec![0.0; len * 2];
        engine.render(&plan, &mut out);
        heard.sound.extend(out.iter().map(|value| value.to_bits()));
        heard.marks.extend(engine.played_marks());
        heard.jots.extend(engine.jots());
        heard.edges.extend(engine.record_edges());
        if let Some(Reached { offset, beat }) = engine.reached() {
            assert!(offset < len);
            assert!(
                ahead.is_none_or(|ahead| ahead == Some(beat)),
                "{ahead:?} {beat:?}"
            );
            waiting = None;
            reached.push((done + offset, beat));
        }
        done += len;
    }
    (heard, reached)
}

/// 音のないクリップが鳴り始めたフレームと、その拍。
fn launched(heard: &Heard, id: TrackId) -> Vec<usize> {
    let starts = heard.marks.iter().filter(|mark| {
        matches!(mark.what, Marked::Source { track, now: Played::Clip { .. } } if track == id)
    });
    starts
        .map(|mark| usize::try_from(mark.frame.get()).expect("small"))
        .collect()
}

#[test]
fn the_boundary_comes_once_on_its_frame() {
    let (session, track, _) = song(&[Command::TempoSet { bpm: 120.0 }]);
    for (quantize, at, frame, beat) in [
        (LaunchQuantize::Quarter, 100, BEAT, 1.0),
        (LaunchQuantize::Bar, 100, 4 * BEAT, 4.0),
        (LaunchQuantize::Bar, 4 * BEAT, 4 * BEAT, 4.0),
        (LaunchQuantize::TwoBars, BEAT, 8 * BEAT, 8.0),
        (LaunchQuantize::None, 777, 777, 777.0 / 24_000.0),
    ] {
        for sizes in [&[512][..], &[1_000, 1, 77], &[9 * BEAT]] {
            let listen = (at, Ask::Listen(quantize));
            let (_, reached) = play((&session, track), listen, &[], 9 * BEAT, sizes);
            assert_eq!(reached.len(), 1, "{quantize:?}");
            assert_eq!(reached[0].0, frame, "{quantize:?}");
            assert!((reached[0].1.to_f64() - beat).abs() < 1e-3, "{quantize:?}");
        }
    }
}

/// 境界の前に曲のループが終わるなら、折り返したところ。次の小節は、そのままでは来ない。
#[test]
fn a_loop_that_ends_before_the_boundary_turns_to_it() {
    let at = SongPosition::Beats;
    let (session, track, _) = song(&[
        Command::TempoSet { bpm: 120.0 },
        Command::LoopSet {
            start: at(1.0),
            end: at(3.5),
        },
        Command::LoopSetEnabled { enabled: true },
    ]);
    for sizes in [&[512][..], &[9 * BEAT]] {
        let listen = (100, Ask::Listen(LaunchQuantize::Bar));
        let (_, reached) = play((&session, track), listen, &[], 9 * BEAT, sizes);
        let turn = 3 * BEAT + BEAT / 2;
        assert_eq!(reached, [(turn, Beats::from_f64(1.0).expect("beats"))]);
    }
}

/// 止まっている曲と、数えているあいだは、来ない。頼みは残り、曲が動いたところから数える。
#[test]
fn a_song_that_stands_still_has_no_boundary() {
    let mut session = Session::demo();
    run(&mut session, &Command::TempoSet { bpm: 120.0 });
    run(&mut session, &Command::CountInSet { bars: 1 });
    let plan = |session: &Session| {
        RenderPlan::new(Generation::FIRST, session.project(), session.runtime(), SR)
    };
    let mut engine = Engine::playing(SR, Play::Song);
    let mut render = |plan: &RenderPlan, frames: usize| {
        engine.listen_for(engine.reached().is_none().then_some(Grid::Bar.into()));
        let before = engine.boundary_ahead(plan, Grid::Bar.into());
        engine.render(plan, &mut vec![0.0; frames * 2]);
        (before, engine.reached())
    };
    let still = plan(&session);
    assert_eq!(render(&still, 5 * BEAT), (None, None));
    run(&mut session, &Command::TransportStart);
    let counting = plan(&session);
    // はじめのブロックの前は、まだ数え始めていない。
    assert_eq!(render(&counting, 1), (None, None));
    let ahead = Some(Beats::ZERO);
    assert_eq!(render(&counting, 4 * BEAT - 2), (ahead, None));
    let start = Reached {
        offset: 1,
        beat: Beats::ZERO,
    };
    assert_eq!(render(&counting, 100), (ahead, Some(start)));
}

/// 早めに知らせてもらう。境界がそれより近ければ、次の境界。テンポが途中で変わっても、ループを折り返しても、カウントインの途中でも、ちょうど
/// その長さだけ前。
#[test]
fn a_boundary_can_be_told_ahead_of_its_frame() {
    let at = SongPosition::Beats;
    let long = BEAT as u64;
    let faster = Command::TempoChangeSet {
        at: at(3.0),
        bpm: 240.0,
    };
    let turning = [
        Command::LoopSet {
            start: at(1.0),
            end: at(3.5),
        },
        Command::LoopSetEnabled { enabled: true },
    ];
    for (changes, ahead, starts, beat) in [
        (vec![], 0, 4 * BEAT, 4.0),
        (vec![], long / 2, 4 * BEAT - BEAT / 2, 4.0),
        (vec![], 4 * long, 4 * BEAT, 8.0),
        // 4 拍めは、半分の長さ。1 拍ぶん前は、その前のテンポにかかる。
        (vec![faster], long, 2 * BEAT + BEAT / 2, 4.0),
        (turning.to_vec(), long, 2 * BEAT + BEAT / 2, 1.0),
    ] {
        let mut all = vec![Command::TempoSet { bpm: 120.0 }];
        all.extend(changes);
        let (session, track, _) = song(&all);
        // 100 なら、知らせるフレームが、ブロックの頭に来る。
        for sizes in [&[512][..], &[1_000, 1, 77], &[100], &[9 * BEAT]] {
            let early = (100, Ask::Early(LaunchQuantize::Bar, ahead));
            let (_, reached) = play((&session, track), early, &[], 9 * BEAT, sizes);
            let beat = Beats::from_f64(beat).expect("beats");
            assert_eq!(reached, [(starts, beat)], "{all:?} {ahead}");
        }
    }
}

/// カウントインの途中から鳴り始めることもある: 曲の動き出しが、はじめの境界。
#[test]
fn a_boundary_can_be_told_during_the_count_in() {
    let mut session = Session::demo();
    run(&mut session, &Command::TempoSet { bpm: 120.0 });
    run(&mut session, &Command::CountInSet { bars: 1 });
    run(&mut session, &Command::TransportStart);
    for size in [64, 1_000, 5 * BEAT] {
        // 計画は、エンジン 1 つのもの。
        let plan = RenderPlan::new(Generation::FIRST, session.project(), session.runtime(), SR);
        let mut engine = Engine::playing(SR, Play::Song);
        engine.listen_for(Some(Call {
            grid: Grid::Bar,
            ahead: 1_000,
        }));
        let (mut done, mut told) = (0, None);
        while done < 5 * BEAT && told.is_none() {
            engine.render(&plan, &mut vec![0.0; size * 2]);
            told = engine.reached().map(|own| (done + own.offset, own.beat));
            done += size;
        }
        assert_eq!(told, Some((4 * BEAT - 1_000, Beats::ZERO)), "{size}");
    }
}

/// やめたら、来ない。
#[test]
fn a_boundary_nobody_wants_any_more_is_not_told() {
    let (session, ..) = song(&[]);
    let plan = RenderPlan::new(Generation::FIRST, session.project(), session.runtime(), SR);
    let mut engine = Engine::playing(SR, Play::Song);
    engine.listen_for(Some(Grid::Quarter.into()));
    engine.render(&plan, &mut vec![0.0; 200]);
    engine.listen_for(None);
    engine.render(&plan, &mut vec![0.0; 4 * BEAT * 2]);
    assert_eq!(engine.reached(), None);
}

fn quantize() -> impl Strategy<Value = LaunchQuantize> {
    prop::sample::select(LaunchQuantize::ALL.to_vec())
}

fn place() -> impl Strategy<Value = SongPosition> {
    (0..96_u32).prop_map(|sixth| SongPosition::Beats(f64::from(sixth) / 6.0))
}

/// 曲の途中のテンポと拍子の変化と、ループ。
fn change() -> impl Strategy<Value = Command> {
    prop_oneof![
        (place(), 40.0..400.0_f64).prop_map(|(at, bpm)| Command::TempoChangeSet { at, bpm }),
        (place(), 1..8_u8, prop::sample::select(vec![4_u8, 8])).prop_map(
            |(at, numerator, denominator)| Command::SignatureChangeSet {
                at,
                numerator,
                denominator
            }
        ),
        (0..48_u32, 1..24_u32).prop_map(|(start, long)| {
            let at = |third: u32| SongPosition::Beats(f64::from(third) / 3.0);
            Command::LoopSet {
                start: at(start),
                end: at(start + long),
            }
        }),
    ]
}

fn step() -> impl Strategy<Value = Command> {
    prop_oneof![
        place().prop_map(|position| Command::TransportSeek { position }),
        (40.0..400.0_f64).prop_map(|bpm| Command::TempoSet { bpm }),
        any::<bool>().prop_map(|enabled| Command::LoopSetEnabled { enabled }),
        // シーンの起動は、音のないトラックで待っている起動も取り下げるので、クリップだけ。
        (1..=3_usize, 1..=3_usize).prop_map(|(track, scene)| Command::ClipLaunch {
            track: track.into(),
            scene: scene.into(),
        }),
        change(),
    ]
}

proptest! {
    #![proptest_config(aoto_cases::usual(48))]

    /// 境界は、同じフレームで頼んだ起動が起きるフレームに、1 度だけ来る。ブロックの切り方によらない。待っても、音も、演奏の印も、弾いた鍵の印も、
    /// 録音の境も、1 つも変わらない。
    #[test]
    fn a_boundary_comes_with_the_launch_and_changes_nothing(
        changes in prop::collection::vec(change(), 0..5),
        looping in any::<bool>(),
        quantize in quantize(),
        at in 0..3 * BEAT,
        steps in prop::collection::vec((0..8 * BEAT, step()), 0..4),
        sizes in prop::collection::vec(1..3_000_usize, 1..5),
    ) {
        let (mut session, track, id) = song(&[]);
        for command in &changes {
            let _ = session.dispatch(command);
        }
        if looping {
            let _ = session.dispatch(&Command::LoopSetEnabled { enabled: true });
        }
        let mut steps = steps;
        steps.sort_by_key(|(frame, _)| *frame);
        let hear = |ask, sizes: &[usize]| play((&session, track), (at, ask), &steps, 8 * BEAT, sizes);
        let (plain, none) = hear(Ask::Nothing, &[4_096]);
        prop_assert_eq!(none, vec![]);
        let (heard, reached) = hear(Ask::Listen(quantize), &sizes);
        prop_assert!(heard == plain, "待っただけで、曲が変わりました");
        prop_assert!(reached.len() <= 1);
        let (_, again) = hear(Ask::Listen(quantize), &[4_096]);
        prop_assert_eq!(&reached, &again);
        let (other, _) = hear(Ask::Launch(quantize), &[4_096]);
        let first = launched(&other, id).first().copied();
        prop_assert_eq!(reached.first().map(|(frame, _)| *frame), first);
    }

    /// `ahead` フレーム前に知らせてもらうと、`ahead` フレームあとに頼んだ起動が起きるフレームの、ちょうど `ahead` フレーム前に来る。
    /// ブロックの切り方によらず、曲は何も変わらない。
    #[test]
    fn a_boundary_told_ahead_comes_that_long_before_the_launch(
        changes in prop::collection::vec(change(), 0..6),
        looping in any::<bool>(),
        quantize in quantize(),
        at in 0..2 * BEAT,
        ahead in prop_oneof![0..2_000_u64, 0..3 * BEAT as u64],
        sizes in prop::collection::vec(1..3_000_usize, 1..5),
    ) {
        const FRAMES: usize = 8 * BEAT;
        let (mut session, track, id) = song(&[]);
        for command in &changes {
            let _ = session.dispatch(command);
        }
        if looping {
            let _ = session.dispatch(&Command::LoopSetEnabled { enabled: true });
        }
        let hear = |ask, sizes: &[usize]| play((&session, track), ask, &[], FRAMES, sizes);
        let (plain, _) = hear((at, Ask::Nothing), &[4_096]);
        let (heard, reached) = hear((at, Ask::Early(quantize, ahead)), &sizes);
        prop_assert!(heard == plain, "待っただけで、曲が変わりました");
        let (_, again) = hear((at, Ask::Early(quantize, ahead)), &[4_096]);
        prop_assert_eq!(&reached, &again);
        let ahead = usize::try_from(ahead).expect("small");
        let (other, _) = hear((at + ahead, Ask::Launch(quantize)), &[4_096]);
        let starts = reached.first().map(|(frame, _)| frame + ahead);
        let launch = launched(&other, id).first().copied();
        prop_assert_eq!(starts.filter(|frame| *frame < FRAMES), launch);
    }
}
