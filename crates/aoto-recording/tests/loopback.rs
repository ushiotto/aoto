//! 作り物のループバック: 本物のエンジンが書く出力と、それを聞く作り物の入力。頼みから、書かれた最初のサンプルまで。
//!
//! 入力の `i` 番めのサンプルの値は `i + 1` (24 bit までは f32 でちょうど) なので、書かれたものを見れば、どのフレームが、
//! どこに、ビットまで同じに入ったかが分かる。

#![cfg(test)]

use aoto_core::{
    Beats, Bpm, Command, GapReason, Generation, Grid, PunchWindow, RecordEdge, SampleRate, Session,
    SongPosition, TakeEnd, TakeGap, TakeSummary, TakeTurn, TempoClock,
};
use aoto_engine::plan::RenderPlan;
use aoto_engine::record::RecordOrder;
use aoto_engine::Engine;
use aoto_recording::{
    capture, cues, Captured, Cue, Cues, Instant, Outcome, Pick, Recorder, Shape, Sink, State, Taken,
};
use proptest::prelude::*;

const SECOND: f64 = 1e9;

/// 2 つのデバイスと、その間の空気。
#[derive(Debug, Clone)]
struct World {
    output_rate: u32,
    input_rate: u32,
    output_blocks: Vec<usize>,
    input_blocks: Vec<usize>,
    /// デバイスが言う遅れ (ナノ秒)。
    output_latency: u64,
    input_latency: u64,
    /// 入力の最初のフレームが、出力の最初のフレームより、どれだけ前に始まったか (ナノ秒)。
    lead: u64,
    /// 入力の時計の進み (ppm)。
    skew: f64,
    /// 時刻のゆらぎ (ナノ秒、± の幅)。
    jitter: f64,
    offset: i32,
    /// 書くスレッドが、ひと回りにかける時間 (ナノ秒)。
    pause: u64,
    /// 列の長さ (フレーム)。
    ring: usize,
}

impl Default for World {
    fn default() -> Self {
        Self {
            output_rate: 48_000,
            input_rate: 48_000,
            output_blocks: vec![512],
            input_blocks: vec![512],
            output_latency: 0,
            input_latency: 0,
            lead: 500_000_000,
            skew: 0.0,
            jitter: 0.0,
            offset: 0,
            pause: 10_000_000,
            ring: 192_000,
        }
    }
}

/// 出力のフレーム 0 の時刻 (ホストの時計)。
const EPOCH: f64 = 100.0 * SECOND;

impl World {
    /// 出力のフレームが、スピーカーから出る時刻。
    fn emitted_at(&self, frame: u64) -> f64 {
        self.output_at(frame) + self.output_latency as f64
    }

    /// 入力のフレームが、マイクに届いた時刻。
    fn captured_at(&self, frame: u64) -> f64 {
        self.input_at(frame) - self.input_latency as f64
    }

    /// 出力のフレームの時刻 (デバイスの遅れの前)。
    fn output_at(&self, frame: u64) -> f64 {
        EPOCH + frame as f64 * SECOND / f64::from(self.output_rate)
    }

    /// 入力のフレームを、デバイスが渡すときに言う時刻 (マイクに届いたのは、これより遅れのぶん前)。
    fn input_at(&self, frame: u64) -> f64 {
        let period = SECOND / f64::from(self.input_rate) / (1.0 + self.skew * 1e-6);
        EPOCH - self.lead as f64 + self.input_latency as f64 + frame as f64 * period
    }

    /// 出力のフレームが聞こえたとき、マイクに届いていた入力のフレーム (端数つき)。
    fn heard_by(&self, frame: u64) -> f64 {
        let heard = self.output_at(frame) + self.output_latency as f64;
        let captured = heard + self.input_latency as f64;
        (captured - self.input_at(0)) / (self.input_at(1) - self.input_at(0))
    }

    fn shape(&self) -> Shape {
        Shape {
            input_rate: self.input_rate,
            output_rate: self.output_rate,
            offset: self.offset,
            max_frames: u64::MAX,
        }
    }
}

/// 覚えておくだけの、書く先。
#[derive(Debug, Default)]
struct Memory {
    samples: Vec<f32>,
    durable: u64,
    channels: usize,
    gaps: Vec<TakeGap>,
    finished: Option<(TakeSummary, Vec<TakeTurn>, Vec<TakeGap>)>,
    /// これだけのフレームを超えて書こうとしたら失敗する。
    full_at: Option<u64>,
    checkpoints: usize,
}

impl Memory {
    fn frames(&self) -> u64 {
        (self.samples.len() / self.channels.max(1)) as u64
    }

    fn room(&self) -> Result<(), String> {
        match self.full_at {
            Some(limit) if self.frames() > limit => Err("No space left on device".to_owned()),
            _ => Ok(()),
        }
    }
}

impl Sink for Memory {
    type Error = String;

    fn samples(&mut self, samples: &[f32]) -> Result<(), String> {
        self.samples.extend_from_slice(samples);
        self.room()
    }

