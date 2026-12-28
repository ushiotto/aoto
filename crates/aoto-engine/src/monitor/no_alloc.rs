//! 入力のモニターの受け渡し: 値がそのまま届くこと、時計のずれ、足りない・多すぎるとき。

#![expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "テストの中で作る、小さい数だけ"
)]

use assert_no_alloc::assert_no_alloc;

use super::{monitor, Dial, Ear, Feed, Pace, Shape, Voice, ONE};
use crate::chain::Frame;

const RATE: u32 = 48_000;

fn shape(input_rate: u32, output_rate: u32) -> Shape {
    Shape {
        channels: 2,
        first: 0,
        count: 2,
        input_rate,
        output_rate,
    }
}

/// 2 つのコールバックを、それぞれの時計で呼ぶ台。
struct Bench {
    feed: Feed,
    ear: Ear,
    dial: Dial,
    /// 入力の `n` 番めのフレームの値。
    sound: fn(u64) -> [f32; 2],
    sent: u64,
    out: Vec<Frame>,
    /// いまの速さとブロックになってからの、コールバックの数。
    calls: [u64; 2],
}

impl Bench {
    fn new(shape: Shape, sound: fn(u64) -> [f32; 2]) -> Self {
        let (feed, ear, dial) = monitor(shape);
        Self {
            feed,
            ear,
            dial,
            sound,
            sent: 0,
            out: Vec::new(),
            calls: [0; 2],
        }
    }

    fn hear(&mut self, frames: usize) {
        let data: Vec<f32> = (self.sent..).take(frames).flat_map(self.sound).collect();
        let at = self.sent * 1_000_000_000 / u64::from(RATE);
        self.sent += frames as u64;
        assert_no_alloc(|| self.feed.fill(&data, at));
    }

    fn play(&mut self, frames: usize) {
        let mut block = vec![[9.0; 2]; frames];
        assert_no_alloc(|| {
            self.ear.begin(frames, None);
            // エンジンに渡す長さで、分けて読む。
            for part in block.chunks_mut(100) {
                self.ear.read(part);
            }
        });
        self.out.extend(block);
    }

    /// `seconds` 秒ぶん、入力を `rates[0]` Hz・`blocks[0]` フレーム、出力を `rates[1]` Hz・`blocks[1]` フレームの、本当の時刻で呼ぶ。
    fn run(&mut self, seconds: f64, rates: [f64; 2], blocks: [usize; 2]) {
        // 足していくと、同じはずの時刻が、丸めの違いで前後する。
        let due =
            |calls: [u64; 2], side: usize| (calls[side] * blocks[side] as u64) as f64 / rates[side];
        let end = due(self.calls, 1) + seconds;
        while due(self.calls, 1) < end {
            if due(self.calls, 0) <= due(self.calls, 1) {
                self.hear(blocks[0]);
                self.calls[0] += 1;
            } else {
                self.play(blocks[1]);
                self.calls[1] += 1;
            }
        }
    }

    /// 出た音の、隣どうしの差の最大。
    fn steepest(&self) -> f64 {
        self.steepest_from(0)
    }

    fn steepest_from(&self, start: usize) -> f64 {
        let steps = self.out[start..]
            .windows(2)
            .map(|it| (it[1][0] - it[0][0]).abs());
        steps.fold(0.0, f64::max)
    }
}

/// どの値も違う、数えるための音 (小さい端数まで、f32 で表せる)。
fn counted(n: u64) -> [f32; 2] {
    let n = (n % 100_000) as f32;
    [n / 131_072.0, -n / 262_144.0]
}

/// 100 Hz の正弦波。
fn tone(n: u64) -> [f32; 2] {
    let x = (n as f64 * 100.0 / f64::from(RATE) * std::f64::consts::TAU).sin() as f32;
    [x, x]
}

