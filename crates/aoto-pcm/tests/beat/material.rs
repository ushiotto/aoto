//! 拍の推定を測るための素材。組ごとに、種から 1 つ作る。答え (拍の時刻) は、作るときに決まっている。
//!
//! [`Side::Tune`] は、作るときに見てよい組。[`Side::Judge`] は合否を決める組で、音も並びも別。

use super::sounds::{bass, chord, pitch, whole, Canvas, Clock, Kit, Rng, Side};

/// 素材の種類。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Group {
    Straight,
    HalfTime,
    Breakbeat,
    /// 歪ませて切った四つ打ち (150〜220 BPM) と、その上のうるさい雑音のループ。
    Hard,
    Swung,
    Bass,
    Pads,
    /// 太鼓の、テンポが ±2 % ゆれるもの。
    Drift,
    /// ちょうど 1・2・4・8 小節。
    Loops,
    /// 小節ちょうどのループの後ろに、無音か響きが残っているもの。
    TailedLoops,
    /// 太鼓の前に、無音か弱起があるもの。
    Front,
    Noise,
    Drone,
    Speech,
    /// 拍のない、ばらばらの打音。
    Scatter,
}

/// 作った素材の、本当の答え。
pub struct Truth {
    pub bpm: f64,
    /// 拍の時刻 (秒)。はじめのものが、1 小節めの頭。
    pub beats: Vec<f64>,
    /// テンポがゆれない。
    pub steady: bool,
}

pub struct Case {
    pub name: String,
    pub rate: u32,
    pub samples: Vec<f64>,
    /// 拍のないものには、ない。
    pub truth: Option<Truth>,
}