    fn gap(&mut self, gap: &TakeGap) -> Result<(), String> {
        assert_eq!(gap.at, self.frames());
        let frames = usize::try_from(gap.frames).expect("small");
        self.samples
            .extend(std::iter::repeat_n(0.0, frames * self.channels));
        gap.append(&mut self.gaps);
        self.room()
    }

    fn checkpoint(&mut self) -> Result<(), String> {
        self.durable = self.frames();
        self.checkpoints += 1;
        Ok(())
    }

    fn durable(&self) -> u64 {
        self.durable
    }

    fn finish(
        &mut self,
        summary: &TakeSummary,
        turns: &[TakeTurn],
        missing: &[TakeGap],
    ) -> Result<(), String> {
        self.finished = Some((*summary, turns.to_vec(), missing.to_vec()));
        Ok(())
    }
}

/// 出力の側ですること。
#[derive(Debug, Clone)]
enum Do {
    Edit(Command),
    Record,
    Stop,
}

/// 流れを止める・落とす時刻 (出力の時計の秒)。
#[derive(Debug, Clone, Default)]
struct Accidents {
    input_dies: Option<f64>,
    output_dies: Option<f64>,
    /// この区間の入力のブロックは、デバイスが渡してこない。
    input_skips: Option<(f64, f64)>,
    full_at: Option<u64>,
    /// これらの区間は、書くスレッドが動かない。
    writer_sleeps: Vec<(f64, f64)>,
    max_frames: Option<u64>,
}

struct Run {
    recorder: Recorder<Memory>,
    cues: Cues,
    /// エンジンが出した境の全部。
    edges: Vec<RecordEdge>,
}

impl Run {
    fn outcome(&self) -> &Outcome {
        self.recorder.outcome().expect("the take is over")
    }

    fn taken(&self) -> &Taken {
        match self.outcome() {
            Outcome::Take(taken) => taken,
            Outcome::Nothing => panic!("nothing was recorded"),
        }
    }

    fn samples(&self) -> &[f32] {
        &self.recorder.sink().samples
    }
}

/// `script` (出力の秒, すること) を `seconds` 秒ぶん動かす。
fn run(world: &World, script: &[(f64, Do)], seconds: f64) -> Run {
    run_with(world, script, seconds, &Accidents::default())
}

/// 決まった並びの、ゆらぎ (-1〜1)。
fn noise(seed: u64) -> f64 {
    let mixed = seed.wrapping_add(1).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    let mixed = (mixed ^ (mixed >> 31)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    ((mixed >> 20) & 0xFFFF) as f64 / 32_767.5 - 1.0
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "ここの時刻は、正の、小さな数だけ"
)]
fn nanos(time: f64) -> u64 {
    time.round() as u64
}

fn run_with(world: &World, script: &[(f64, Do)], seconds: f64, accidents: &Accidents) -> Run {
    let pick = Pick { first: 1, count: 1 };
    let (mut device, writer): (_, Captured) = capture(2, pick, 7, world.ring);
    let (cue_sender, mut cues) = cues();
    let mut cue_sender = Some(cue_sender);
    let mut shape = world.shape();
    if let Some(limit) = accidents.max_frames {
        shape.max_frames = limit;
    }
    let sink = Memory {
        channels: 1,
        full_at: accidents.full_at,
        ..Memory::default()
    };
    let mut recorder = Recorder::new(writer, shape, sink);

    let mut edges = Vec::new();
    let mut session = Session::default();
    let mut engine = Engine::new(world.output_rate);
    let plan_of = |session: &Session| {
        RenderPlan::new(
            Generation::FIRST,
            session.project(),
            session.runtime(),
            world.output_rate,
        )
    };
    let mut plan = plan_of(&session);
    let mut script = script.iter().peekable();
    let end = EPOCH + seconds * SECOND;
    let within = |span: Option<(f64, f64)>, now: f64| {
        span.is_some_and(|(from, to)| (EPOCH + from * SECOND..EPOCH + to * SECOND).contains(&now))
    };
    let past = |moment: Option<f64>, now: f64| moment.is_some_and(|at| now >= EPOCH + at * SECOND);
    let (mut played, mut captured, mut count) = (0u64, 0u64, 0u64);
    let mut output_blocks = world.output_blocks.iter().cycle();
    let mut input_blocks = world.input_blocks.iter().cycle();
    let mut output_block = *output_blocks.next().expect("a size");
    let mut input_block = *input_blocks.next().expect("a size");
    let mut wake = EPOCH - world.lead as f64;
    let (mut input_dead, mut output_dead) = (false, false);
    loop {
        // 出力のコールバックはブロックが鳴る前に、入力のコールバックはブロックを録り終えてから呼ばれる。
        let next_output = if output_dead {
            f64::INFINITY
        } else {
            world.output_at(played) - output_block as f64 * SECOND / f64::from(world.output_rate)
        };
        let next_input = if input_dead {
            f64::INFINITY
        } else {
            world.input_at(captured + input_block as u64)
        };
        let now = next_output.min(next_input).min(wake);
        if now > end {
            break;
        }
        count += 1;
        let jitter = noise(count) * world.jitter;
        if now == next_output {
            if past(accidents.output_dies, now) {
                output_dead = true;
                cue_sender = None;
                continue;
            }
            let here = played as f64 / f64::from(world.output_rate);
            while let Some((_, deed)) = script.next_if(|(at, _)| *at <= here) {
                match deed {
                    Do::Edit(command) => {
                        session.dispatch(command).expect("command");
                        plan = plan_of(&session);
                    }
                    Do::Record => {
                        let transport = session.runtime().transport();
                        engine.record(RecordOrder {
                            document: Generation::FIRST,
                            starts: transport.starts(),
                            seeks: transport.seeks(),
                            stops: transport.stops(),
                            start: Grid::None,
                            stop: Grid::None,
                            punch: PunchWindow::of(&session.project().transport)
                                .map(PunchWindow::range),
                        });
                    }
                    Do::Stop => engine.stop_recording(),
                }
            }
            let sender = cue_sender.as_mut().expect("alive");
            let position = engine.beat_position().unwrap_or_default().beats();
            sender.send(Cue::Clock {
                frame: played,
                at: Instant {
                    nanos: nanos(world.emitted_at(played) + jitter),
                    timed: true,
                },
                position,
            });
            let mut out = vec![0.0; output_block * 2];
            engine.render(&plan, &mut out);
            for edge in engine.record_edges() {
                sender.send(Cue::Edge(edge));
                edges.push(edge);
            }
            played += output_block as u64;
            output_block = *output_blocks.next().expect("a size");
        } else if now == next_input {
            if past(accidents.input_dies, now) {
                input_dead = true;
                recorder.input_ended();
                continue;
            }
            let data: Vec<f32> = (captured..captured + input_block as u64)
                .flat_map(|frame| [-1.0, (frame + 1) as f32])
                .collect();
            let at = Instant {
                nanos: nanos(world.captured_at(captured) + jitter),
                timed: true,
            };
            if !within(accidents.input_skips, now) {
                device.fill(&data, at);
            }
            captured += input_block as u64;
            input_block = *input_blocks.next().expect("a size");
        } else {
            wake += world.pause as f64;
            let mut sleeps = accidents.writer_sleeps.iter();
            let asleep = sleeps.any(|span| within(Some(*span), now));
            if !asleep && recorder.step(&mut cues) == State::Over {
                break;
            }
        }
    }
    Run {
        recorder,
        cues,
        edges,
    }
}

