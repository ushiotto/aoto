//! 出力の側が確かめた境と、組み立ての約束: 開いた区間だけを、確かめたところまで書き、欠けたものは、結果に必ず出る。
//!
//! どちらのデバイスも 48 kHz、10 ms (480 フレーム) ごと。入力の `i` 番めのサンプルの値は `i + 1`。

#![cfg(test)]

use aoto_core::{Beats, GapReason, RecordEdge, SampleFrame, TakeEnd, TakeGap, TakeSummary};
use aoto_recording::{
    capture, cues, Assembler, Block, Cue, Cues, Instant, Outcome, Pick, Piece, Recorder, Shape,
    Sink, State,
};

const BLOCK: u64 = 480;
const SECOND: u64 = 1_000_000_000;

fn shape() -> Shape {
    Shape {
        input_rate: 48_000,
        output_rate: 48_000,
        offset: 0,
        max_frames: u64::MAX,
    }
}

fn time(block: u64) -> Instant {
    Instant {
        nanos: SECOND + block * 10_000_000,
        timed: true,
    }
}

fn beat(frame: u64) -> Beats {
    Beats::from_f64(frame as f64 / 24_000.0).expect("beats")
}

fn clock(block: u64) -> Cue {
    Cue::Clock {
        frame: block * BLOCK,
        at: time(block),
        position: beat(block * BLOCK),
    }
}

/// フレーム `frame` の境。拍は、フレームと並んで進む。
fn edge(frame: u64, closes: bool, opens: bool, end: Option<TakeEnd>) -> RecordEdge {
    RecordEdge {
        frame: SampleFrame::new(frame),
        latency: 0,
        closed: closes.then(|| beat(frame)),
        complete: closes && end.is_none(),
        opened: opens.then(|| beat(frame)),
        end,
    }
}

const fn open(frame: u64) -> (u64, bool, bool, Option<TakeEnd>) {
    (frame, false, true, None)
}

const fn close(frame: u64) -> (u64, bool, bool, Option<TakeEnd>) {
    (frame, true, false, None)
}

struct Bench {
    assembler: Assembler,
    written: Vec<f32>,
    received: u64,
}

impl Bench {
    fn new(shape: Shape) -> Self {
        Self {
            assembler: Assembler::new(shape, 1),
            written: Vec::new(),
            received: 0,
        }
    }

    fn edge(&mut self, (frame, closes, opens, end): (u64, bool, bool, Option<TakeEnd>)) {
        self.assembler
            .cue(Cue::Edge(edge(frame, closes, opens, end)));
    }

    fn output(&mut self, blocks: std::ops::Range<u64>) {
        blocks.for_each(|block| self.assembler.cue(clock(block)));
    }

    fn input_at(&mut self, at: Instant, dropped: u64) {
        self.received += dropped;
        let samples: Vec<f32> = (0..BLOCK)
            .map(|frame| (self.received + frame + 1) as f32)
            .collect();
        self.received += BLOCK;
        let block = Block {
            at,
            generation: 1,
            frames: 480,
            dropped,
        };
        self.assembler.block(block, &samples);
    }

    fn input(&mut self, blocks: std::ops::Range<u64>) {
        blocks.for_each(|block| self.input_at(time(block), 0));
    }

    fn drain(&mut self) {
        while let Some(piece) = self.assembler.next_piece() {
            match piece {
                Piece::Samples(samples) => self.written.extend(samples),
                Piece::Gap(gap) => {
                    assert_eq!(gap.at, self.written.len() as u64);
                    let frames = usize::try_from(gap.frames).expect("small");
                    self.written.extend(std::iter::repeat_n(0.0, frames));
                }
            }
        }
    }

    /// 1 ブロックずつ、出力・入力・書くスレッドの順に動かす。境は、そのブロックの時計のすぐあとに届く。
    fn run(&mut self, blocks: u64, edges: &[(u64, bool, bool, Option<TakeEnd>)]) {
        let mut edges = edges.iter().peekable();
        for block in 0..blocks {
            self.output(block..block + 1);
            while let Some(edge) = edges.next_if(|edge| edge.0 < (block + 1) * BLOCK) {
                self.edge(*edge);
            }
            self.input(block..block + 1);
            self.drain();
        }
    }

