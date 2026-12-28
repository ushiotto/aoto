//! 録音の境 (`aoto_engine::record`): どのフレームで始まり、折り返し、終わるか。ブロックの切り方によらないこと。

#![cfg(test)]

use aoto_core::{
    BeatRange, Beats, Bpm, Command, Generation, Grid, PunchWindow, RecordEdge, SampleFrame,
    SampleRate, Session, SongPosition, TakeEnd, TempoClock,
};
use aoto_engine::plan::RenderPlan;
use aoto_engine::record::RecordOrder;
use aoto_engine::Engine;
use assert_no_alloc::{assert_no_alloc, AllocDisabler};
use proptest::prelude::*;

#[global_allocator]
static ALLOCATOR: AllocDisabler = AllocDisabler;

const SR: u32 = 48_000;
/// 120 BPM、48 kHz での 1 拍。
const BEAT: usize = 24_000;

/// ある時点ですること。
#[derive(Debug, Clone)]
enum Step {
    /// 編集か再生のコマンド。計画が届く。
    Do(Command),
    /// 録音を頼む (いまの再生の世代で)。
    Record {
        start: Grid,
        stop: Grid,
    },
    Stop,
    /// 別の文書。
    Open,
}

fn at(beats: f64) -> SongPosition {
    SongPosition::from(beats)
}

fn beats(value: f64) -> Beats {
    Beats::from_f64(value).expect("beats")
}

/// 印を短く書いたもの: フレーム、閉じた拍、開いた拍、終わり。
type Seen = (usize, Option<f64>, Option<f64>, Option<TakeEnd>);

fn seen(edge: &RecordEdge) -> Seen {
    (
        usize::try_from(edge.frame.get()).expect("small"),
        edge.closed.map(Beats::to_f64),
        edge.opened.map(Beats::to_f64),
        edge.end,
    )
}

/// 半拍ごとの境の、すぐ手前の 1 フレームを、1 つのブロックにする切り方 (境を 1 フレーム早く起こしたら、分かる)。
const JUST_BEFORE: &[usize] = &[0];

fn play(steps: &[(usize, Step)], frames: usize, sizes: &[usize]) -> Vec<Seen> {
    let found = edges(steps, frames, sizes);
    assert_eq!(found, edges(steps, frames, JUST_BEFORE), "{sizes:?}");
    found.iter().map(seen).collect()
}

/// `steps` を、それぞれのフレームで通しながら鳴らして、出た印を集める。
fn edges(steps: &[(usize, Step)], frames: usize, sizes: &[usize]) -> Vec<RecordEdge> {
    let mut session = Session::default();
    let mut generation = Generation::FIRST;
    let mut engine = Engine::new(SR);
    let mut steps = steps.iter().peekable();
    let mut sizes = sizes.iter().cycle();
    let plan_of = |session: &Session, generation| {
        RenderPlan::new(generation, session.project(), session.runtime(), SR)
    };
    let mut plan = plan_of(&session, generation);
    let mut found = Vec::new();
    let mut done = 0;
    while done < frames {
        while let Some((_, step)) = steps.next_if(|(frame, _)| *frame <= done) {
            match step {
                Step::Do(command) => {
                    session.dispatch(command).expect("command");
                    plan = plan_of(&session, generation);
                }
                Step::Record { start, stop } => {
                    let transport = session.runtime().transport();
                    engine.record(RecordOrder {
                        document: generation,
                        starts: transport.starts(),
                        seeks: transport.seeks(),
                        stops: transport.stops(),
                        start: *start,
                        stop: *stop,
                        punch: PunchWindow::of(&session.project().transport)
                            .map(PunchWindow::range),
                    });
                }
                Step::Stop => engine.stop_recording(),
                Step::Open => {
                    session = Session::default();
                    generation = generation.next();
                    plan = plan_of(&session, generation);
                }
            }
        }
        let until = steps.peek().map_or(frames, |(frame, _)| *frame);
        let len = match *sizes.next().expect("a size") {
            0 => (BEAT / 2 - 1).saturating_sub(done % (BEAT / 2)).max(1),
            size => size,
        };
        let len = len.min(until - done);
        let mut out = vec![0.0; len * 2];
        assert_no_alloc(|| engine.render(&plan, &mut out));
        found.extend(engine.record_edges());
        done += len;
    }
    found
}