fn at(beats: f64) -> SongPosition {
    SongPosition::from(beats)
}

fn punch(from: f64, to: f64) -> [(f64, Do); 2] {
    [
        (
            0.0,
            Do::Edit(Command::PunchSet {
                start: at(from),
                end: at(to),
            }),
        ),
        (0.0, Do::Edit(Command::PunchSetEnabled { enabled: true })),
    ]
}

/// 曲と一緒に録り始めて、`stop` 秒で終える。
fn simple(stop: f64) -> Vec<(f64, Do)> {
    vec![
        (0.0, Do::Edit(Command::TransportStart)),
        (0.0, Do::Record),
        (stop, Do::Stop),
    ]
}

/// `first` 番めのフレームから続く、欠けのない音か。
#[track_caller]
fn assert_runs_from(samples: &[f32], first: u64) {
    for (index, sample) in samples.iter().enumerate() {
        let expected = (first + index as u64 + 1) as f32;
        assert!(*sample == expected, "{index}: {sample} != {expected}");
    }
}

#[test]
fn the_first_sample_is_the_one_that_arrived_while_the_first_beat_was_heard() {
    let world = World {
        // どちらも、ちょうどフレームで割り切れる長さ。
        output_latency: 10_000_000,
        input_latency: 5_000_000,
        ..World::default()
    };
    let run = run(&world, &simple(2.0), 5.0);
    let taken = run.taken();
    assert_eq!(taken.summary.end, TakeEnd::Asked);
    assert_eq!(taken.gaps, []);
    // 0.5 秒前から録っていて、出力の遅れ 10 ms のあとに聞こえた。入力の遅れは、時刻から引かれて、消える。
    assert_runs_from(run.samples(), 24_000 + 480);
    // 頼みは、2 秒を過ぎた最初のブロックで届く。
    let expected = 96_000u64.div_ceil(512) * 512;
    assert_eq!(taken.frames, expected);
    assert_eq!(taken.summary.slip_frames, Some(0));
    assert!(taken.summary.timed && !taken.summary.drifted && !taken.summary.silent);
    let clip = taken.summary.clip.expect("a turn");
    assert_eq!((clip.start, clip.frames, clip.number), (0, expected, 1));
    assert!((clip.beats - expected as f64 / 24_000.0).abs() < 1e-6);
}

#[test]
fn the_offset_of_the_user_moves_the_take_by_exactly_that_many_frames() {
    for offset in [-333, 0, 480] {
        let world = World {
            offset,
            ..World::default()
        };
        let run = run(&world, &simple(1.5), 4.0);
        assert_runs_from(
            run.samples(),
            24_000u64.saturating_add_signed(i64::from(offset)),
        );
        assert_eq!(run.taken().gaps, []);
    }
}