    fn summary(&self) -> TakeSummary {
        self.assembler.summary(self.written.len() as u64, None)
    }

    fn gaps(&self) -> Vec<TakeGap> {
        self.assembler.gaps(self.written.len() as u64)
    }
}

/// 書かれたものが `expected` と同じか (違うときは、長さだけを言う)。
#[track_caller]
fn assert_same(written: &[f32], expected: &[f32]) {
    let same = written == expected;
    assert!(same, "{} frames, not {}", written.len(), expected.len());
}

/// 入力のフレーム `frames` の、書かれるはずの値。
fn heard(frames: std::ops::Range<u64>) -> Vec<f32> {
    frames.map(|frame| (frame + 1) as f32).collect()
}

/// パンチの外は、1 フレームも書かない。休んでいるあいだに終えても、2 回録っても。
#[test]
fn only_the_open_intervals_are_written() {
    let asked = |frame| (frame, false, false, Some(TakeEnd::Asked));
    let mut once = Bench::new(shape());
    once.run(300, &[open(24_000), close(48_000), asked(54_000)]);
    assert!(once.assembler.is_done());
    assert!(
        once.written == heard(24_000..48_000),
        "{}",
        once.written.len()
    );

    let mut twice = Bench::new(shape());
    let edges = [
        open(24_000),
        close(48_000),
        open(120_000),
        close(144_001),
        asked(150_000),
    ];
    twice.run(500, &edges);
    assert!(twice.assembler.is_done());
    let expected = [heard(24_000..48_000), heard(120_000..144_001)].concat();
    assert_same(&twice.written, &expected);
    let turns = twice.assembler.turns(u64::MAX);
    let found: Vec<(u64, u64, bool)> = turns
        .iter()
        .map(|turn| (turn.start, turn.frames, turn.complete))
        .collect();
    assert_eq!(found, [(0, 24_000, true), (24_000, 24_001, true)]);
    assert_eq!(
        (twice.gaps(), twice.summary().end),
        (vec![], TakeEnd::Asked)
    );
}

/// 出力が滞っても、確かめたところより先は書かない: あとから、もっと前で終わったと届くことがある。
#[test]
fn nothing_is_written_beyond_what_the_output_confirmed() {
    let mut bench = Bench::new(shape());
    bench.edge(open(0));
    bench.output(0..201);
    bench.input(0..250);
    bench.drain();
    assert_eq!(bench.written.len(), 96_000);
    bench.edge((96_000, true, false, Some(TakeEnd::Asked)));
    bench.input(250..350);
    bench.drain();
    assert!(bench.assembler.is_done());
    assert_same(&bench.written, &heard(0..96_000));
    assert_eq!(bench.summary().end, TakeEnd::Asked);
}

/// 曲の遅れが周の途中で変わっても、周の長さは鳴らしたフレームの数。
#[test]
fn a_latency_that_changes_inside_a_turn_never_makes_it_shorter_than_nothing() {
    let mut bench = Bench::new(shape());
    let mut first = edge(0, false, true, None);
    first.latency = 240;
    let mut wrap = edge(48_000, true, true, None);
    wrap.latency = 240;
    let end = edge(48_064, true, false, Some(TakeEnd::Moved));
    for cue in [first, wrap, end] {
        bench.assembler.cue(Cue::Edge(cue));
    }
    bench.output(101..300);
    bench.input(0..300);
    bench.drain();
    assert!(
        bench.written == heard(240..48_304),
        "{}",
        bench.written.len()
    );
    let turns = bench.assembler.turns(u64::MAX);
    assert_eq!((turns[0].frames, turns[1].frames), (48_000, 64));
}