/// 同じ時計なら、届いた値が 1 ビットも変わらず、順に、1 つも抜けずに出る。
/// (片方がもう片方で割り切れないブロックの組では、はじめの 1、2 秒だけ、列をねらいに合わせるために速さが変わる。)
#[test]
fn on_one_clock_every_value_arrives_untouched_and_in_order() {
    for blocks in [
        [256, 256],
        [64, 512],
        [512, 64],
        [441, 441],
        [1024, 1024],
        [16, 16],
    ] {
        let mut bench = Bench::new(shape(RATE, RATE), counted);
        bench.run(2.0, [48_000.0; 2], blocks);
        // 上げ終わったところから先。
        let start = bench.out.iter().position(|it| it[0] != 0.0).expect("heard") + 48;
        let first = (bench.out[start][0] * 131_072.0).round() as u64;
        for (n, frame) in (first..).zip(&bench.out[start..]) {
            let wanted = counted(n).map(f64::from);
            assert_eq!(*frame, wanted, "{blocks:?} at {n}");
        }
        assert_eq!(
            (bench.dial.underruns(), bench.dial.overruns()),
            (0, 0),
            "{blocks:?}"
        );
        // 列の中の遅れは、2 つのブロックと 3 ms、補間の窓の半分まで。
        let latency = start as u64 - first;
        let most = (blocks[0] + blocks[1] + 148 + 24 + blocks[0].max(blocks[1])) as u64;
        assert!(latency <= most, "{blocks:?}: {latency} > {most}");
    }
}

/// 数だけで回した 1 時間: 列に残った、いちばん多い数と、速さを変えていた割合。
struct Hour {
    most: usize,
    bent: f64,
}

/// 音は計算せず、列の数え方と速さだけを 1 時間ぶん回す。`jitter` は、入力が 1 回ごとに遅れうる、いちばん長いフレーム数。遅れるのは、
/// `rarely` 回に 1 度。
fn an_hour(drift: f64, blocks: [usize; 2], (jitter, rarely): (u64, u64)) -> Hour {
    let mut pace = Pace::new(RATE, RATE);
    let (rate, mut stored, mut fraction) = (48_000.0 * (1.0 + drift), 0usize, 0u64);
    let (mut heard, mut played) = (0u64, 0u64);
    let (mut random, mut late) = (1u64, 0);
    let mut playing = false;
    let (mut least, mut most) = (usize::MAX, 0);
    let mut bent = 0u64;
    while played < 3_600 * 48_000 {
        if heard as f64 / rate * 48_000.0 + late as f64 <= played as f64 {
            stored += blocks[0];
            heard += blocks[0] as u64;
            random = random.wrapping_mul(6_364_136_223_846_793_005) + 1;
            let hit = (random >> 48).is_multiple_of(rarely);
            late = if hit {
                (random >> 32) % (jitter + 1)
            } else {
                0
            };
            continue;
        }
        pace.taken = pace.taken.max(blocks[1]);
        if !playing && stored >= pace.wanted(blocks[0]) {
            stored = pace.wanted(blocks[0]);
            pace.start();
            playing = true;
        }
        if playing {
            let end = fraction + pace.step() * blocks[1] as u64;
            let need = (end >> 32) as usize;
            assert!(stored > need, "{drift} {blocks:?}: ran dry at {played}");
            stored -= need;
            fraction = end % ONE;
            (least, most) = (least.min(stored), most.max(stored));
            pace.watch(stored, blocks[1], blocks[0]);
            bent += u64::from(pace.step() != ONE) * blocks[1] as u64;
            assert!(!pace.is_glutted(stored, blocks[0]));
        }
        played += blocks[1] as u64;
    }
    // 下げきるぶん (1 ms と、補間が先に読むぶん) が、いつも残っている。
    assert!(least >= 50, "{drift} {blocks:?}: only {least} left");
    Hour {
        most,
        bent: bent as f64 / played as f64,
    }
}

/// 1 時間、時計が 150 ppm ずれていても、列は底をつかず、あふれもしない。余計な遅れも、1 ブロック半を超えない。
#[test]
fn an_hour_of_drift_neither_drains_nor_fills_the_ring() {
    for (drift, blocks) in [
        (150e-6, [512, 512]),
        (-150e-6, [512, 512]),
        (150e-6, [512, 128]),
        (-150e-6, [128, 512]),
        (1_000e-6, [480, 512]),
        (-1_000e-6, [480, 512]),
    ] {
        let hour = an_hour(drift, blocks, (0, 1));
        let margin = Pace::new(RATE, RATE).margin;
        let bound = margin + blocks[0] + 2 * blocks[0].max(blocks[1]);
        assert!(hour.most <= bound, "{drift} {blocks:?}: {}", hour.most);
        // 直した量は、ずれた量とつり合う: ずっと速さを変えているのではない。
        let wanted = drift.abs() * 500.0;
        assert!(
            (hour.bent - wanted).abs() < 0.05,
            "{drift} {blocks:?}: {} of the time",
            hour.bent
        );
    }
}