/// 大きく前へずらしても、境が届いたときには過ぎていた頭の音を持っていて、終わりより先を書かない。
#[test]
fn a_large_negative_offset_finds_the_sound_that_already_passed() {
    let world = World {
        offset: -38_400,
        ..World::default()
    };
    let mut script = punch(3.0, 9.0).to_vec();
    script.extend(simple(100.0));
    let run = run(&world, &script, 8.0);
    // 頭は、3 拍 (72,000 フレーム) の 0.8 秒前。
    assert_runs_from(run.samples(), 24_000 + 72_000 - 38_400);
    assert_eq!(
        (run.taken().frames, run.samples().len()),
        (144_000, 144_000)
    );
    assert_eq!(run.taken().gaps, []);
}

/// リミッターの先読みのぶん、拍は遅れて聞こえる。テイクも、そのぶん後ろの音から始まる。
#[test]
fn the_latency_of_the_devices_in_the_song_moves_the_take() {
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
    let (project, runtime) = (session.project(), session.runtime());
    let plan = RenderPlan::new(Generation::FIRST, project, runtime, 48_000);
    let latency = u64::from(plan.latency_frames());
    assert!(latency > 0);
    let mut script: Vec<(f64, Do)> = limiter.map(|command| (0.0, Do::Edit(command))).to_vec();
    script.extend(simple(1.5));
    let run = run(&World::default(), &script, 4.0);
    assert_runs_from(run.samples(), 24_000 + latency);
}

/// 出力と入力を手で動かす組み立て。どちらも 48 kHz、10 ms ごと。
struct Bench(aoto_recording::Assembler);

impl Bench {
    fn new() -> Self {
        Self(aoto_recording::Assembler::new(World::default().shape(), 1))
    }

    fn time(block: u64) -> Instant {
        Instant {
            nanos: 1_000_000_000 + block * 10_000_000,
            timed: true,
        }
    }

    fn output(&mut self, block: u64) {
        self.0.cue(Cue::Clock {
            frame: block * 480,
            at: Self::time(block),
            position: Beats::ZERO,
        });
    }

    fn edge(&mut self, frame: u64, end: Option<TakeEnd>) {
        let beat = Beats::from_f64(frame as f64 / 24_000.0).expect("beats");
        self.0.cue(Cue::Edge(aoto_core::RecordEdge {
            frame: aoto_core::SampleFrame::new(frame),
            latency: 0,
            closed: end.map(|_| beat),
            complete: false,
            opened: end.is_none().then_some(beat),
            end,
        }));
    }

    fn input(&mut self, block: u64, generation: u32, dropped: u64) {
        let block = aoto_recording::Block {
            at: Self::time(block),
            generation,
            frames: 480,
            dropped,
        };
        self.0.block(block, &[0.5; 480]);
    }
}

/// 頭を決めるのは、境の前後 1 秒の時計の点が、出力にも入力にもそろってから。
#[test]
fn the_head_waits_for_a_second_of_both_clocks() {
    let mut bench = Bench::new();
    bench.edge(0, None);
    for block in 0..200 {
        bench.input(block, 1, 0);
        if block < 100 {
            bench.output(block);
        }
        assert_eq!(bench.0.next_piece(), None, "output {block}");
    }
    bench.output(100);
    assert!(bench.0.next_piece().is_some());

    let mut bench = Bench::new();
    bench.edge(0, None);
    (0..200).for_each(|block| bench.output(block));
    for block in 0..100 {
        bench.input(block, 1, 0);
        assert_eq!(bench.0.next_piece(), None, "input {block}");
    }
    bench.input(100, 1, 0);
    assert!(bench.0.next_piece().is_some());
}

/// 別の流れの音は、番号が続かない。そこで入力が終わったものとして扱う。
#[test]
fn a_block_of_another_stream_ends_the_input() {
    let mut bench = Bench::new();
    bench.edge(0, None);
    (0..300).for_each(|block| bench.output(block));
    (0..150).for_each(|block| bench.input(block, 1, 0));
    (150..300).for_each(|block| bench.input(block, 2, 0));
    let mut frames = 0;
    while let Some(piece) = bench.0.next_piece() {
        match piece {
            aoto_recording::Piece::Samples(samples) => frames += samples.len() as u64,
            aoto_recording::Piece::Gap(gap) => panic!("{gap:?}"),
        }
    }
    assert_eq!(frames, 150 * 480);
    assert!(bench.0.is_done());
    assert_eq!(bench.0.summary(frames, None).end, TakeEnd::InputLost);
}