const START: Step = Step::Do(Command::TransportStart);
const STOP: Step = Step::Do(Command::TransportStop);

const fn record(start: Grid, stop: Grid) -> Step {
    Step::Record { start, stop }
}

fn looped(from: f64, to: f64) -> [(usize, Step); 2] {
    [
        (
            0,
            Step::Do(Command::LoopSet {
                start: at(from),
                end: at(to),
            }),
        ),
        (0, Step::Do(Command::LoopSetEnabled { enabled: true })),
    ]
}

fn punched(from: f64, to: f64) -> [(usize, Step); 2] {
    [
        (
            0,
            Step::Do(Command::PunchSet {
                start: at(from),
                end: at(to),
            }),
        ),
        (0, Step::Do(Command::PunchSetEnabled { enabled: true })),
    ]
}

#[test]
fn a_take_that_starts_with_the_song_begins_at_its_first_frame_and_ends_at_the_boundary() {
    let steps = [
        (1_000, START),
        (1_000, record(Grid::None, Grid::Bar)),
        (1_000 + BEAT, Step::Stop),
    ];
    let expected = [
        (1_000, None, Some(0.0), None),
        (1_000 + 4 * BEAT, Some(4.0), None, Some(TakeEnd::Asked)),
    ];
    for sizes in [&[512][..], &[1], &[4096, 3, 77]] {
        let frames = if sizes == [1] { 101_000 } else { 200_000 };
        assert_eq!(play(&steps, frames, sizes), expected, "{sizes:?}");
    }
}

#[test]
fn a_running_song_records_from_the_next_boundary_and_a_boundary_exactly_here_counts() {
    let next = [
        (0, START),
        (10, record(Grid::Quarter, Grid::None)),
        (BEAT + 100, Step::Stop),
    ];
    assert_eq!(
        play(&next, 3 * BEAT, &[480]),
        [
            (BEAT, None, Some(1.0), None),
            (
                BEAT + 100,
                Some(1.0 + 100.0 / 24_000.0),
                None,
                Some(TakeEnd::Asked)
            ),
        ]
    );
    let here = [(0, START), (2 * BEAT, record(Grid::Quarter, Grid::None))];
    assert_eq!(
        play(&here, 3 * BEAT, &[480]),
        [(2 * BEAT, None, Some(2.0), None)]
    );
}

#[test]
fn the_count_in_is_not_recorded() {
    let steps = [
        (0, Step::Do(Command::CountInSet { bars: 1 })),
        (0, START),
        (0, record(Grid::None, Grid::None)),
    ];
    assert_eq!(
        play(&steps, 5 * BEAT, &[512]),
        [(4 * BEAT, None, Some(0.0), None)]
    );
}

#[test]
fn a_punch_records_the_window_and_then_the_take_is_over() {
    let [set, enable] = punched(1.0, 2.5);
    let steps = [
        set,
        enable,
        (0, START),
        (0, record(Grid::None, Grid::Bar)),
        // 窓は、頼まれたときのもの。
        (
            BEAT + 10,
            Step::Do(Command::PunchSet {
                start: at(5.0),
                end: at(6.0),
            }),
        ),
    ];
    assert_eq!(
        play(&steps, 7 * BEAT, &[500, 41]),
        [
            (BEAT, None, Some(1.0), None),
            (5 * BEAT / 2, Some(2.5), None, Some(TakeEnd::PunchedOut)),
        ]
    );
}

#[test]
fn a_loop_turns_and_stopping_waits_for_its_head() {
    let [set, enable] = looped(1.0, 3.0);
    let steps = [
        set,
        enable,
        (0, START),
        (0, record(Grid::None, Grid::Bar)),
        (5 * BEAT + 5, Step::Stop),
    ];
    assert_eq!(
        play(&steps, 9 * BEAT, &[512]),
        [
            (0, None, Some(0.0), None),
            (3 * BEAT, Some(3.0), Some(1.0), None),
            (5 * BEAT, Some(3.0), Some(1.0), None),
            (7 * BEAT, Some(3.0), None, Some(TakeEnd::Asked)),
        ]
    );
}