/// 遅れが減ったあとの周は、前の周の終わりと重なる音から始まる。どちらの周も、頭から正しい音になる。
#[test]
fn a_turn_after_the_latency_dropped_starts_from_sound_that_was_already_used() {
    let mut bench = Bench::new(shape());
    let mut first = edge(0, false, true, None);
    first.latency = 960;
    bench.assembler.cue(Cue::Edge(first));
    bench.output(0..201);
    bench.input(0..210);
    bench.drain();
    assert_eq!(bench.written.len(), 96_000);
    bench.edge((96_000, true, true, None));
    bench.edge((120_000, true, false, Some(TakeEnd::Asked)));
    bench.input(210..400);
    bench.drain();
    let expected = [heard(960..96_960), heard(96_000..120_000)].concat();
    assert_same(&bench.written, &expected);
}

/// 上限で切れたら、頼まれた終わりが先に分かっていても、切れたと言う。
#[test]
fn a_take_cut_by_the_limit_says_so_whenever_the_end_arrives() {
    let limited = Shape {
        max_frames: 4_800,
        ..shape()
    };
    let cut = TakeGap {
        at: 4_800,
        frames: 24_000 - 4_800,
        why: GapReason::Cut,
    };
    let mut bench = Bench::new(limited);
    bench.run(200, &[open(0), (24_000, true, false, Some(TakeEnd::Asked))]);
    assert!(bench.assembler.is_done());
    assert_same(&bench.written, &heard(0..4_800));
    assert_eq!(
        (bench.summary().end, bench.gaps()),
        (TakeEnd::TooLong, vec![cut])
    );
    let clip = bench.summary().clip.expect("a turn");
    assert_eq!((clip.frames, clip.complete), (4_800, false));
    // 終わりまで録るはずだった周も、切れたら、録れたとは言わない。
    let mut bench = Bench::new(limited);
    bench.run(
        200,
        &[
            open(0),
            close(24_000),
            (30_000, false, false, Some(TakeEnd::Asked)),
        ],
    );
    let clip = bench.summary().clip.expect("a turn");
    assert_eq!((clip.frames, clip.complete), (4_800, false));
    // ちょうど上限の長さなら、切れていない。
    let exact = Shape {
        max_frames: 24_000,
        ..shape()
    };
    let mut bench = Bench::new(exact);
    bench.run(200, &[open(0), (24_000, true, false, Some(TakeEnd::Asked))]);
    assert_eq!(
        (bench.summary().end, bench.gaps()),
        (TakeEnd::Asked, vec![])
    );
    assert_eq!(bench.written.len(), 24_000);
}

/// 1 点だけの時刻の外れは、欠けでも、時計のずれでもない。前へでも、後ろへでも。
#[test]
fn a_single_time_that_is_off_is_neither_a_gap_nor_a_drift() {
    for off in [6_000_000i64, 40_000_000, -6_000_000] {
        let mut bench = Bench::new(shape());
        bench.edge(open(0));
        bench.edge((96_000, true, false, Some(TakeEnd::Asked)));
        bench.output(0..350);
        for block in 0..350 {
            let mut at = time(block);
            if block == 150 {
                at.nanos = at.nanos.saturating_add_signed(off);
            }
            bench.input_at(at, 0);
            bench.drain();
        }
        assert_same(&bench.written, &heard(0..96_000));
        let summary = bench.summary();
        assert_eq!(
            (bench.gaps(), summary.slip_frames),
            (vec![], Some(0)),
            "{off}"
        );
        assert!(!summary.drifted, "{off}");
    }
}

/// 時刻が跳んだまま続くなら、欠け。知らせる境 (5 ms) ちょうどから。
#[test]
fn a_step_that_stays_is_a_gap_from_exactly_five_milliseconds() {
    for (nanos, frames) in [(4_999_999, 0), (5_000_000, 240), (20_000_000, 960)] {
        let mut bench = Bench::new(shape());
        bench.edge(open(0));
        bench.edge((96_000, true, false, Some(TakeEnd::Asked)));
        bench.output(0..350);
        for block in 0..350 {
            let mut at = time(block);
            if block >= 150 {
                at.nanos += nanos;
            }
            bench.input_at(at, 0);
            bench.drain();
        }
        let gap = TakeGap {
            at: 72_000,
            frames,
            why: GapReason::Device,
        };
        let expected = if frames > 0 { vec![gap] } else { vec![] };
        assert_eq!(bench.gaps(), expected);
        let after = 72_000 + usize::try_from(frames).expect("small");
        assert_same(&bench.written[..72_000], &heard(0..72_000));
        assert_same(&bench.written[after..], &heard(72_000..96_000 - frames));
    }
}