/// 1 時間、時計がずれ、入力が 1 回ごとに 0〜20 フレームか、0〜1 ms 遅れて届いても、1 度も途切れない。
#[test]
fn an_hour_of_jitter_and_drift_never_drops_out() {
    let all = [-1_000, -300, -50, 0, 50, 300, 1_000];
    for blocks in [[512, 128], [128, 128], [128, 512], [480, 512], [441, 512]] {
        for ppm in all {
            for jitter in [(20, 1), (48, 1)] {
                an_hour(f64::from(ppm) * 1e-6, blocks, jitter);
            }
        }
    }
    // ブロックが遅れより短いと、1 度に何ブロックも減る。まれな遅れは、直前に見張っていたあいだの最小にも現れない。
    for blocks in [[16, 16], [32, 32]] {
        for ppm in [-1_000, -50, 1_000] {
            an_hour(f64::from(ppm) * 1e-6, blocks, (48, 997));
        }
    }
}

/// ずれた時計の音でも、つなぎ目がなく、下げ上げもしない。
#[test]
fn a_drifting_clock_is_followed_without_a_step() {
    for drift in [1.001, 0.999] {
        let mut bench = Bench::new(shape(RATE, RATE), tone);
        bench.run(12.0, [48_000.0 * drift, 48_000.0], [128, 128]);
        assert_eq!((bench.dial.underruns(), bench.dial.overruns()), (0, 0));
        // 100 Hz の正弦波が、1 フレームで動く量。
        let steepest = std::f64::consts::TAU * 100.0 / 48_000.0;
        let found = bench.steepest_from(2_400);
        assert!(found < steepest * 1.1, "{found}");
        // 途中で黙っていない: どの 10 ms にも、山がある。
        for part in bench.out[4_800..].as_chunks::<480>().0 {
            assert!(part.iter().any(|it| it[0].abs() > 0.99));
        }
    }
}

/// レートが違っても、高さは変わらない。
#[test]
fn a_device_of_another_rate_is_heard_at_its_own_pitch() {
    for (input, output) in [
        (44_100, 48_000),
        (96_000, 48_000),
        (16_000, 48_000),
        (48_000, 44_100),
    ] {
        let mut bench = Bench::new(shape(input, output), tone);
        bench.run(2.0, [f64::from(input), f64::from(output)], [256, 256]);
        assert_eq!(
            (bench.dial.underruns(), bench.dial.overruns()),
            (0, 0),
            "{input} to {output}"
        );
        let steady = &bench.out[output as usize / 2..];
        let rises = steady
            .windows(2)
            .filter(|it| it[0][0] < 0.0 && it[1][0] >= 0.0);
        // `tone` は 48 kHz で 100 Hz なので、入力のレートでは、その比だけ違う。
        let wanted = 100.0 * f64::from(input) / f64::from(RATE);
        let seconds = steady.len() as f64 / f64::from(output);
        let pitch = rises.count() as f64 / seconds;
        assert!(
            (pitch - wanted).abs() < 1.0,
            "{input} to {output}: {pitch} Hz, not {wanted}"
        );
        let peak = steady.iter().map(|it| it[0].abs()).fold(0.0, f64::max);
        assert!((peak - 1.0).abs() < 0.001, "{input} to {output}: {peak}");
    }
}