/// 最後のブロックのあとに落としたぶんも、欠けとして残る。
#[test]
fn an_overrun_at_the_very_end_is_reported() {
    let (mut device, writer) = capture(1, Pick { first: 0, count: 1 }, 0, 96_000);
    let (mut sender, mut cues) = cues();
    let sink = Memory {
        channels: 1,
        ..Memory::default()
    };
    let mut recorder = Recorder::new(writer, World::default().shape(), sink);
    sender.send(Cue::Edge(aoto_core::RecordEdge {
        frame: aoto_core::SampleFrame::new(0),
        latency: 0,
        closed: None,
        complete: false,
        opened: Some(Beats::ZERO),
        end: None,
    }));
    // 列は 200 ブロックぶん。書くスレッドが動かないまま、250 ブロック届いて、入力が止まる。
    for block in 0..250 {
        sender.send(Cue::Clock {
            frame: block * 480,
            at: Bench::time(block),
            position: Beats::ZERO,
        });
        device.fill(&[0.5; 480], Bench::time(block));
    }
    recorder.input_ended();
    recorder.output_ended(&mut cues, TakeEnd::OutputLost);
    recorder.step(&mut cues);
    let overrun = TakeGap {
        at: 96_000,
        frames: 249 * 480 - 96_000,
        why: GapReason::Overrun,
    };
    let Some(Outcome::Take(taken)) = recorder.outcome() else {
        panic!("no take");
    };
    assert_eq!((taken.frames, &taken.gaps[..]), (249 * 480, &[overrun][..]));
}

/// 1 点の時刻のゆらぎは、位置に出ない。
#[test]
fn a_clock_reads_through_the_jitter_of_single_points() {
    let mut clock = aoto_recording::clock::Clock::new(48_000);
    for block in 0..200u64 {
        // 前後 60 マイクロ秒 (3 フレーム) に、交互にゆれる。
        let jitter = if block % 2 == 0 { 0 } else { 120_000 };
        clock.push(block * 480, 1_000_000_000 + block * 10_000_000 + jitter);
    }
    for block in [100u64, 101] {
        let true_time = i64::try_from(1_000_060_000 + block * 10_000_000).expect("small");
        let read = clock.nanos_of(block * 480).expect("points");
        assert!((read - true_time).abs() < 3_000, "{block}: {read}");
        assert_eq!(clock.frame_at(true_time), i64::try_from(block * 480).ok());
    }
}

#[test]
fn a_head_before_the_oldest_sound_is_silence_and_is_reported() {
    let world = World {
        lead: 0,
        offset: -100,
        ..World::default()
    };
    let run = run(&world, &simple(1.5), 4.0);
    let (head, rest) = run.samples().split_at(100);
    assert!(head.iter().all(|sample| *sample == 0.0));
    assert_runs_from(rest, 0);
    let gap = TakeGap {
        at: 0,
        frames: 100,
        why: GapReason::Early,
    };
    assert_eq!(run.taken().gaps, [gap]);
    assert_eq!(run.recorder.sink().gaps, [gap]);
}

#[test]
fn an_overrun_becomes_silence_of_its_length_and_later_sound_stays_in_time() {
    let world = World {
        ring: 24_000,
        ..World::default()
    };
    let accidents = Accidents {
        writer_sleeps: vec![(2.0, 3.0)],
        ..Accidents::default()
    };
    let run = run_with(&world, &simple(4.0), 7.0, &accidents);
    let taken = run.taken();
    let [gap] = taken.gaps[..] else {
        panic!("{:?}", taken.gaps);
    };
    assert_eq!(gap.why, GapReason::Overrun);
    assert!((23_000..26_000).contains(&gap.frames), "{gap:?}");
    let samples = run.samples();
    let (from, to) = (
        usize::try_from(gap.at).expect("small"),
        usize::try_from(gap.at + gap.frames).expect("small"),
    );
    assert_runs_from(&samples[..from], 24_000);
    assert!(samples[from..to].iter().all(|sample| *sample == 0.0));
    assert_runs_from(&samples[to..], 24_000 + gap.at + gap.frames);
    assert_eq!(taken.frames, samples.len() as u64);
}

#[test]
fn blocks_that_the_device_never_delivered_are_found_by_their_time() {
    let accidents = Accidents {
        input_skips: Some((1.0, 1.1)),
        ..Accidents::default()
    };
    let world = World::default();
    let run = run_with(&world, &simple(3.0), 6.0, &accidents);
    let [gap] = run.taken().gaps[..] else {
        panic!("{:?}", run.taken().gaps);
    };
    assert_eq!((gap.why, gap.frames % 512), (GapReason::Device, 0));
    let after = usize::try_from(gap.at + gap.frames).expect("small");
    assert_runs_from(&run.samples()[after..], 24_000 + gap.at + gap.frames);
}

#[test]
fn an_input_that_dies_leaves_what_arrived_and_says_how_much_is_missing() {
    let accidents = Accidents {
        input_dies: Some(1.5),
        ..Accidents::default()
    };
    let world = World::default();
    let run = run_with(&world, &simple(3.0), 6.0, &accidents);
    let taken = run.taken();
    assert_eq!(taken.summary.end, TakeEnd::InputLost);
    assert_runs_from(run.samples(), 24_000);
    assert!(
        (71_000..=72_000).contains(&taken.frames),
        "{}",
        taken.frames
    );
    let [gap] = taken.gaps[..] else {
        panic!("{:?}", taken.gaps);
    };
    assert_eq!((gap.at, gap.why), (taken.frames, GapReason::Cut));
    let clip = taken.summary.clip.expect("a turn");
    assert_eq!((clip.frames, clip.complete), (taken.frames, false));
    assert!((clip.beats - taken.frames as f64 / 24_000.0).abs() < 1e-6);
}