/// 見積もりの時刻から、デバイスの言う時刻に替わったところの差は、欠けではない。
#[test]
fn switching_between_estimated_and_measured_time_is_not_a_gap() {
    let mut bench = Bench::new(shape());
    bench.edge(open(0));
    bench.edge((96_000, true, false, Some(TakeEnd::Asked)));
    bench.output(0..350);
    for block in 0..350 {
        let mut at = time(block);
        at.timed = block >= 150;
        if at.timed {
            at.nanos += 8_000_000;
        }
        bench.input_at(at, 0);
    }
    bench.drain();
    assert_eq!(bench.gaps(), []);
    assert!(!bench.summary().timed);
}

/// ドリフトを知らせるのは、1/1000 秒 (48 フレーム) を超えてから。
#[test]
fn a_slip_is_a_drift_only_beyond_a_thousandth_of_a_second() {
    for (slip, drifted) in [(48, false), (49, true), (-48, false), (-49, true)] {
        let mut bench = Bench::new(shape());
        bench.edge(open(0));
        bench.edge((144_000, true, false, Some(TakeEnd::Asked)));
        bench.output(0..500);
        for block in 0..500u64 {
            // 1 秒めから、少しずつずれて、2 秒めからは一定。
            let steps = block.clamp(100, 200) - 100;
            let late = i64::try_from(steps).expect("small") * slip * 1_000_000 / 100 / 48;
            let mut at = time(block);
            at.nanos = at.nanos.saturating_add_signed(-late);
            bench.input_at(at, 0);
        }
        bench.drain();
        let summary = bench.summary();
        assert_eq!(
            (summary.slip_frames, summary.drifted),
            (Some(slip), drifted)
        );
    }
}

/// どのブロックの前で落としても、同じ長さの無音が、その場所に、その理由で入る。
#[test]
fn every_overrun_is_silence_where_it_happened() {
    let mut bench = Bench::new(shape());
    bench.edge(open(0));
    bench.edge((96_000, true, false, Some(TakeEnd::Asked)));
    bench.output(0..350);
    let mut block = 0;
    // 最初の見出しの前、離れた 2 か所、続けて 3 回。
    for (upto, dropped) in [(0, 1), (40, 3), (90, 1), (91, 2), (91, 1), (200, 0)] {
        while block < upto {
            bench.input_at(time(block), 0);
            block += 1;
        }
        if dropped > 0 {
            block += dropped;
            bench.input_at(time(block), dropped * BLOCK);
            block += 1;
        }
    }
    bench.input(block..350);
    bench.drain();
    // 最初の見出しの前のぶんは、音の番号を 1 ブロックずらす: 時刻は合っている。
    let overrun = |at: u64, blocks: u64| TakeGap {
        at: at * BLOCK,
        frames: blocks * BLOCK,
        why: GapReason::Overrun,
    };
    assert_eq!(
        bench.gaps(),
        [
            overrun(0, 1),
            overrun(40, 3),
            overrun(90, 1),
            overrun(92, 2),
            overrun(95, 1)
        ]
    );
    for (index, sample) in bench.written.iter().enumerate() {
        let lost = [0..1, 40..43, 90..91, 92..94, 95..96]
            .iter()
            .any(|blocks| blocks.contains(&(index / 480)));
        let expected = if lost { 0.0 } else { (index + 1) as f32 };
        assert!(*sample == expected, "{index}: {sample}");
    }
    assert_eq!(bench.written.len(), 96_000);
}

/// 順序の壊れた境は、位置を決められない。そこまでで終える。
#[test]
fn edges_out_of_order_end_the_take_instead_of_guessing() {
    for wrong in [
        (24_000, true, false, None),
        (60_000, false, true, None),
        (60_000, false, false, Some(TakeEnd::Asked)),
    ] {
        let mut bench = Bench::new(shape());
        bench.edge(open(0));
        bench.output(0..101);
        bench.edge(wrong);
        bench.input(0..300);
        bench.output(101..300);
        bench.drain();
        assert!(bench.assembler.is_done(), "{wrong:?}");
        assert_same(&bench.written, &heard(0..48_000));
        assert_eq!(bench.summary().end, TakeEnd::OutputLost, "{wrong:?}");
    }
}