/// 入力が止まっても、戻っても、飛びを作らない。1 度を、1 つと数える。
#[test]
fn a_stalled_input_fades_out_and_comes_back_faded_in() {
    let mut bench = Bench::new(shape(RATE, RATE), |_| [1.0, 1.0]);
    bench.run(0.5, [48_000.0; 2], [256, 256]);
    for _ in 0..40 {
        bench.play(256);
    }
    assert_eq!(bench.out.last(), Some(&[0.0; 2]));
    assert_eq!(bench.dial.underruns(), 1);
    bench.calls = [0; 2];
    bench.run(0.5, [48_000.0; 2], [256, 256]);
    assert!(bench
        .out
        .last()
        .is_some_and(|it| (it[0] - 1.0).abs() < 1e-6));
    // 補間の窓が立ち上がるところも含めて、1 フレームに、1 ms で上げきる速さの 2 倍まで。
    assert!(bench.steepest() <= 2.0 / 48.0, "{}", bench.steepest());
    assert_eq!((bench.dial.underruns(), bench.dial.overruns()), (1, 0));
}

/// 出力が止まっているあいだにたまった音は、遅れとして残らない。列があふれて抜けたところを、つないで鳴らすこともない。
#[test]
fn a_stalled_output_drops_what_piled_up() {
    for stalled in [30, 400] {
        let mut bench = Bench::new(shape(RATE, RATE), |_| [1.0, 1.0]);
        bench.run(0.5, [48_000.0; 2], [256, 256]);
        for _ in 0..stalled {
            bench.hear(256);
        }
        bench.calls = [0; 2];
        bench.run(0.5, [48_000.0; 2], [256, 256]);
        assert_eq!((bench.dial.underruns(), bench.dial.overruns()), (0, 1));
        assert!(bench.steepest() <= 2.0 / 48.0, "{}", bench.steepest());
        // 遅れは、鳴り始めと同じに戻る。
        assert!(
            bench.ear.frames.slots() < 1_000,
            "{}",
            bench.ear.frames.slots()
        );
        assert_eq!(bench.ear.voice, Voice::Playing);
    }
}

/// やめるときも、下げてから。そのあとは黙っていて、また頼まれれば鳴る。
#[test]
fn leaving_fades_out_first() {
    let mut bench = Bench::new(shape(RATE, RATE), |_| [1.0, 1.0]);
    bench.run(0.2, [48_000.0; 2], [256, 256]);
    bench.ear.leave();
    assert!(!bench.ear.has_left());
    bench.run(0.1, [48_000.0; 2], [256, 256]);
    assert!(bench.ear.has_left());
    assert_eq!(bench.out.last(), Some(&[0.0; 2]));
    assert!(bench.steepest() <= 2.0 / 48.0);
    assert_eq!((bench.dial.underruns(), bench.dial.overruns()), (0, 0));
    bench.ear.stay();
    bench.run(0.1, [48_000.0; 2], [256, 256]);
    assert!(bench
        .out
        .last()
        .is_some_and(|it| (it[0] - 1.0).abs() < 1e-6));
}

/// 選んだチャンネルだけが、数でない値を除いて届く。1 チャンネルなら、左右に同じ音。
#[test]
fn the_chosen_channels_arrive_without_values_that_are_not_numbers() {
    for (first, count, wanted) in [(1, 2, [0.25, 0.5]), (2, 1, [0.5, 0.5]), (3, 1, [0.0, 0.0])] {
        let (mut feed, mut ear, _) = monitor(Shape {
            channels: 4,
            first,
            count,
            ..shape(RATE, RATE)
        });
        let mut out = vec![[0.0; 2]; 256];
        for broken in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY]
            .iter()
            .cycle()
            .take(9)
        {
            feed.fill(&[9.0, 0.25, 0.5, *broken].repeat(256), 0);
            ear.begin(256, None);
            ear.read(&mut out);
        }
        for (heard, wanted) in out[200].iter().zip(wanted) {
            assert!((heard - wanted).abs() < 1e-6, "{first}/{count}: {heard}");
        }
    }
}

/// 遅れは、両方のデバイスの時刻から測ったもの: 音が、本当に遅れているだけの長さ。
#[test]
fn the_latency_is_the_time_the_sound_took() {
    // 列の外 (デバイスの中) の遅れが、25 ms と、200 ms。
    for outside in [1_180, 9_600] {
        a_latency_is_told(outside);
    }
}