#[test]
fn an_output_that_dies_ends_the_take_where_the_song_was_last_heard() {
    let accidents = Accidents {
        output_dies: Some(1.5),
        ..Accidents::default()
    };
    let world = World::default();
    let run = run_with(&world, &simple(3.0), 6.0, &accidents);
    let taken = run.taken();
    assert_eq!(taken.summary.end, TakeEnd::OutputLost);
    assert_eq!(taken.gaps, []);
    assert_runs_from(run.samples(), 24_000);
    assert!(
        (71_000..=72_500).contains(&taken.frames),
        "{}",
        taken.frames
    );
}

#[test]
fn a_full_disk_keeps_what_was_durable_and_says_how_much_is_missing() {
    let accidents = Accidents {
        full_at: Some(60_000),
        ..Accidents::default()
    };
    let run = run_with(&World::default(), &simple(3.0), 6.0, &accidents);
    let taken = run.taken();
    assert_eq!(taken.summary.end, TakeEnd::WriteFailed);
    assert_eq!(taken.trouble.as_deref(), Some("No space left on device"));
    assert!((48_000..60_000).contains(&taken.frames), "{}", taken.frames);
    assert_eq!(taken.frames, run.recorder.sink().durable);
    let [gap] = taken.gaps[..] else {
        panic!("{:?}", taken.gaps);
    };
    assert_eq!((gap.at, gap.why), (taken.frames, GapReason::Cut));
}

#[test]
fn a_take_stops_at_the_longest_length_and_says_so() {
    let accidents = Accidents {
        max_frames: Some(50_000),
        ..Accidents::default()
    };
    let run = run_with(&World::default(), &simple(3.0), 6.0, &accidents);
    let taken = run.taken();
    assert_eq!(
        (taken.frames, taken.summary.end),
        (50_000, TakeEnd::TooLong)
    );
    assert_runs_from(run.samples(), 24_000);
}

#[test]
fn a_take_that_never_began_writes_nothing() {
    let script = [(0.0, Do::Record), (0.5, Do::Stop)];
    let run = run(&World::default(), &script, 3.0);
    assert_eq!(*run.outcome(), Outcome::Nothing);
    assert_eq!(run.samples(), []);
    assert_eq!(run.recorder.sink().checkpoints, 0);
}

#[test]
fn a_loop_keeps_the_whole_take_and_picks_the_last_complete_turn() {
    // 1 周 1.1 拍 = 26,400 フレーム。
    let mut script = vec![
        (
            0.0,
            Do::Edit(Command::LoopSet {
                start: at(0.0),
                end: at(1.1),
            }),
        ),
        (0.0, Do::Edit(Command::LoopSetEnabled { enabled: true })),
    ];
    script.extend(simple(2.0));
    let run = run(&World::default(), &script, 5.0);
    let taken = run.taken();
    let (_, turns, _) = run.recorder.sink().finished.as_ref().expect("finished");
    let starts: Vec<u64> = turns.iter().map(|turn| turn.start).collect();
    assert_eq!(starts, [0, 26_400, 52_800, 79_200]);
    let complete: Vec<bool> = turns.iter().map(|turn| turn.complete).collect();
    assert_eq!(complete, [true, true, true, false]);
    let clip = taken.summary.clip.expect("a turn");
    assert_eq!((clip.number, clip.start, clip.frames), (3, 52_800, 26_400));
    assert!((clip.beats - 1.1).abs() < 1e-6);
    assert_eq!(taken.summary.turns, 4);
    assert!(taken.frames > 79_200);
    assert_runs_from(run.samples(), 24_000);
}

/// 終わりまで録れた周があれば、もっと長い、途中からの周より、そちらを選ぶ。
#[test]
fn a_complete_turn_is_picked_over_a_longer_incomplete_one() {
    let mut script = vec![
        (
            0.0,
            Do::Edit(Command::LoopSet {
                start: at(1.0),
                end: at(2.0),
            }),
        ),
        (0.0, Do::Edit(Command::LoopSetEnabled { enabled: true })),
    ];
    script.extend(simple(1.7));
    let run = run(&World::default(), &script, 5.0);
    let clip = run.taken().summary.clip.expect("a turn");
    assert_eq!((clip.number, clip.start, clip.frames), (2, 48_000, 24_000));
}

#[test]
fn clocks_that_drift_are_measured_and_reported_only_beyond_the_bound() {
    for (skew, drifted) in [(0.0, false), (100.0, false), (400.0, true), (-400.0, true)] {
        let world = World {
            skew,
            jitter: 2_000.0,
            ..World::default()
        };
        let run = run(&world, &simple(5.0), 8.0);
        let summary = run.taken().summary;
        let slip = summary.slip_frames.expect("measured") as f64;
        // 5 秒 = 240,000 フレーム。
        let expected = skew * 1e-6 * 240_000.0;
        assert!((slip - expected).abs() <= 2.0, "{skew}: {slip}");
        assert_eq!(summary.drifted, drifted, "{skew}");
    }
}