/// 終わりまで録れた周と言えるのは、頭から録ったものだけ。ループの頭より前から入った周は、違う。
#[test]
fn only_a_turn_from_its_head_to_its_end_is_complete() {
    let [set, enable] = looped(1.0, 3.0);
    let steps = [set, enable, (0, START), (0, record(Grid::None, Grid::Bar))];
    let turns = |steps: &[(usize, Step)]| -> Vec<(Option<f64>, bool)> {
        let found = edges(steps, 6 * BEAT, &[512]);
        let turn = |edge: &RecordEdge| (edge.closed.map(Beats::to_f64), edge.complete);
        found.iter().map(turn).collect()
    };
    let three = Some(3.0);
    assert_eq!(
        turns(&steps),
        [(None, false), (three, false), (three, true)]
    );
    // ループの頭ちょうどから入った周は、全部。
    let [set, enable] = looped(1.0, 3.0);
    let head = [
        set,
        enable,
        (0, START),
        (BEAT, record(Grid::None, Grid::Bar)),
    ];
    assert_eq!(turns(&head), [(None, false), (three, true), (three, true)]);
}

/// 折り返しが拍の途中のフレームに来ても、次の周の頭は、ループの頭ちょうど。
#[test]
fn a_turn_starts_exactly_at_the_head_of_the_loop() {
    let [set, enable] = looped(0.3, 1.7);
    let tempo = (0, Step::Do(Command::TempoSet { bpm: 133.7 }));
    let steps = [
        tempo,
        set,
        enable,
        (0, START),
        (0, record(Grid::None, Grid::Bar)),
    ];
    let found = play(&steps, 6 * BEAT, &[512]);
    assert!(found.len() > 3);
    for (_, closed, opened, _) in &found[1..] {
        assert_eq!((*closed, *opened), (found[1].1, found[1].2));
    }
    assert_eq!(found[1].2, Some(beats(0.3).to_f64()));
    assert_eq!(found[1].1, Some(beats(1.7).to_f64()));
}

#[test]
fn stopping_inside_a_punch_does_not_wait_for_its_end() {
    let [set, enable] = punched(1.0, 7.0);
    let steps = [
        set,
        enable,
        (0, START),
        (0, record(Grid::None, Grid::Bar)),
        (2 * BEAT, Step::Stop),
    ];
    assert_eq!(
        play(&steps, 8 * BEAT, &[4_096]),
        [
            (BEAT, None, Some(1.0), None),
            (4 * BEAT, Some(4.0), None, Some(TakeEnd::Asked)),
        ]
    );
}

/// もっと先に起動が待っていても、録音の境でブロックを切る。
#[test]
fn a_launch_that_waits_later_does_not_hide_an_edge() {
    let [set, enable] = punched(1.1, 2.3);
    let mut steps: Vec<(usize, Step)> = [
        Command::TrackAdd {
            name: "A".to_owned(),
        },
        Command::SceneAdd {
            name: "S".to_owned(),
        },
        Command::ClipSet {
            track: 1.into(),
            scene: 1.into(),
            name: "C".to_owned(),
        },
    ]
    .map(|command| (0, Step::Do(command)))
    .to_vec();
    let launch = Command::ClipLaunch {
        track: 1.into(),
        scene: 1.into(),
    };
    steps.extend([
        set,
        enable,
        (0, START),
        (0, record(Grid::None, Grid::Bar)),
        (100, Step::Do(launch)),
    ]);
    assert_eq!(
        play(&steps, 5 * BEAT, &[4_096]),
        [
            (26_400, None, Some(beats(1.1).to_f64()), None),
            (
                55_200,
                Some(beats(2.3).to_f64()),
                None,
                Some(TakeEnd::PunchedOut)
            ),
        ]
    );
}

#[test]
fn a_boundary_that_the_loop_never_reaches_does_not_keep_a_take_waiting() {
    let [set, enable] = looped(1.0, 3.0);
    let steps = [
        set,
        enable,
        (0, START),
        (BEAT, record(Grid::Bars(4), Grid::Bar)),
    ];
    assert_eq!(
        play(&steps, 4 * BEAT, &[512]),
        [(3 * BEAT, None, Some(1.0), None)]
    );
}