/// 16 分音符 16 個の、太鼓の並び (キック、スネア、ハット)。`x` は打つ、`o` は弱く打つ。
type Pattern = [&'static str; 3];

const STRAIGHT: [&[Pattern]; 2] = [
    &[
        ["x...x...x...x...", "....x.......x...", "..x...x...x...x."],
        ["x.......x.......", "....x.......x...", "x.x.x.x.x.x.x.x."],
        ["x...x...x...x...", "................", "xoxoxoxoxoxoxoxo"],
        ["x.....x.x.......", "....x.......x...", "x.x.x.x.x.x.x.x."],
    ],
    &[
        ["x...x...x...x...", "....x.......x..o", "x.xxx.xxx.xxx.xx"],
        ["x.......x.x.....", "....x.......x...", "x...x...x...x..."],
        ["x...x...x...x.o.", "....x.......x...", "..x...x...x..ox."],
        ["x..x....x.......", "....x.......x...", "xoxoxoxoxoxoxoxo"],
        ["x...x...x...x...", "o......o......o.", "..x...x...x...x."],
    ],
];

const HALF_TIME: [&[Pattern]; 2] = [
    &[
        ["x...............", "........x.......", "x.x.x.x.x.x.x.x."],
        ["x.....x.........", "........x.......", "x...x...x...x..."],
        ["x.........x.....", "........x.......", "xoxoxoxoxoxoxoxo"],
    ],
    &[
        ["x..x............", "........x.......", "x.x.x.x.x.xxx.x."],
        ["x.............x.", "........x.......", "x...x.x.x...x.x."],
        ["x.....x...x.....", "........x....o..", "x.x.x.x.x.x.x.x."],
    ],
];

const BREAKS: [&[Pattern]; 2] = [
    &[
        ["x.x.......xx....", "....x..o.o..x..o", "x.x.x.x.x.x.x.x."],
        ["x.........x.....", "....x.......x...", "x.x.x.x.x.x.x.x."],
        ["x..x......x.....", "....x..o....x...", "xoxoxoxoxoxoxoxo"],
    ],
    &[
        ["x.x...x...x..x..", "....x..o.o..x...", "x.x.x.x.x.x.x.x."],
        ["x......x..x.....", "....x.......x..o", "xoxxxoxxxoxxxoxx"],
        ["x.x.......x.....", "....x....o..x.o.", "x...x...x...x..."],
        ["x.....x..xx.....", "....x.......x...", "x.x.x.x.x.xxx.x."],
    ],
];

impl Side {
    const fn of<T: Copy>(self, banks: [T; 2]) -> T {
        match self {
            Self::Tune => banks[0],
            Self::Judge => banks[1],
        }
    }

    /// 組ごとに重ならない種。
    const fn seed(self, group: Group, number: u64) -> u64 {
        self.of([1_000_000, 7_000_000]) + group as u64 * 10_000 + number
    }
}

/// 太鼓を、`beats` 拍ぶん打つ。`swing` は、16 分 2 つの組の中での、後ろの場所 (0.5 でまっすぐ)。
fn drums(
    on: &mut Canvas,
    (side, rng): (Side, &mut Rng),
    clock: &Clock,
    beats: usize,
    pattern: &Pattern,
    swing: f64,
) {
    let kit = Kit::new(side, rng);
    // 半分の素材では、手で叩いたように少しずれる。
    let loose = if rng.chance(0.5) { 0.004 } else { 0.0 };
    for step in 0..beats * 4 {
        let pair = (step / 2) as f64 * 0.5;
        let beat = pair + if step % 2 == 1 { 0.5 * swing } else { 0.0 };
        for (voice, line) in pattern.iter().enumerate() {
            let force = match line.as_bytes()[step % 16] {
                b'x' => 1.0,
                b'o' => 0.4,
                _ => continue,
            };
            let at = (clock.at(beat) + loose * rng.noise()).max(0.0);
            let level = force * rng.between(0.8, 1.0);
            match voice {
                0 => kit.kick(on, rng, at, 0.9 * level),
                1 => kit.snare(on, rng, at, 0.7 * level),
                _ => kit.hat(on, rng, at, 0.5 * level),
            }
        }
    }
}

const RATES: [u32; 3] = [22_050, 24_000, 32_000];

/// `seconds` を超えない、いちばん多い小節の拍の数。
fn bars_in(seconds: f64, bpm: f64) -> usize {
    4 * whole(seconds * bpm / 240.0).max(2)
}

fn steady(clock: &Clock, bpm: f64) -> Truth {
    let mut beats = clock.beats().to_vec();
    beats.pop();
    Truth {
        bpm,
        beats,
        steady: true,
    }
}

fn beaten(side: Side, group: Group, rng: &mut Rng) -> (Canvas, Option<Truth>, String) {
    let bpm = rng.ratio(60.0, 200.0);
    let beats = bars_in(rng.between(10.0, 24.0), bpm);
    let rate = rng.pick(&RATES);
    let bank = match group {
        Group::HalfTime => side.of(HALF_TIME),
        Group::Breakbeat => side.of(BREAKS),
        _ => side.of(STRAIGHT),
    };
    let pattern = rng.pick(bank);
    let quiet = (group == Group::Front).then(|| rng.between(0.15, 2.5));
    let clock = if group == Group::Drift {
        let (turns, from) = (rng.between(0.5, 2.0), rng.unit());
        Clock::drifting(0.0, bpm, beats, 0.02, turns, from)
    } else {
        Clock::steady(quiet.unwrap_or(0.0), bpm, beats)
    };
    let mut on = Canvas::new(rate, clock.at(beats as f64) + rng.between(0.0, 0.7));
    let swing = if group == Group::Swung {
        rng.between(0.56, 0.67)
    } else {
        0.5
    };
    drums(&mut on, (side, rng), &clock, beats, &pattern, swing);
    let mut said = format!("{bpm:.2} BPM {pattern:?} swing {swing:.2}");
    if let Some(quiet) = quiet {
        // 弱起: 1 小節めの頭の前の、入るだけの 16 分か 8 分。
        let step = rng.pick(&[0.25, 0.5]);
        let kit = Kit::new(side, rng);
        let hits = if rng.chance(0.6) { 3 } else { 0 };
        for n in 1..=hits {
            let at = quiet - f64::from(n) * step * 60.0 / bpm;
            if at >= 0.0 {
                kit.snare(&mut on, rng, at, 0.5);
            }
        }
        said = format!("{said}, 1 at {quiet:.3} s, pickup {hits} x {step}");
    }
    on.scale_to(0.9);
    let truth = if group == Group::Drift {
        Truth {
            steady: false,
            ..steady(&clock, clock.bpm())
        }
    } else {
        steady(&clock, bpm)
    };
    (on, Some(truth), said)
}

/// 歪んだ四つ打ちと、うるさいループ。
fn hard(side: Side, rng: &mut Rng) -> (Canvas, Option<Truth>, String) {
    let bpm = rng.ratio(150.0, 220.0);
    let beats = bars_in(rng.between(10.0, 20.0), bpm);
    let clock = Clock::steady(0.0, bpm, beats);
    let beat = 60.0 / bpm;
    let mut on = Canvas::new(rng.pick(&RATES), beats as f64 * beat);
    let low = rng.between(44.0, 62.0);
    let drive = rng.between(3.0, 20.0);
    let tail = rng.between(0.8, 1.0) * beat;
    for n in 0..beats {
        on.add(clock.at(n as f64), tail, |t| match side {
            Side::Tune => {
                let phase = low * t + 200.0 * 0.025 * (1.0 - (-t / 0.025).exp());
                let wave = (std::f64::consts::TAU * phase).sin();
                0.9 * (drive * wave * (-t / (0.5 * beat)).exp()).tanh()
            }
            // 短い打音のあとに、高さのある、四角く切れた尾。
            Side::Judge => {
                let phase = low * t + 320.0 * 0.012 * (1.0 - (-t / 0.012).exp());
                let wave = (std::f64::consts::TAU * phase).sin();
                let gap = if t > 0.22 * beat && t < 0.3 * beat {
                    0.3
                } else {
                    1.0
                };
                (drive * wave).clamp(-0.85, 0.85) * gap
            }
        });
    }
    // 上の雑音: 16 分 16 個の、開け閉めの並びが、くり返す。
    let noisy = rng.chance(0.75);
    if noisy {
        let gates: Vec<f64> = (0..16)
            .map(|n| match side {
                Side::Tune if n % 4 == 2 => 1.0,
                Side::Tune => rng.pick(&[0.0, 0.3, 0.6]),
                Side::Judge => rng.pick(&[0.1, 0.1, 0.5, 1.0]),
            })
            .collect();
        let level = rng.between(0.3, 0.8);
        let (buzz, step) = (rng.between(300.0, 2_500.0), beat / 4.0);
        let mut before = 0.0;
        on.add(0.0, beats as f64 * beat, |t| {
            let gate = gates[whole(t / step) % 16];
            let now = rng.noise();
            let wave = match side {
                Side::Tune => 0.6 * (now - before),
                Side::Judge => now * (std::f64::consts::TAU * buzz * t).sin().signum(),
            };
            before = now;
            level * gate * wave
        });
    }
    let push = rng.between(1.0, 2.5);
    on.clip(push);
    let said = format!("{bpm:.2} BPM drive {drive:.1} push {push:.1} noisy {noisy}");
    (on, Some(steady(&clock, bpm)), said)
}

/// 低い音だけの並び。
fn bass_line(side: Side, rng: &mut Rng) -> (Canvas, Option<Truth>, String) {
    const LINES: [&[&str; 3]; 2] = [
        &["x.x.x.x.x.x.x.x.", "x..x..x.x..x..x.", "x...x...x...x..."],
        &["x.xxx.xxx.xxx.xx", "x.....x.x...x...", "x..x..x...x.x.x."],
    ];
    let bpm = rng.ratio(60.0, 200.0);
    let beats = bars_in(rng.between(12.0, 24.0), bpm);
    let clock = Clock::steady(0.0, bpm, beats);
    let mut on = Canvas::new(rng.pick(&RATES), clock.at(beats as f64));
    let line = rng.pick(side.of([LINES[0].as_slice(), LINES[1].as_slice()]));
    let notes: Vec<i32> = (0..16).map(|_| rng.pick(&[0, 0, 3, 5, 7, 12])).collect();
    let soft = rng.between(0.003, 0.02);
    for step in (0..beats * 4).filter(|step| line.as_bytes()[step % 16] == b'x') {
        let next = (step + 1..step + 17).find(|next| line.as_bytes()[next % 16] == b'x');
        let length = (next.expect("the line repeats") - step) as f64 * 15.0 / bpm;
        let hz = pitch(notes[step % 16]);
        let at = clock.at(step as f64 / 4.0);
        bass(&mut on, side, at, length * 0.9, hz, soft);
    }
    on.scale_to(0.8);
    let said = format!("{bpm:.2} BPM {line} soft {soft:.3}");
    (on, Some(steady(&clock, bpm)), said)
}

/// 和音だけ。1・2・4 拍ごとに替わる。
fn pads(side: Side, rng: &mut Rng) -> (Canvas, Option<Truth>, String) {
    const CHORDS: [[i32; 3]; 5] = [
        [12, 15, 19],
        [8, 12, 15],
        [10, 14, 17],
        [5, 12, 20],
        [7, 14, 22],
    ];
    let bpm = rng.ratio(60.0, 200.0);
    let beats = bars_in(rng.between(16.0, 30.0), bpm);
    let clock = Clock::steady(0.0, bpm, beats);
    let mut on = Canvas::new(rng.pick(&RATES), clock.at(beats as f64));
    let every = rng.pick(&[1_usize, 2, 4]);
    let swell = match side {
        Side::Tune => rng.between(0.02, 0.15),
        Side::Judge => rng.between(0.03, 0.25),
    };
    for beat in (0..beats).step_by(every) {
        let notes = rng.pick(&CHORDS).map(|steps| pitch(steps + 12));
        let length = every as f64 * 60.0 / bpm;
        let at = clock.at(beat as f64);
        chord(&mut on, side, at, length, &notes, swell);
    }
    on.scale_to(0.6);
    let said = format!("{bpm:.2} BPM every {every} swell {swell:.3}");
    (on, Some(steady(&clock, bpm)), said)
}

/// 小節ちょうどに切ったループ。`tailed` なら、後ろに無音か響きが残る。
fn loops(side: Side, rng: &mut Rng, tailed: bool) -> (Canvas, Option<Truth>, String) {
    let bpm = rng.ratio(60.0, 200.0);
    let bars = rng.pick(&[1_usize, 2, 4, 8]);
    let clock = Clock::steady(0.0, bpm, bars * 4);
    let end = clock.at((bars * 4) as f64);
    let extra = if tailed { rng.between(0.1, 2.5) } else { 0.0 };
    let mut on = Canvas::new(rng.pick(&RATES), end + extra);
    let banks = [side.of(STRAIGHT), side.of(BREAKS)];
    let bank = rng.pick(&banks);
    let pattern = rng.pick(bank);
    drums(&mut on, (side, rng), &clock, bars * 4, &pattern, 0.5);
    let echo = tailed && rng.chance(0.5);
    if echo {
        // 付点 8 分のこだま: 終わりのあとにも、打音が続く。
        let delay = whole(45.0 / bpm * on.rate);
        for n in delay..on.out.len() {
            on.out[n] += 0.5 * on.out[n - delay];
        }
    }
    on.scale_to(0.9);
    let said = format!("{bpm:.2} BPM {bars} bars + {extra:.3} s, echo {echo}, {pattern:?}");
    (on, Some(steady(&clock, bpm)), said)
}

fn noise(side: Side, rng: &mut Rng) -> Canvas {
    let mut on = Canvas::new(rng.pick(&RATES), rng.between(8.0, 24.0));
    let hold = rng.between(0.0, 0.97);
    let slow = rng.between(0.05, 0.4);
    let length = on.seconds();
    let mut now = 0.0;
    on.add(0.0, length, |t| {
        now = hold * now + (1.0 - hold) * rng.noise();
        match side {
            Side::Tune => now,
            // 大きさが、ゆっくり動く雑音 (風、波)。
            Side::Judge => now * (1.0 + 0.7 * (std::f64::consts::TAU * slow * t).sin()),
        }
    });
    on.scale_to(0.7);
    on
}

fn drone(side: Side, rng: &mut Rng) -> Canvas {
    let mut on = Canvas::new(rng.pick(&RATES), rng.between(8.0, 24.0));
    let length = on.seconds();
    let root = rng.pick(&[0, 3, 7, 12]);
    let notes = [0, 7, 12].map(|steps| pitch(root + steps));
    chord(&mut on, side, 0.0, length, &notes, 1.0);
    on.floor(rng, 0.001);
    on.scale_to(0.6);
    on
}

/// 話し声のような音: 長さも間もばらばらの音節。
fn speech(side: Side, rng: &mut Rng) -> Canvas {
    let mut on = Canvas::new(rng.pick(&RATES), rng.between(10.0, 24.0));
    let end = on.seconds();
    let voice = rng.between(90.0, 220.0);
    let mut at = rng.between(0.0, 0.4);
    while at < end {
        let length = rng.between(0.07, 0.32);
        let (hz, level) = (voice * rng.between(0.85, 1.2), rng.between(0.3, 1.0));
        if rng.chance(0.35) {
            let hiss = rng.between(0.03, 0.09);
            on.add(at, hiss, |t| {
                0.3 * level * rng.noise() * (1.0 - t / hiss) * (t / 0.01).min(1.0)
            });
            at += hiss * 0.8;
        }
        let formant = rng.between(3.0, 8.0);
        on.add(at, length, |t| {
            let hz = match side {
                Side::Tune => hz,
                Side::Judge => hz * (1.0 - 0.15 * t / length),
            };
            let wave = (1..=10_u32).map(|n| {
                let n = f64::from(n);
                let loud = 1.0 / (1.0 + (n - formant).powi(2));
                loud * (std::f64::consts::TAU * hz * n * t).sin()
            });
            let arch = (std::f64::consts::PI * t / length).sin();
            level * wave.sum::<f64>() * arch
        });
        at += length + rng.between(0.0, 0.09);
        if rng.chance(0.12) {
            at += rng.between(0.2, 0.9);
        }
    }
    on.scale_to(0.8);
    on
}

/// 拍のない打音 (皿を洗う、歩き回る)。
fn scatter(side: Side, rng: &mut Rng) -> Canvas {
    let mut on = Canvas::new(rng.pick(&RATES), rng.between(10.0, 24.0));
    let (end, often) = (on.seconds(), rng.between(1.0, 5.0));
    let mut at = 0.0;
    while at < end {
        let kit = Kit::new(side, rng);
        let level = rng.between(0.2, 1.0);
        match rng.pick(&[0, 1, 2]) {
            0 => kit.kick(&mut on, rng, at, level),
            1 => kit.snare(&mut on, rng, at, level),
            _ => kit.hat(&mut on, rng, at, level),
        }
        // 間の長さは指数分布: 次がいつ来るかは、前から分からない。
        at += 0.05 - (1.0 - rng.unit()).ln() / often;
    }
    on.scale_to(0.9);
    on
}

/// `side` の組の、`group` の `number` 番め。
pub fn case(side: Side, group: Group, number: u64) -> Case {
    let mut rng = Rng::new(side.seed(group, number));
    let rng = &mut rng;
    let beatless = |on: Canvas| (on, None, String::new());
    let (mut on, truth, said) = match group {
        Group::Hard => hard(side, rng),
        Group::Bass => bass_line(side, rng),
        Group::Pads => pads(side, rng),
        Group::Loops | Group::TailedLoops => loops(side, rng, group == Group::TailedLoops),
        Group::Noise => beatless(noise(side, rng)),
        Group::Drone => beatless(drone(side, rng)),
        Group::Speech => beatless(speech(side, rng)),
        Group::Scatter => beatless(scatter(side, rng)),
        Group::Straight
        | Group::HalfTime
        | Group::Breakbeat
        | Group::Swung
        | Group::Drift
        | Group::Front => beaten(side, group, rng),
    };
    on.floor(rng, 1e-4);
    Case {
        name: format!("{side:?} {group:?} {number}: {said}"),
        rate: on.hz,
        samples: on.out,
        truth,
    }
}