#[derive(Default)]
struct Kept(Vec<f32>);

impl Sink for Kept {
    type Error = String;

    fn samples(&mut self, samples: &[f32]) -> Result<(), String> {
        self.0.extend_from_slice(samples);
        Ok(())
    }

    fn gap(&mut self, gap: &TakeGap) -> Result<(), String> {
        let frames = usize::try_from(gap.frames).expect("small");
        self.0.extend(std::iter::repeat_n(0.0, frames));
        Ok(())
    }

    fn checkpoint(&mut self) -> Result<(), String> {
        Ok(())
    }

    fn durable(&self) -> u64 {
        self.0.len() as u64
    }

    fn finish(
        &mut self,
        _: &TakeSummary,
        _: &[aoto_core::TakeTurn],
        _: &[TakeGap],
    ) -> Result<(), String> {
        Ok(())
    }
}

const MONO: Pick = Pick { first: 0, count: 1 };

fn taken(recorder: &Recorder<Kept>) -> &aoto_recording::Taken {
    match recorder.outcome() {
        Some(Outcome::Take(taken)) => taken,
        other => panic!("{other:?}"),
    }
}

/// 列に 1 つも入らない大きさのブロックでも、録音は終わり、全部が欠けたと言う。
#[test]
fn a_take_whose_every_block_was_dropped_still_ends() {
    let (mut device, captured) = capture(1, MONO, 1, 256);
    let (mut sender, mut cues): (_, Cues) = cues();
    let mut recorder = Recorder::new(captured, shape(), Kept::default());
    let mut state = State::Waiting;
    for block in 0..400 {
        sender.send(clock(block));
        if block == 0 {
            sender.send(Cue::Edge(edge(0, false, true, None)));
        }
        if block == 50 {
            sender.send(Cue::Edge(edge(24_000, true, false, Some(TakeEnd::Asked))));
        }
        device.fill(&[0.5; 480], time(block));
        state = recorder.step(&mut cues);
        if state == State::Over {
            break;
        }
    }
    assert_eq!(state, State::Over);
    let taken = taken(&recorder);
    let lost = TakeGap {
        at: 0,
        frames: 24_000,
        why: GapReason::Overrun,
    };
    assert_eq!((taken.frames, &taken.gaps[..]), (24_000, &[lost][..]));
}

/// 出力が黙ったまま入力だけが続いたら、出力が止まったものとして終える (持っておく音が増え続けないように)。
#[test]
fn an_output_that_goes_silent_ends_the_take_at_what_it_confirmed() {
    let (mut device, captured) = capture(1, MONO, 1, 480_000);
    let (mut sender, mut cues): (_, Cues) = cues();
    let mut recorder = Recorder::new(captured, shape(), Kept::default());
    sender.send(Cue::Edge(edge(0, false, true, None)));
    let mut over = None;
    for block in 0..1_000 {
        if block <= 150 {
            sender.send(clock(block));
        }
        device.fill(&[0.5; 480], time(block));
        if recorder.step(&mut cues) == State::Over {
            over = Some(block);
            break;
        }
    }
    assert!(
        over.is_some_and(|block| (400..500).contains(&block)),
        "{over:?}"
    );
    let taken = taken(&recorder);
    assert_eq!(
        (taken.frames, taken.summary.end),
        (72_000, TakeEnd::OutputLost)
    );
}

/// 壊される直前に送られた境を、取りこぼさない。
#[test]
fn an_edge_sent_just_before_the_sender_went_away_is_used() {
    let (mut device, captured) = capture(1, MONO, 1, 480_000);
    let (mut sender, mut cues): (_, Cues) = cues();
    let mut recorder = Recorder::new(captured, shape(), Kept::default());
    sender.send(Cue::Edge(edge(0, false, true, None)));
    for block in 0..150 {
        sender.send(clock(block));
        device.fill(&[0.5; 480], time(block));
    }
    sender.send(Cue::Edge(edge(71_900, true, false, Some(TakeEnd::Asked))));
    drop(sender);
    drop(device);
    assert!(cues.is_released());
    assert_eq!(recorder.step(&mut cues), State::Over);
    let taken = taken(&recorder);
    assert_eq!((taken.frames, taken.summary.end), (71_900, TakeEnd::Asked));
}