#[test]
fn a_punch_inside_a_loop_records_every_pass_and_rests_between_them() {
    let [set, enable] = looped(0.0, 4.0);
    let [punch, punch_on] = punched(1.0, 2.0);
    let steps = [
        set,
        enable,
        punch,
        punch_on,
        (0, START),
        (0, record(Grid::None, Grid::Bar)),
        // 窓の外で頼まれたら、すぐ終わる。
        (7 * BEAT, Step::Stop),
    ];
    assert_eq!(
        play(&steps, 9 * BEAT, &[512]),
        [
            (BEAT, None, Some(1.0), None),
            (2 * BEAT, Some(2.0), None, None),
            (5 * BEAT, None, Some(1.0), None),
            (6 * BEAT, Some(2.0), None, None),
            (7 * BEAT, None, None, Some(TakeEnd::Asked)),
        ]
    );
}

#[test]
fn a_punch_across_the_end_of_a_loop_is_cut_at_the_turn() {
    let [set, enable] = looped(0.0, 4.0);
    let [punch, punch_on] = punched(3.0, 6.0);
    let steps = [
        set,
        enable,
        punch,
        punch_on,
        (0, START),
        (0, record(Grid::None, Grid::Bar)),
    ];
    assert_eq!(
        play(&steps, 8 * BEAT - 1, &[512]),
        [
            (3 * BEAT, None, Some(3.0), None),
            (4 * BEAT, Some(4.0), None, None),
            (7 * BEAT, None, Some(3.0), None),
        ]
    );
}

#[test]
fn stopping_moving_and_opening_end_the_take_on_their_frame() {
    let head = [(0, START), (0, record(Grid::None, Grid::Bar))];
    let seek = Step::Do(Command::TransportSeek { position: at(9.0) });
    for (step, end) in [
        (STOP, TakeEnd::TransportStopped),
        (seek, TakeEnd::Moved),
        (Step::Open, TakeEnd::DocumentReplaced),
    ] {
        let mut steps = head.to_vec();
        steps.push((BEAT, step));
        assert_eq!(
            play(&steps, 2 * BEAT, &[512]),
            [
                (0, None, Some(0.0), None),
                (BEAT, Some(1.0), None, Some(end)),
            ]
        );
    }
}

#[test]
fn a_stop_and_a_start_between_two_callbacks_still_end_the_take() {
    let steps = [
        (0, START),
        (0, record(Grid::None, Grid::Bar)),
        (BEAT, STOP),
        (BEAT, START),
    ];
    let end = Some(TakeEnd::TransportStopped);
    assert_eq!(
        play(&steps, 2 * BEAT, &[512])[1],
        (BEAT, Some(1.0), None, end)
    );
}

#[test]
fn a_take_that_never_began_ends_without_a_turn() {
    // 曲が止まったまま・カウントインの途中・境界を待っている途中で、やめる。
    let count_in = Step::Do(Command::CountInSet { bars: 2 });
    let waiting = record(Grid::Bar, Grid::Bar);
    for (steps, end) in [
        (
            vec![(0, waiting.clone()), (BEAT, Step::Stop)],
            TakeEnd::Asked,
        ),
        (
            vec![
                (0, count_in),
                (0, START),
                (0, waiting.clone()),
                (BEAT, Step::Stop),
            ],
            TakeEnd::Asked,
        ),
        (
            vec![(0, START), (10, waiting.clone()), (BEAT, Step::Stop)],
            TakeEnd::Asked,
        ),
        (
            vec![(0, START), (10, waiting), (BEAT, STOP)],
            TakeEnd::TransportStopped,
        ),
    ] {
        assert_eq!(
            play(&steps, 2 * BEAT, &[512]),
            [(BEAT, None, None, Some(end))]
        );
    }
}