#[test]
fn a_silent_input_is_reported() {
    let (mut device, writer) = capture(1, Pick { first: 0, count: 1 }, 0, 96_000);
    let (mut sender, mut cues) = cues();
    let sink = Memory {
        channels: 1,
        ..Memory::default()
    };
    let mut recorder = Recorder::new(writer, World::default().shape(), sink);
    let mut engine = Engine::new(48_000);
    let mut session = Session::default();
    session.dispatch(&Command::TransportStart).expect("start");
    let plan = RenderPlan::new(
        Generation::FIRST,
        session.project(),
        session.runtime(),
        48_000,
    );
    let transport = session.runtime().transport();
    engine.record(RecordOrder {
        document: Generation::FIRST,
        starts: transport.starts(),
        seeks: 0,
        stops: 0,
        start: Grid::None,
        stop: Grid::None,
        punch: None,
    });
    for block in 0..100u64 {
        // 時刻を言わないデバイス。
        let at = Instant {
            nanos: 1_000_000_000 + block * 10_000_000,
            timed: false,
        };
        if block == 50 {
            engine.stop_recording();
        }
        let position = engine.beat_position().unwrap_or_default().beats();
        sender.send(Cue::Clock {
            frame: block * 480,
            at,
            position,
        });
        engine.render(&plan, &mut [0.0; 960]);
        engine
            .record_edges()
            .for_each(|edge| sender.send(Cue::Edge(edge)));
        device.fill(&[0.0; 480], at);
        recorder.step(&mut cues);
    }
    recorder.output_ended(&mut cues, TakeEnd::Quit);
    recorder.input_ended();
    assert_eq!(recorder.step(&mut cues), State::Over);
    let Some(Outcome::Take(taken)) = recorder.outcome() else {
        panic!("no take");
    };
    assert_eq!((taken.frames, taken.summary.end), (24_000, TakeEnd::Asked));
    assert!(taken.summary.silent && !taken.summary.timed);
    assert_eq!(taken.summary.slip_frames, None);
}

const RATES: [u32; 4] = [44_100, 48_000, 88_200, 96_000];