/// 境を 1 つ落としたら、そのあとの時計も使わない: 閉じた境を知らないまま、先を書くことになる。
#[test]
fn nothing_after_a_lost_edge_is_believed() {
    let (mut sender, mut cues): (_, Cues) = cues();
    sender.send(Cue::Edge(edge(0, false, true, None)));
    for frame in 1..5_000 {
        sender.send(Cue::Edge(edge(frame, true, true, None)));
    }
    assert!(cues.is_broken());
    for _ in 0..1_000 {
        assert!(cues.pop().is_some());
    }
    sender.send(clock(100));
    let mut last = None;
    while let Some(cue) = cues.pop() {
        last = Some(cue);
    }
    assert!(matches!(last, Some(Cue::Edge(_))), "{last:?}");
}

/// 終わりを聞いたあとで、そこまでの音が届かないまま入力が止まったら、頼みどおりに終わったとは言わない。
#[test]
fn an_input_that_dies_before_the_asked_end_is_reported_as_lost() {
    let mut bench = Bench::new(shape());
    bench.edge(open(0));
    bench.output(0..200);
    bench.edge((96_000, true, false, Some(TakeEnd::Asked)));
    bench.input(0..150);
    bench.assembler.input_ended(0);
    bench.drain();
    assert!(bench.assembler.is_done());
    assert_same(&bench.written, &heard(0..72_000));
    let cut = TakeGap {
        at: 72_000,
        frames: 24_000,
        why: GapReason::Cut,
    };
    assert_eq!(
        (bench.summary().end, bench.gaps()),
        (TakeEnd::InputLost, vec![cut])
    );
}

/// 入力が止まっても、もう届いている音は、出力が確かめるのを待ってから書く。
#[test]
fn sound_that_arrived_before_the_input_died_is_not_thrown_away() {
    let mut bench = Bench::new(shape());
    bench.edge(open(0));
    bench.output(0..121);
    bench.input(0..150);
    bench.assembler.input_ended(0);
    bench.drain();
    assert!(!bench.assembler.is_done());
    assert_eq!(bench.written.len(), 57_600);
    bench.output(121..152);
    bench.drain();
    assert!(bench.assembler.is_done());
    assert_same(&bench.written, &heard(0..72_000));
}

/// 相手がいなくなったこと・境を落としたことは、黙った長さを待たずに、次の 1 回で分かる。
#[test]
fn a_stream_that_went_away_is_noticed_at_once() {
    // (出力が壊された, 境を落とした, 入力が壊された)
    for (gone, broken, unplugged) in [
        (true, false, false),
        (false, true, false),
        (false, false, true),
    ] {
        let (mut device, captured) = capture(1, MONO, 1, 480_000);
        let (mut sender, mut cues): (_, Cues) = cues();
        let mut recorder = Recorder::new(captured, shape(), Kept::default());
        sender.send(Cue::Edge(edge(0, false, true, None)));
        for block in 0..150 {
            sender.send(clock(block));
            device.fill(&[0.5; 480], time(block));
        }
        assert_eq!(recorder.step(&mut cues), State::Rolling);
        if broken {
            for _ in 0..5_000 {
                sender.send(Cue::Edge(edge(71_520, true, true, None)));
            }
        }
        if unplugged {
            sender.send(clock(151));
        }
        let kept = ((!gone).then_some(sender), (!unplugged).then_some(device));
        assert_eq!(recorder.step(&mut cues), State::Over, "{gone} {broken}");
        let end = if unplugged {
            TakeEnd::InputLost
        } else {
            TakeEnd::OutputLost
        };
        assert_eq!(taken(&recorder).summary.end, end);
        drop(kept);
    }
}