/// 頼みが、それより前の計画と一緒に届いても、「止まった」とは取り違えない。始まりの計画が届くまで待つ。
#[test]
fn an_order_waits_for_the_plan_it_was_made_with() {
    let mut session = Session::default();
    // 前の計画でも、曲は動いている: 動いているだけで録り始めたら、違う再生を録ることになる。
    session.dispatch(&Command::TransportStart).expect("start");
    let old = RenderPlan::new(Generation::FIRST, session.project(), session.runtime(), SR);
    session.dispatch(&Command::TransportStop).expect("stop");
    session.dispatch(&Command::TransportStart).expect("start");
    let new = RenderPlan::new(Generation::FIRST, session.project(), session.runtime(), SR);
    let transport = session.runtime().transport();
    let mut engine = Engine::new(SR);
    engine.record(RecordOrder {
        document: Generation::FIRST,
        starts: transport.starts(),
        seeks: transport.seeks(),
        stops: transport.stops(),
        start: Grid::None,
        stop: Grid::None,
        punch: None,
    });
    let mut out = vec![0.0; 200];
    engine.render(&old, &mut out);
    assert_eq!(engine.record_edges().count(), 0);
    assert!(engine.is_recording());
    engine.render(&new, &mut out);
    assert_eq!(
        engine
            .record_edges()
            .map(|edge| seen(&edge))
            .collect::<Vec<_>>(),
        [(100, None, Some(100.0 / 24_000.0), None)]
    );
}

#[test]
fn an_edge_carries_the_latency_of_the_devices() {
    let limiter = [
        Command::TrackAdd {
            name: "A".to_owned(),
        },
        Command::DeviceInsert {
            track: 1.into(),
            position: 2,
            kind: aoto_core::DeviceKind::Limiter,
            chain: None,
        },
    ];
    let mut session = Session::default();
    for command in &limiter {
        session.dispatch(command).expect("command");
    }
    let plan = RenderPlan::new(Generation::FIRST, session.project(), session.runtime(), SR);
    assert!(plan.latency_frames() > 0);
    let mut steps: Vec<(usize, Step)> = limiter.into_iter().map(|c| (0, Step::Do(c))).collect();
    steps.extend([(0, START), (0, record(Grid::None, Grid::None))]);
    assert_eq!(edges(&steps, 100, &[100])[0].latency, plan.latency_frames());
}

/// 窓とテンポとブロックの切り方がどうでも、録るのは、`PunchWindow::contains_frame` が真のフレームちょうど。
fn window() -> impl Strategy<Value = (u32, u32, u16)> {
    (0u32..4_000, 250u32..4_000, 60u16..400)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn the_recorded_frames_are_the_frames_of_the_window(
        (from, length, bpm) in window(),
        sizes in proptest::collection::vec(1usize..3_000, 1..6),
    ) {
        let (from, to) = (f64::from(from) / 1_000.0, f64::from(from + length) / 1_000.0);
        let bpm = f64::from(bpm) + 0.37;
        let [set, enable] = punched(from, to);
        let steps = [
            (0, Step::Do(Command::TempoSet { bpm })),
            set,
            enable,
            (0, START),
            (0, record(Grid::Bar, Grid::Bar)),
        ];
        let clock = TempoClock::constant(
            Bpm::new(bpm).expect("bpm"),
            SampleRate::new(SR).expect("rate"),
        );
        let range = BeatRange::new(beats(from), beats(to)).expect("range");
        let (first, last) = (clock.frame_at(range.start()), clock.frame_at(range.end()));
        let frames = usize::try_from(last.get()).expect("small") + 10;
        let found = edges(&steps, frames, &sizes);
        prop_assert_eq!(found.len(), 2);
        prop_assert_eq!((found[0].frame, found[1].frame), (first, last));
        let mut session = Session::default();
        for (_, step) in &steps {
            if let Step::Do(command) = step {
                session.dispatch(command).expect("command");
            }
        }
        let punch = PunchWindow::of(&session.project().transport).expect("punch");
        for frame in [first.get(), last.get()] {
            for near in frame.saturating_sub(2)..frame + 2 {
                let near = SampleFrame::new(near);
                let inside = first <= near && near < last;
                prop_assert_eq!(punch.contains_frame(&clock, near), inside);
            }
        }
    }

    /// 印は、ブロックの切り方で変わらない。
    #[test]
    fn the_edges_do_not_depend_on_how_the_blocks_are_cut(
        loop_to in 250u32..3_000,
        ask in 0usize..60_000,
        stop in 0usize..120_000,
        sizes in proptest::collection::vec(1usize..4_096, 1..6),
    ) {
        let [set, enable] = looped(0.0, f64::from(loop_to) / 1_000.0);
        let mut steps = vec![
            set,
            enable,
            (0, START),
            (ask, record(Grid::Quarter, Grid::Quarter)),
            (ask + stop, Step::Stop),
        ];
        steps.sort_by_key(|(frame, _)| *frame);
        prop_assert_eq!(play(&steps, 240_000, &sizes), play(&steps, 240_000, &[97]));
    }
}

