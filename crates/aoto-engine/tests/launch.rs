//! 起動の契約 (`aoto_engine::launch`): 境界のフレームちょうどで始まり、クリップの頭から鳴り、自分の時計で回る。
//!
//! 期待する音は、「境界のフレームで、待たない起動が届いた」エンジンの音。どちらも 1 ビットも違わないことを見る。
//! 240 BPM・48 kHz なので、1 拍は 12,000 フレームちょうど。

#![cfg(test)]

use aoto_core::{
    Beats, Command, Generation, LaunchMode, LaunchQuantize, SampleFrame, Session, SongPosition,
    TrackId, MAX_PENDING_LAUNCHES, MAX_TRACKS,
};
use aoto_engine::launch::{Lane, Launches, Mark, LAUNCH_WORDS};
use aoto_engine::plan::RenderPlan;
use aoto_engine::Engine;
use proptest::prelude::*;

const SR: u32 = 48_000;
const BEAT: usize = 12_000;

fn run(s: &mut Session, commands: &[Command]) {
    for command in commands {
        s.dispatch(command)
            .unwrap_or_else(|error| panic!("{command:?}: {error}"));
    }
}

fn with(s: &Session, commands: &[Command]) -> Session {
    let mut s = s.clone();
    run(&mut s, commands);
    s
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

fn stop_now(track: usize) -> Command {
    Command::TrackStopNow {
        track: track.into(),
    }
}

fn quantize(quantize: LaunchQuantize) -> Command {
    Command::LaunchSetQuantize { quantize }
}

fn seek(beats: f64) -> Command {
    Command::TransportSeek {
        position: SongPosition::Beats(beats),
    }
}

fn looped(start: f64, end: f64) -> [Command; 2] {
    [
        Command::LoopSet {
            start: SongPosition::Beats(start),
            end: SongPosition::Beats(end),
        },
        Command::LoopSetEnabled { enabled: true },
    ]
}

/// `tracks` 本のトラックに、クリップが 2 つずつ (シーン 1 は 1 拍、シーン 2 は 0.75 拍)。4 分音符にそろえる。曲は止まっている。
fn grid(tracks: usize) -> Session {
    let mut s = Session::default();
    run(
        &mut s,
        &[
            Command::TempoSet { bpm: 240.0 },
            quantize(LaunchQuantize::Quarter),
            Command::SceneAdd {
                name: "A".to_owned(),
            },
            Command::SceneAdd {
                name: "B".to_owned(),
            },
        ],
    );
    for track in 1..=tracks {
        run(
            &mut s,
            &[Command::TrackAdd {
                name: format!("T{track}"),
            }],
        );
        for (scene, beats, notes) in [
            (1usize, 1.0, [(0.0, 0.2, 45), (0.5, 0.3, 57)]),
            (2, 0.75, [(0.0, 0.1, 64), (0.25, 0.5, 52)]),
        ] {
            run(
                &mut s,
                &[
                    Command::ClipSet {
                        track: track.into(),
                        scene: scene.into(),
                        name: "clip".to_owned(),
                    },
                    Command::ClipSetLength {
                        track: track.into(),
                        scene: scene.into(),
                        beats,
                    },
                ],
            );
            for (start, length, pitch) in notes {
                run(
                    &mut s,
                    &[Command::NoteAdd {
                        track: track.into(),
                        scene: scene.into(),
                        pitch,
                        start,
                        length,
                        velocity: 100,
                    }],
                );
            }
        }
    }
    s
}

fn plan(s: &Session) -> RenderPlan {
    RenderPlan::new(Generation::FIRST, s.project(), s.runtime(), SR)
}

fn render(engine: &mut Engine, s: &Session, frames: usize) -> Vec<u32> {
    render_plan(engine, &plan(s), frames)
}

fn render_plan(engine: &mut Engine, plan: &RenderPlan, frames: usize) -> Vec<u32> {
    let mut out = vec![0.0f32; frames * 2];
    engine.render(plan, &mut out);
    out.iter().map(|x| x.to_bits()).collect()
}

/// `(届くフレーム, セッション)` の台本を、`cut` フレームごとに切って `frames` フレームぶん鳴らす。
fn play(script: &[(usize, &Session)], frames: usize, cut: usize) -> (Vec<u32>, Engine) {
    let mut engine = Engine::new(SR);
    let mut out = Vec::new();
    for (index, (at, s)) in script.iter().enumerate() {
        let end = script.get(index + 1).map_or(frames, |(next, _)| *next);
        let plan = plan(s);
        let mut at = *at;
        while at < end {
            let next = ((at / cut + 1) * cut).min(end);
            out.extend(render_plan(&mut engine, &plan, next - at));
            at = next;
        }
    }
    (out, engine)
}

fn lane(engine: &Engine, s: &Session, track: usize) -> Lane {
    let id: TrackId = s.project().tracks[track - 1].id;
    let launches = engine.launches();
    let found = launches.lanes.iter().flatten().find(|l| l.track == id);
    found.map_or_else(Lane::default, |found| found.lane)
}

fn beats(value: f64) -> Beats {
    Beats::from_f64(value).expect("beats")
}

/// 境界の 1 フレーム前、ちょうど、1 フレーム後の依頼。前とちょうどはその境界で、後は次の境界で始まる。
/// ブロックの境ちょうどの境界も、途中の境界も、どう切っても同じ。
#[test]
fn a_launch_starts_on_the_first_boundary_at_or_after_the_request_for_every_partition() {
    let rolling = with(&grid(1), &[Command::TransportStart]);
    let queued = with(&rolling, &[launch(1, 2)]);
    let now = with(&rolling, &[quantize(LaunchQuantize::None), launch(1, 2)]);
    for (asked, boundary) in [
        (BEAT - 1, BEAT),
        (BEAT, BEAT),
        (BEAT + 1, 2 * BEAT),
        (5, BEAT),
    ] {
        let total = 3 * BEAT;
        let (expected, reference) = play(&[(0, &rolling), (boundary, &now)], total, total);
        assert!(expected[..boundary * 2].iter().all(|x| *x == 0));
        assert!(expected[boundary * 2..].iter().any(|x| *x != 0));
        for cut in [total, BEAT, 512, 480, 77, 1] {
            let (heard, engine) = play(&[(0, &rolling), (asked, &queued)], total, cut);
            assert!(heard == expected, "依頼 {asked}、{cut} フレームずつ");
            let active = lane(&engine, &queued, 1).active.expect("active");
            assert_eq!(active.beat.to_f64(), (boundary / BEAT) as f64);
            assert_eq!(engine.census(), reference.census());
        }
    }
}

/// 同じクリップの起動し直しは、境界で頭から。古い発音は余韻で消え、新しい発音は、古い消音では止まらない。
/// toggle のクリップは、境界で止まる。
#[test]
fn relaunching_the_same_clip_restarts_it_and_a_toggle_clip_stops_on_the_boundary() {
    // 1 拍半のクリップに、クリップいっぱいのノート。起動し直すと、古い回の消音 (1.5 拍) は、新しい回の途中に来る。
    let mut base = grid(1);
    run(
        &mut base,
        &[
            Command::ClipSetLength {
                track: 1.into(),
                scene: 1.into(),
                beats: 1.5,
            },
            Command::NotesClear {
                track: 1.into(),
                scene: 1.into(),
            },
            Command::NoteAdd {
                track: 1.into(),
                scene: 1.into(),
                pitch: 45,
                start: 0.0,
                length: 1.5,
                velocity: 100,
            },
            launch(1, 1),
        ],
    );
    let again = with(&base, &[launch(1, 1)]);
    let (_, mut engine) = play(&[(0, &base), (100, &again)], BEAT, 512);
    assert_eq!(engine.census().started, 1);
    render(&mut engine, &again, 1);
    let census = engine.census();
    assert_eq!((census.started, census.released), (2, 1));
    // 古い回の消音の拍 (1.5) を過ぎても、新しい回の発音は押さえたまま。離すのは、自分の消音 (2.5 拍) で。
    render(&mut engine, &again, BEAT);
    assert_eq!(engine.census().released, 1);
    assert_eq!(engine.held().count(), 1);
    render(&mut engine, &again, BEAT / 2);
    assert_eq!(engine.census().released, 2);

    let toggle = with(
        &base,
        &[Command::ClipSetLaunchMode {
            track: 1.into(),
            scene: 1.into(),
            mode: LaunchMode::Toggle,
        }],
    );
    let off = with(&toggle, &[launch(1, 1)]);
    let now = with(&toggle, &[stop_now(1)]);
    let total = 2 * BEAT;
    let (heard, engine) = play(&[(0, &toggle), (100, &off)], total, 512);
    let (expected, _) = play(&[(0, &toggle), (BEAT, &now)], total, 512);
    assert_eq!(heard, expected);
    assert_eq!(lane(&engine, &off, 1), Lane::default());
}

/// 長さの違うクリップを一緒に起動して 1 万周しても、発音の数は周の数ちょうどで、押さえているノートは、曲の拍を長さで割った
/// 余りの場所のもの。1 周の長さはどちらも、整数のフレームにも、1 フレームの tick 数の倍数にもならない。
#[test]
fn clips_of_different_lengths_stay_in_phase_after_ten_thousand_loops() {
    const LOOPS: u64 = 10_000;
    let lengths = [0.1, 0.073];
    let mut s = grid(2);
    run(&mut s, &[Command::TempoSet { bpm: 991.0 }]);
    for (track, length) in [(1usize, lengths[0]), (2, lengths[1])] {
        run(
            &mut s,
            &[
                Command::ClipSetLength {
                    track: track.into(),
                    scene: 1.into(),
                    beats: length,
                },
                Command::NotesClear {
                    track: track.into(),
                    scene: 1.into(),
                },
                Command::NoteAdd {
                    track: track.into(),
                    scene: 1.into(),
                    pitch: 60,
                    start: length / 4.0,
                    length: length / 2.0,
                    velocity: 100,
                },
            ],
        );
    }
    run(
        &mut s,
        &[Command::TransportStart, launch(1, 1), launch(2, 1)],
    );
    let plan = plan(&s);
    let mut engine = Engine::new(SR);
    let mut out = vec![0.0f32; 1_024];
    let mut checked = 0;
    loop {
        engine.render(&plan, &mut out);
        let ticks = engine.beat_position().expect("position").beats().ticks();
        let mut started = 0;
        let mut expected = Vec::new();
        for (track, length) in s.project().tracks.iter().zip(lengths) {
            let whole = beats(length).ticks();
            let on = beats(length / 4.0).ticks();
            let off = on + beats(length / 2.0).ticks();
            let (turn, within) = (ticks / whole, ticks % whole);
            started += turn + u64::from(within > on);
            if on < within && within <= off {
                expected.push(track.id);
            }
        }
        let held: Vec<TrackId> = engine.held().map(|(track, _, _)| track).collect();
        assert_eq!(held, expected, "{ticks}");
        assert_eq!(engine.census().started, started, "{ticks}");
        checked += usize::from(expected.len() == 1);
        if ticks > beats(lengths[0]).ticks() * LOOPS {
            break;
        }
    }
    assert!(
        checked > 1_000,
        "2 つのクリップが、別々の場所を鳴らしている"
    );
}

/// 同じブロックのあいだの起動と停止は、あとのほうが勝つ。
#[test]
fn a_launch_and_a_stop_between_two_blocks_resolve_to_the_later_one() {
    let rolling = with(&grid(1), &[launch(1, 1)]);
    for (orders, playing) in [
        (vec![launch(1, 2), stop(1)], None),
        (vec![stop(1), launch(1, 2)], Some(1.0)),
        (vec![launch(1, 2), stop_now(1)], None),
        (vec![stop_now(1), launch(1, 2)], Some(1.0)),
    ] {
        let last = with(&rolling, &orders);
        let (_, engine) = play(&[(0, &rolling), (100, &last)], BEAT + 1, 256);
        let active = lane(&engine, &last, 1).active;
        assert_eq!(active.map(|mark| mark.beat.to_f64()), playing, "{orders:?}");
        assert_eq!(lane(&engine, &last, 1).queued, None);
    }
}

/// 待っているあいだにテンポを変えても、始まる拍は同じ (フレームが変わる)。拍子を変えると、新しい小節の頭になる。
#[test]
fn a_tempo_change_moves_the_frame_and_a_signature_change_moves_the_beat() {
    let rolling = with(
        &grid(1),
        &[quantize(LaunchQuantize::Bar), Command::TransportStart],
    );
    let queued = with(&rolling, &[launch(1, 1)]);
    let slow = with(&queued, &[Command::TempoSet { bpm: 120.0 }]);
    // 1 拍めまで 240、そこから 120 BPM: 4 拍めは、12,000 + 3 × 24,000 フレーム。
    let start = BEAT + 3 * 2 * BEAT;
    let script = [(0, &rolling), (100, &queued), (BEAT, &slow)];
    let (out, engine) = play(&script, start, 512);
    assert!(out.iter().all(|x| *x == 0));
    assert_eq!(
        lane(&engine, &slow, 1).queued.map(|mark| mark.beat),
        Some(beats(4.0))
    );
    let (_, engine) = play(&script, start + 1, 512);
    assert_eq!(
        lane(&engine, &slow, 1).active.map(|mark| mark.beat),
        Some(beats(4.0))
    );

    let waltz = with(
        &queued,
        &[Command::TimeSignatureSet {
            numerator: 3,
            denominator: 4,
        }],
    );
    let (_, engine) = play(
        &[(0, &rolling), (100, &queued), (BEAT, &waltz)],
        3 * BEAT + 1,
        512,
    );
    assert_eq!(
        lane(&engine, &waltz, 1).active.map(|mark| mark.beat),
        Some(beats(3.0))
    );
}

/// 頭出し: 待っている起動は、移った先の次の境界で始まる。鳴っているクリップは、曲の頭から回っていたものとして鳴る。
#[test]
fn a_seek_moves_a_queued_launch_to_the_next_boundary_there_and_realigns_a_running_clip() {
    let playing = with(&grid(1), &[Command::TransportStart, launch(1, 2)]);
    let (_, engine) = play(&[(0, &playing)], 10, 10);
    assert!(lane(&engine, &playing, 1).active.is_some());
    let moved = with(&playing, &[launch(1, 1), seek(6.5)]);
    let mut engine = Engine::new(SR);
    render(&mut engine, &playing, 100);
    render(&mut engine, &moved, 0);
    let there = lane(&engine, &moved, 1);
    assert_eq!(there.active.map(|mark| mark.beat), Some(Beats::ZERO));
    assert_eq!(there.queued.map(|mark| mark.beat), Some(beats(7.0)));
    render(&mut engine, &moved, BEAT / 2);
    assert!(lane(&engine, &moved, 1).queued.is_some());
    render(&mut engine, &moved, 1);
    let there = lane(&engine, &moved, 1);
    assert_eq!(there.active.map(|mark| mark.beat), Some(beats(7.0)));
    assert_eq!(there.queued, None);
}

/// ループ: 境界がループの中にあれば、そこで。外にあれば、折り返したフレームで始まる (待ち続けない)。
#[test]
fn a_queued_launch_in_a_loop_starts_on_the_boundary_or_on_the_wrap() {
    let rolling = with(
        &grid(1),
        &[&looped(0.5, 2.25)[..], &[Command::TransportStart]].concat(),
    );
    let inside = with(&rolling, &[launch(1, 1)]);
    let (_, engine) = play(&[(0, &rolling), (100, &inside)], BEAT + 1, 300);
    assert_eq!(
        lane(&engine, &inside, 1).active.map(|mark| mark.beat),
        Some(beats(1.0))
    );
    let wrap = BEAT * 9 / 4;
    let outside = with(&rolling, &[quantize(LaunchQuantize::Bar), launch(1, 1)]);
    for cut in [1usize, 300, wrap, 2 * wrap] {
        let (_, engine) = play(&[(0, &rolling), (100, &outside)], wrap, cut);
        assert!(lane(&engine, &outside, 1).queued.is_some());
        let (heard, engine) = play(&[(0, &rolling), (100, &outside)], wrap + 500, cut);
        assert_eq!(
            lane(&engine, &outside, 1).active.map(|mark| mark.beat),
            Some(beats(0.5))
        );
        assert!(heard[wrap * 2..].iter().any(|x| *x != 0));
        assert_eq!(engine.census().started, 1);
    }
}

/// 止めても、待っている起動は残り、始め直すと同じ境界で始まる。止まっているあいだの起動は、待たずに曲を始める。
#[test]
fn stopping_the_transport_keeps_a_queued_launch_waiting() {
    let rolling = with(&grid(1), &[Command::TransportStart]);
    let queued = with(&rolling, &[launch(1, 1)]);
    let stopped = with(&queued, &[Command::TransportStop]);
    let again = with(&stopped, &[Command::TransportStart]);
    let half = BEAT / 2;
    let script = [
        (0, &rolling),
        (100, &queued),
        (half, &stopped),
        (3 * BEAT, &again),
    ];
    let (out, engine) = play(&script, 3 * BEAT + half, 512);
    assert!(out.iter().all(|x| *x == 0));
    assert!(lane(&engine, &again, 1).queued.is_some());
    let (_, engine) = play(&script, 3 * BEAT + half + 1, 512);
    assert_eq!(
        lane(&engine, &again, 1).active.map(|mark| mark.beat),
        Some(beats(1.0))
    );

    let fresh = with(&grid(1), &[seek(0.25), launch(1, 1)]);
    let (_, engine) = play(&[(0, &fresh)], 1, 1);
    assert!(engine.is_rolling());
    assert_eq!(
        lane(&engine, &fresh, 1).active.map(|mark| mark.beat),
        Some(beats(0.25)),
        "曲の途中から起動しても、クリップは頭から"
    );
}

/// カウントインのあいだ、起動は待つ。曲が動き出したフレームが境界なら、そこで始まる。
#[test]
fn a_launch_waits_through_the_count_in() {
    let counting = with(
        &grid(1),
        &[Command::CountInSet { bars: 1 }, Command::TransportStart],
    );
    let queued = with(&counting, &[launch(1, 1)]);
    let bar = 4 * BEAT;
    let script = [(0, &counting), (100, &queued)];
    let (_, engine) = play(&script, bar, 512);
    assert!(engine.is_counting_in() && lane(&engine, &queued, 1).queued.is_some());
    let (_, engine) = play(&script, bar + 1, 512);
    assert_eq!(
        lane(&engine, &queued, 1).active.map(|mark| mark.beat),
        Some(Beats::ZERO)
    );
}

/// 遅れて届いた計画: 鳴らせないあいだに境界を過ぎた起動は、受け取り直したところの、次の境界で始まる。
/// すでに鳴っていたクリップは、鳴っている途中のノートから鳴る。
#[test]
fn a_late_plan_waits_for_the_next_boundary_and_chases_only_what_was_already_running() {
    let playing = with(&grid(2), &[launch(1, 1)]);
    let queued = with(&playing, &[launch(2, 1)]);
    let mut engine = Engine::new(SR);
    render(&mut engine, &playing, 100);
    render(&mut engine, &queued, 100);
    let foreign = RenderPlan::new(
        Generation::FIRST,
        queued.project(),
        queued.runtime(),
        44_100,
    );
    // 1.55 拍めまで、鳴らせない。
    render_plan(&mut engine, &foreign, BEAT * 31 / 20 - 200);
    assert_eq!(engine.held().count(), 0);
    render(&mut engine, &queued, 1);
    assert_eq!(engine.held().count(), 1, "トラック 1 の、途中のノート");
    assert_eq!(
        lane(&engine, &queued, 2).queued.map(|mark| mark.beat),
        Some(beats(2.0))
    );
}

/// 上限まで溜まった依頼も、エンジンは 1 度で当てる。最後のものだけが残る。
#[test]
fn a_full_queue_is_applied_in_one_block() {
    let rolling = with(&grid(1), &[Command::TransportStart]);
    let mut full = rolling.clone();
    for index in 0..MAX_PENDING_LAUNCHES {
        run(&mut full, &[launch(1, 1 + index % 2)]);
    }
    assert!(full.dispatch(&launch(1, 1)).is_err());
    let mut engine = Engine::new(SR);
    render(&mut engine, &rolling, 100);
    render(&mut engine, &full, 1);
    let queued = lane(&engine, &full, 1).queued;
    assert_eq!(
        queued,
        Some(Mark {
            launch: full.runtime().launches(),
            beat: beats(1.0)
        })
    );
    // 当てたと分かれば、また依頼できる。
    full.settle_launches(&engine.launches().report(), false);
    assert_eq!(full.runtime().requests().len(), 1);
    run(&mut full, &[launch(1, 1)]);
}

/// 別の文書を開くと、待っていた起動も、鳴っていたクリップも、残らない。
#[test]
fn opening_another_document_forgets_every_launch() {
    let queued = with(&grid(1), &[launch(1, 1), launch(1, 2)]);
    let mut engine = Engine::new(SR);
    render(&mut engine, &queued, 100);
    let other = grid(1);
    let next = Generation::FIRST.next();
    let opened = RenderPlan::new(next, other.project(), other.runtime(), SR);
    render_plan(&mut engine, &opened, 10);
    assert_eq!(lane(&engine, &other, 1), Lane::default());
    assert_eq!(engine.launches().applied, 0);
}

/// 流れを開き直しても、鳴っているクリップの頭と、待っている起動は続く。
#[test]
fn a_reopened_stream_goes_on_with_the_same_clip_clock_and_queue() {
    let playing = with(&grid(1), &[Command::TransportStart, launch(1, 2)]);
    let first = with(&playing, &[launch(1, 2)]);
    let (_, mut old) = play(&[(0, &playing), (100, &first)], BEAT + 700, 512);
    let queued = with(&first, &[launch(1, 1)]);
    render(&mut old, &queued, 100);
    let mut new = Engine::new(SR);
    new.resume(&old.resume_point().expect("resume"));
    render(&mut new, &queued, 0);
    assert_eq!(new.launches(), old.launches());
    render(&mut old, &queued, BEAT);
    render(&mut new, &queued, BEAT);
    assert_eq!(new.launches(), old.launches());
    assert_eq!(new.position(), SampleFrame::new((2 * BEAT + 800) as u64));
    assert_eq!(
        lane(&new, &queued, 1).active.map(|mark| mark.beat),
        Some(beats(2.0))
    );
}

/// 起動の状態は、数の並びにして戻しても変わらない (音声スレッドから制御側へ渡す形)。
#[test]
fn the_launch_state_survives_the_trip_through_words() {
    let rolling = with(&grid(MAX_TRACKS), &[Command::TransportStart]);
    let first = with(&rolling, &[Command::SceneLaunch { scene: 1.into() }]);
    let second = with(&first, &[launch(2, 2), stop(3), stop_now(4)]);
    let (_, engine) = play(
        &[(0, &rolling), (10, &first), (BEAT + 1, &second)],
        BEAT + 2,
        512,
    );
    let launches = engine.launches();
    assert_eq!(launches.lanes.iter().flatten().count(), MAX_TRACKS - 1);
    assert_eq!(Launches::from_words(&launches.to_words()), launches);
    let empty = Launches::default();
    assert_eq!(empty.to_words(), [0; LAUNCH_WORDS]);
    assert_eq!(Launches::from_words(&empty.to_words()), empty);
}

/// すべてのトラックを 1 度に起動しても、どれも同じフレームで始まる。
#[test]
fn every_track_of_a_scene_starts_on_the_same_frame() {
    let rolling = with(&grid(MAX_TRACKS), &[Command::TransportStart]);
    let scene = with(&rolling, &[Command::SceneLaunch { scene: 1.into() }]);
    let (out, _) = play(&[(0, &rolling), (100, &scene)], BEAT, 512);
    assert!(out.iter().all(|x| *x == 0));
    let (_, engine) = play(&[(0, &rolling), (100, &scene)], BEAT + 1, 512);
    assert_eq!(engine.census().started, MAX_TRACKS as u64);
    assert_eq!(engine.work().jumps, 1);
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// どんな起動と停止の列でも、どう切っても、同じ音で、同じ状態になる。
    #[test]
    fn launches_do_not_depend_on_how_the_blocks_are_cut(
        steps in prop::collection::vec(
            (
                prop_oneof![
                    4 => (1usize..=2, 1usize..=2).prop_map(|(track, scene)| launch(track, scene)),
                    1 => (1usize..=2).prop_map(|scene| Command::SceneLaunch { scene: scene.into() }),
                    2 => (1usize..=2).prop_map(stop),
                    1 => (1usize..=2).prop_map(stop_now),
                    1 => prop::sample::select(&[0.3, 1.0, 1.9][..]).prop_map(seek),
                    1 => any::<bool>().prop_map(|enabled| Command::LoopSetEnabled { enabled }),
                    2 => prop::sample::select(&LaunchQuantize::ALL[..]).prop_map(quantize),
                    1 => Just(Command::TransportToggle),
                ],
                1usize..9_000,
            ),
            1..10,
        ),
        tempo in prop::sample::select(&[240.0, 137.0, 999.0][..]),
        cut in prop::sample::select(&[1usize, 7, 64, 512, 1000][..]),
    ) {
        let mut s = grid(2);
        run(&mut s, &looped(0.25, 1.6));
        run(&mut s, &[Command::LoopSetEnabled { enabled: false }, Command::TempoSet { bpm: tempo }]);
        let (mut whole, mut parts) = (Engine::new(SR), Engine::new(SR));
        for (command, frames) in steps {
            let _ = s.dispatch(&command);
            let plan = plan(&s);
            // エフェクトの置き場を受け取れるエンジンは 1 つだけなので、もう 1 つには写しを渡す。
            let expected = render_plan(&mut whole, &plan.clone(), frames);
            let mut heard = Vec::new();
            let mut left = frames;
            while left > 0 {
                heard.extend(render_plan(&mut parts, &plan, left.min(cut)));
                left -= left.min(cut);
            }
            prop_assert!(heard == expected, "{:?}", command);
            prop_assert_eq!(whole.launches(), parts.launches());
            prop_assert_eq!(whole.census(), parts.census());
        }
    }
}