fn a_latency_is_told(outside: u64) {
    let (mut feed, mut ear, dial) = monitor(shape(RATE, RATE));
    let mut out = Vec::new();
    let nanos = |frame: u64| frame * 1_000_000_000 / u64::from(RATE);
    for round in 0..20u64 {
        // 600 フレームめだけが鳴る。
        let data: Vec<f32> = (round * 480..)
            .take(480)
            .flat_map(|n| if n == 4_800 { [1.0; 2] } else { [0.0; 2] })
            .collect();
        feed.fill(&data, nanos(round * 480));
        // 出力の頭は、届いてから `outside` フレームあとに、スピーカーから出る。
        ear.begin(480, Some(nanos(round * 480 + outside)));
        let mut block = vec![[0.0; 2]; 480];
        ear.read(&mut block);
        out.extend(block);
    }
    let came = out.iter().position(|it| it[0] > 0.5).expect("heard") as u64;
    let took = nanos(came + outside - 4_800);
    let said = dial.latency().expect("known").as_nanos() as u64;
    assert!(said.abs_diff(took) < 2_000, "said {said}, took {took}");
    assert_eq!(monitor(shape(RATE, RATE)).2.latency(), None);
}

/// 誰も読んでいないあいだにたまった音は、鳴らさない。初めて読むときも、やめてから、また聞くときも。
#[test]
fn what_came_while_nobody_listened_is_never_played() {
    let mut bench = Bench::new(shape(RATE, RATE), |n| {
        // 途中の 10,000 フレームだけが鳴る。
        let loud = (n < 10_000) || (30_000..40_000).contains(&n);
        [if loud { 1.0 } else { 0.0 }; 2]
    });
    let silent = |out: &[Frame]| out.iter().all(|it| *it == [0.0; 2]);
    for _ in 0..40 {
        bench.hear(250);
    }
    bench.run(0.2, [48_000.0; 2], [250, 250]);
    assert!(silent(&bench.out));
    assert_eq!(bench.ear.voice, Voice::Playing);
    bench.ear.leave();
    bench.run(0.1, [48_000.0; 2], [250, 250]);
    assert!(bench.ear.has_left());
    while bench.sent < 40_000 {
        bench.hear(250);
    }
    bench.ear.stay();
    bench.run(0.2, [48_000.0; 2], [250, 250]);
    assert!(silent(&bench.out));
    assert_eq!(bench.ear.voice, Voice::Playing);
}

/// 入力の側がなくなったら、頼まれなくても、残っているぶんで下げて、やめる。途切れたとは数えない。
#[test]
fn an_input_that_is_gone_is_faded_out_and_left() {
    let mut bench = Bench::new(shape(RATE, RATE), |_| [1.0; 2]);
    bench.run(0.2, [48_000.0; 2], [256, 256]);
    let Bench {
        feed,
        mut ear,
        mut out,
        dial,
        ..
    } = bench;
    drop(feed);
    assert!(!ear.has_left());
    let heard = out.len();
    let mut block = vec![[9.0; 2]; 256];
    ear.begin(256, None);
    ear.read(&mut block);
    out.extend(block);
    assert!(ear.has_left());
    assert!(out[heard][0] > 0.9, "いきなり黙らない");
    let steps = out.windows(2).map(|it| (it[1][0] - it[0][0]).abs());
    assert!(steps.fold(0.0, f64::max) <= 2.0 / 48.0);
    assert_eq!((dial.underruns(), dial.overruns()), (0, 0));
}

/// 途中でブロックの長さが替わっても、つながったまま、途切れるのは多くても 1 度で、そのあとは続く。
#[test]
fn blocks_that_change_their_length_never_click() {
    let mut bench = Bench::new(shape(RATE, RATE), |_| [1.0; 2]);
    let changes = [
        [128, 512],
        [1_024, 64],
        [64, 1_024],
        [480, 512],
        [4_096, 1],
        [256, 256],
    ];
    for (change, blocks) in (1..).zip(changes) {
        bench.calls = [0; 2];
        bench.run(1.0, [48_000.0; 2], blocks);
        assert!(
            bench.dial.underruns() + bench.dial.overruns() <= change,
            "{blocks:?}"
        );
        let last = &bench.out[bench.out.len() - 4_800..];
        assert!(
            last.iter().all(|it| (it[0] - 1.0).abs() < 1e-6),
            "{blocks:?}"
        );
    }
    assert!(bench.steepest() <= 2.0 / 48.0, "{}", bench.steepest());
}