/// 録音は、出る音を変えない。
#[test]
fn recording_does_not_change_the_sound() {
    let mut session = Session::demo();
    for command in [
        Command::LoopSet {
            start: at(0.0),
            end: at(1.7),
        },
        Command::LoopSetEnabled { enabled: true },
        Command::SceneLaunch { scene: 3.into() },
    ] {
        session.dispatch(&command).expect("command");
    }
    let transport = *session.runtime().transport();
    let sound = |order: Option<RecordOrder>| {
        let plan = RenderPlan::new(Generation::FIRST, session.project(), session.runtime(), SR);
        let mut engine = Engine::new(SR);
        if let Some(order) = order {
            engine.record(order);
        }
        let mut out = vec![0.0f32; SR as usize * 4];
        for block in out.chunks_mut(1_000) {
            engine.render(&plan, block);
        }
        out
    };
    let order = RecordOrder {
        document: Generation::FIRST,
        starts: transport.starts(),
        seeks: transport.seeks(),
        stops: transport.stops(),
        start: Grid::Quarter,
        stop: Grid::Bar,
        punch: Some(BeatRange::new(beats(0.3), beats(1.1)).expect("range")),
    };
    let plain = sound(None);
    assert!(plain.iter().any(|sample| *sample != 0.0));
    let recorded = sound(Some(order));
    let differs = plain.iter().zip(&recorded).position(|(a, b)| a != b);
    assert_eq!(differs, None);
}

/// もう窓に入れない録音は、待ち続けずに終わる。
#[test]
fn a_punch_that_can_never_come_again_ends_the_take() {
    let nothing = |frame| vec![(frame, None, None, Some(TakeEnd::PunchedOut))];
    // 窓のあとの、窓に届かないループ。
    let [set, enable] = looped(2.0, 4.0);
    let [punch, on] = punched(0.0, 1.0);
    let steps = [
        set,
        enable,
        punch,
        on,
        (0, START),
        (0, record(Grid::None, Grid::Bar)),
    ];
    assert_eq!(
        play(&steps, 7 * BEAT, &[512]),
        [
            (0, None, Some(0.0), None),
            (BEAT, Some(1.0), None, Some(TakeEnd::PunchedOut)),
        ]
    );
    // 窓を過ぎてから頼んだ。
    let [punch, on] = punched(0.0, 1.0);
    let late = [
        punch,
        on,
        (0, START),
        (2 * BEAT, record(Grid::None, Grid::Bar)),
    ];
    assert_eq!(play(&late, 4 * BEAT, &[512]), nothing(2 * BEAT));
    // ループの終わりちょうどから始まる窓には、入れない。頭に掛かる窓には、入れる。
    let [set, enable] = looped(1.0, 3.0);
    let [punch, on] = punched(3.0, 4.0);
    let beyond = [
        set,
        enable,
        punch,
        on,
        (0, START),
        (0, record(Grid::None, Grid::Bar)),
    ];
    assert_eq!(play(&beyond, 2 * BEAT, &[512]), nothing(0));
    let [set, enable] = looped(1.0, 3.0);
    let [punch, on] = punched(0.5, 1.5);
    let mut across = vec![set, enable, punch, on, (0, START)];
    across.push((0, record(Grid::None, Grid::Bar)));
    assert_eq!(
        play(&across, 3 * BEAT + 100, &[512])[2..],
        [(3 * BEAT, None, Some(1.0), None)]
    );
}