fn world() -> impl Strategy<Value = World> {
    let rate = || proptest::sample::select(&RATES[..]);
    let blocks = || {
        prop_oneof![
            Just(vec![64]),
            Just(vec![512]),
            proptest::collection::vec(16usize..2_048, 1..5),
        ]
    };
    (
        (rate(), rate(), blocks(), blocks()),
        (
            0u64..60_000_000,
            0u64..60_000_000,
            300_000_000u64..900_000_000,
            -60.0f64..60.0,
        ),
        (0.0f64..0.15, -2_000i32..2_000, 1_000_000u64..200_000_000),
    )
        .prop_map(
            |((output_rate, input_rate, output_blocks, input_blocks), times, rest)| {
                let (output_latency, input_latency, lead, skew) = times;
                let (jitter, offset, pause) = rest;
                World {
                    output_rate,
                    input_rate,
                    output_blocks,
                    input_blocks,
                    output_latency,
                    input_latency,
                    lead,
                    skew,
                    // 入力の 1 フレームに対する割合。
                    jitter: jitter * SECOND / f64::from(input_rate),
                    offset,
                    pause,
                    ring: 400_000,
                }
            },
        )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(96))]

    /// レート・ブロック・遅れ・時計のずれ・時刻のゆらぎ・書くスレッドの間隔がどうでも、パンチの入りの拍が聞こえたときの
    /// フレームから、パンチの長さぶんが、ビットまで同じに入る。
    #[test]
    fn a_punch_lands_on_the_exact_frame(
        world in world(),
        (from, length) in (0u32..2_000, 500u32..3_000),
    ) {
        let (from, to) = (f64::from(from) / 1_000.0, f64::from(from + length) / 1_000.0);
        let mut script = punch(from, to).to_vec();
        script.extend(simple(100.0));
        let run = run(&world, &script, 6.0);
        let clock = TempoClock::constant(
            Bpm::new(120.0).expect("bpm"),
            SampleRate::new(world.output_rate).expect("rate"),
        );
        let frame_of = |beat: f64| clock.frame_at(Beats::from_f64(beat).expect("beats")).get();
        let (first, last) = (frame_of(from), frame_of(to));
        let heard = world.heard_by(first) + f64::from(world.offset);
        // ちょうど 2 つのフレームの間に聞こえたときは、どちらでもよい。
        prop_assume!((heard.fract() - 0.5).abs() > 0.12 && heard > 0.0);
        let taken = run.taken();
        prop_assert_eq!(taken.summary.end, TakeEnd::PunchedOut);
        prop_assert_eq!(&taken.gaps, &[]);
        let expected = (last - first) as f64 * f64::from(world.input_rate)
            / f64::from(world.output_rate);
        prop_assert_eq!(taken.frames, nanos(expected));
        prop_assert_eq!(taken.frames, run.samples().len() as u64);
        let start = run.samples()[0];
        prop_assert_eq!(f64::from(start) - 1.0, heard.round());
        for (index, sample) in run.samples().iter().enumerate() {
            prop_assert_eq!(*sample, start + index as f32);
        }
        prop_assert!(taken.summary.clip.expect("a turn").complete);
        prop_assert!(!run.cues.is_broken());
    }

    /// ループ・パンチ・テンポの変更・何度もの取りこぼしがあり、いつ・どう終わっても: 書かれるのは、エンジンの境が開いた区間
    /// だけで、どのサンプルも、その拍が聞こえたときの入力か、欠けと言ったところの無音。
    #[test]
    fn whatever_happens_only_the_open_intervals_are_written_and_every_loss_is_told(
        world in world(),
        (start, length) in (0u32..1_500, 300u32..2_500),
        window in proptest::option::of((0u32..1_500, 250u32..2_000)),
        (tempo_at, bpm) in (0.0f64..5.0, 90.0f64..240.0),
        (ends_at, ending) in (0.3f64..6.0, 0u8..3),
        sleeps in proptest::collection::vec((0.0f64..6.0, 0.05f64..1.2), 0..4),
        ring in prop_oneof![Just(400_000usize), 3_000usize..40_000],
    ) {
        let beats = |milli: u32| at(f64::from(milli) / 1_000.0);
        let mut script = vec![
            (0.0, Do::Edit(Command::LoopSet { start: beats(start), end: beats(start + length) })),
            (0.0, Do::Edit(Command::LoopSetEnabled { enabled: true })),
        ];
        if let Some((from, length)) = window {
            script.extend(punch(
                f64::from(from) / 1_000.0,
                f64::from(from + length) / 1_000.0,
            ));
        }
        script.extend([(0.0, Do::Edit(Command::TransportStart)), (0.0, Do::Record)]);
        let last = match ending {
            0 => Do::Stop,
            1 => Do::Edit(Command::TransportStop),
            _ => Do::Edit(Command::TransportSeek { position: at(1.25) }),
        };
        let mut later = [(tempo_at, Do::Edit(Command::TempoSet { bpm })), (ends_at, last)];
        later.sort_by(|a, b| a.0.total_cmp(&b.0));
        script.extend(later);
        // 録り始める前に動かした位置から録り続けることもあるので、最後には必ず終える。
        script.push((7.0, Do::Stop));
        // 終わりを頼んだあとも、録り終えた音を書く時間は、列が足りる。
        let accidents = Accidents {
            writer_sleeps: sleeps.iter().map(|(from, long)| (*from, from + long)).collect(),
            ..Accidents::default()
        };
        let world = World { ring, ..world };
        let run = run_with(&world, &script, 11.0, &accidents);
        prop_assert!(!run.cues.is_broken());

        // 境から、書かれるはずの区間 (聞こえる、出力のフレーム) を、組み立てを通さずに並べる。
        let mut intervals: Vec<(u64, u64)> = Vec::new();
        let mut open = None;
        for edge in &run.edges {
            if edge.closed.is_some() {
                let from: u64 = open.take().expect("an open interval");
                intervals.push((from, edge.frame.get()));
            }
            if edge.opened.is_some() {
                open = Some(edge.frame.get());
            }
        }
        let Some((origin, _)) = intervals.first().copied() else {
            prop_assert_eq!(run.outcome(), &Outcome::Nothing);
            prop_assert_eq!(run.samples(), &[] as &[f32]);
            return Ok(());
        };
        let ratio = f64::from(world.input_rate) / f64::from(world.output_rate);
        let place = |frame: u64| nanos((frame - origin) as f64 * ratio);
        let taken = run.taken();
        let heard = world.heard_by(origin) + f64::from(world.offset);
        prop_assume!((heard.fract() - 0.5).abs() > 0.12 && heard > 0.0);
        let sources: Vec<u64> = intervals
            .iter()
            .flat_map(|(from, to)| place(*from)..place(*to))
            .collect();
        let samples = run.samples();
        prop_assert_eq!(samples.len(), sources.len());
        prop_assert_eq!(taken.frames, sources.len() as u64);
        prop_assert_eq!(Some(taken.summary.end), run.edges.last().and_then(|edge| edge.end));
        let lost = |index: u64| {
            let mut gaps = taken.gaps.iter();
            gaps.any(|gap| (gap.at..gap.at + gap.frames).contains(&index))
        };
        for (index, (sample, source)) in samples.iter().zip(&sources).enumerate() {
            if *sample == 0.0 {
                prop_assert!(lost(index as u64), "{} is silent without a reason", index);
            } else {
                prop_assert!(!lost(index as u64));
                prop_assert_eq!(f64::from(*sample), heard.round() + 1.0 + *source as f64);
            }
        }
        prop_assert!(taken.gaps.iter().all(|gap| gap.why == GapReason::Overrun));
        let (_, turns, _) = run.recorder.sink().finished.as_ref().expect("finished");
        let lengths: Vec<u64> = turns.iter().map(|turn| turn.frames).collect();
        let expected: Vec<u64> = intervals
            .iter()
            .map(|(from, to)| place(*to) - place(*from))
            .filter(|frames| *frames > 0)
            .collect();
        prop_assert_eq!(lengths, expected);
    }
}