/// 位置を動かしてから頼んだら、動かす前の計画が鳴っているあいだは始めない。
#[test]
fn an_order_made_after_a_seek_never_starts_from_the_old_place() {
    let mut session = Session::default();
    session.dispatch(&Command::TransportStart).expect("start");
    let old = RenderPlan::new(Generation::FIRST, session.project(), session.runtime(), SR);
    let mut engine = Engine::new(SR);
    let mut out = vec![0.0; 200];
    engine.render(&old, &mut out);
    let seek = Command::TransportSeek { position: at(9.0) };
    session.dispatch(&seek).expect("seek");
    let new = RenderPlan::new(Generation::FIRST, session.project(), session.runtime(), SR);
    let transport = session.runtime().transport();
    engine.record(RecordOrder {
        document: Generation::FIRST,
        starts: transport.starts(),
        seeks: transport.seeks(),
        stops: transport.stops(),
        start: Grid::None,
        stop: Grid::None,
        punch: None,
    });
    engine.render(&old, &mut out);
    assert_eq!(engine.record_edges().count(), 0);
    engine.render(&new, &mut out);
    let found: Vec<Seen> = engine.record_edges().map(|edge| seen(&edge)).collect();
    assert_eq!(found, [(200, None, Some(9.0), None)]);
}

/// 印の置き場が足りないほど長いブロックでも、黙って落とさない: 入りきるところで、そう言って終わる。
#[test]
fn too_many_edges_in_one_block_end_the_take_and_say_so() {
    let [set, enable] = looped(0.0, 0.25);
    let steps = [set, enable, (0, START), (0, record(Grid::None, Grid::Bar))];
    let whole = edges(&steps, 780_000, &[512]);
    assert_eq!(whole.len(), 130);
    let crowded = edges(&steps, 780_000, &[780_000]);
    assert_eq!(crowded.len(), 128);
    assert_eq!(crowded[..127], whole[..127]);
    let last = crowded[127];
    assert_eq!(
        (last.frame, last.closed),
        (whole[127].frame, whole[127].closed)
    );
    assert_eq!((last.opened, last.end), (None, Some(TakeEnd::Crowded)));
}

/// 位置を動かすのと同時に曲の遅れが変わっても、終わりの印は、録っていたときの遅れを言う。
#[test]
fn a_take_is_closed_with_the_latency_it_was_opened_with() {
    let track = Command::TrackAdd {
        name: "A".to_owned(),
    };
    let limiter = Command::DeviceInsert {
        track: 1.into(),
        position: 2,
        kind: aoto_core::DeviceKind::Limiter,
        chain: None,
    };
    let mut session = Session::default();
    let plan = |session: &Session| {
        RenderPlan::new(Generation::FIRST, session.project(), session.runtime(), SR)
    };
    for command in [track, limiter, Command::TransportStart] {
        session.dispatch(&command).expect("command");
    }
    let old = plan(&session);
    let transport = session.runtime().transport();
    let mut engine = Engine::new(SR);
    engine.record(RecordOrder {
        document: Generation::FIRST,
        starts: transport.starts(),
        seeks: transport.seeks(),
        stops: transport.stops(),
        start: Grid::None,
        stop: Grid::None,
        punch: None,
    });
    engine.render(&old, &mut [0.0; 128]);
    session.dispatch(&Command::Undo).expect("undo");
    let seek = Command::TransportSeek { position: at(9.0) };
    session.dispatch(&seek).expect("seek");
    let new = plan(&session);
    assert!(old.latency_frames() > 0 && new.latency_frames() == 0);
    engine.render(&new, &mut [0.0; 128]);
    let found: Vec<RecordEdge> = engine.record_edges().collect();
    assert_eq!(found.len(), 1);
    assert_eq!(
        (found[0].frame.get(), found[0].end),
        (64, Some(TakeEnd::Moved))
    );
    assert_eq!(found[0].latency, old.latency_frames());
}

/// 別の文書を開いてすぐ頼んだら、前の文書が鳴っているあいだは始めない。
#[test]
fn an_order_for_a_new_document_never_records_the_old_one() {
    let mut session = Session::default();
    session.dispatch(&Command::TransportStart).expect("start");
    let old = RenderPlan::new(Generation::FIRST, session.project(), session.runtime(), SR);
    let next = Generation::FIRST.next();
    let new = RenderPlan::new(next, session.project(), session.runtime(), SR);
    let transport = session.runtime().transport();
    let mut engine = Engine::new(SR);
    engine.render(&old, &mut [0.0; 200]);
    engine.record(RecordOrder {
        document: next,
        starts: transport.starts(),
        seeks: transport.seeks(),
        stops: transport.stops(),
        start: Grid::None,
        stop: Grid::None,
        punch: None,
    });
    engine.render(&old, &mut [0.0; 200]);
    assert_eq!(engine.record_edges().count(), 0);
    engine.render(&new, &mut [0.0; 200]);
    let found: Vec<Seen> = engine.record_edges().map(|edge| seen(&edge)).collect();
    assert_eq!(found, [(200, None, Some(0.0), None)]);
}

/// 止めてから頼んだら、止める前の計画が鳴っているあいだは始めない。
#[test]
fn an_order_made_after_a_stop_waits_for_the_next_start() {
    let mut session = Session::default();
    session.dispatch(&Command::TransportStart).expect("start");
    let old = RenderPlan::new(Generation::FIRST, session.project(), session.runtime(), SR);
    session.dispatch(&Command::TransportStop).expect("stop");
    let transport = session.runtime().transport();
    let mut engine = Engine::new(SR);
    engine.record(RecordOrder {
        document: Generation::FIRST,
        starts: transport.starts(),
        seeks: transport.seeks(),
        stops: transport.stops(),
        start: Grid::None,
        stop: Grid::None,
        punch: None,
    });
    engine.render(&old, &mut [0.0; 200]);
    assert_eq!(engine.record_edges().count(), 0);
    session.dispatch(&Command::TransportStart).expect("start");
    let new = RenderPlan::new(Generation::FIRST, session.project(), session.runtime(), SR);
    engine.render(&new, &mut [0.0; 200]);
    let found: Vec<Seen> = engine.record_edges().map(|edge| seen(&edge)).collect();
    assert_eq!(found, [(100, None, Some(100.0 / 24_000.0), None)]);
}

/// 始まるのを待っているあいだに位置を動かしたら、動かした先で始まる。
#[test]
fn a_seek_while_waiting_moves_the_start() {
    let seek = Step::Do(Command::TransportSeek { position: at(7.0) });
    let steps = [(0, START), (10, record(Grid::Bar, Grid::Bar)), (BEAT, seek)];
    assert_eq!(
        play(&steps, 4 * BEAT, &[512]),
        [(2 * BEAT, None, Some(8.0), None)]
    );
}

/// ループの頭でちょうど終わる窓には、戻っても入れない。
#[test]
fn a_punch_that_ends_where_the_loop_starts_is_recorded_once() {
    let [set, enable] = looped(1.0, 3.0);
    let [punch, on] = punched(0.0, 1.0);
    let steps = [
        set,
        enable,
        punch,
        on,
        (0, START),
        (0, record(Grid::None, Grid::Bar)),
    ];
    assert_eq!(
        play(&steps, 4 * BEAT, &[512])[1..],
        [(BEAT, Some(1.0), None, Some(TakeEnd::PunchedOut))]
    );
}

/// 書く側が先に終わったら、頼みを忘れる。印は出さず、曲はそのまま鳴り、次の頼みは初めから数える。
#[test]
fn a_cancelled_order_leaves_no_edge_and_the_next_one_starts_afresh() {
    let mut session = Session::default();
    session.dispatch(&Command::TransportStart).expect("start");
    let plan = RenderPlan::new(Generation::FIRST, session.project(), session.runtime(), SR);
    let transport = session.runtime().transport();
    let order = RecordOrder {
        document: Generation::FIRST,
        starts: transport.starts(),
        seeks: transport.seeks(),
        stops: transport.stops(),
        start: Grid::None,
        stop: Grid::Bar,
        punch: None,
    };
    let mut engine = Engine::new(SR);
    let mut out = vec![0.0; 200];
    engine.record(order);
    engine.render(&plan, &mut out);
    assert_eq!(engine.record_edges().count(), 1);
    engine.stop_recording();
    engine.cancel_recording();
    assert!(!engine.is_recording());
    for _ in 0..1_000 {
        engine.render(&plan, &mut out);
        assert_eq!(engine.record_edges().count(), 0);
    }
    engine.record(order);
    engine.render(&plan, &mut out);
    let edges: Vec<_> = engine.record_edges().collect();
    assert_eq!(edges.len(), 1);
    assert!(edges[0].opened.is_some() && edges[0].closed.is_none());
    // 前に頼んだ「終える」は、残っていない。
    for _ in 0..1_000 {
        engine.render(&plan, &mut out);
        assert_eq!(engine.record_edges().count(), 0);
    }
}
