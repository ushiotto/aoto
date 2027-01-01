//! 合否を決める、2 つめの組。1 つめ ([`Side::Judge`](crate::sounds::Side)) は 4 回使い、中身も見てよいことにしたので、
//! 推定を直す前に作り直した。音の作り方も並びも、ほかの 3 つの組と違う。**推定を直しているあいだは、外した素材を見ない。**

use std::f64::consts::TAU;

use crate::material::{Case, Group, Truth};
use crate::sounds::{whole, Canvas, Clock, Rng};

/// 16 分 16 個の並び: キック、スネア、ハット。`x` は打つ、`o` は弱く打つ。
type Pattern = [&'static str; 3];

const STRAIGHT: [Pattern; 5] = [
    ["x...x...x..xx...", "....x.......x...", ".xxx.xxx.xxx.xxx"],
    ["x...x...x...x...", "....x..o....x...", "..x...x...x...xo"],
    ["x..x....x.......", "....x.......x...", "x...x...x...x..."],
    ["x...x...x.x.x...", "............x...", "o.x.o.x.o.x.o.x."],
    ["x.........x.....", "....x.......x..o", "xxxxxxxxxxxxxxxx"],
];
const HALF: [Pattern; 4] = [
    ["x.........x.....", "........x.......", "x.x.x.xxx.x.x.x."],
    ["x......x........", "........x.......", "x...x...x...x..."],
    ["x.x.............", "........x.....o.", "x.o.x.o.x.o.x.oo"],
    ["x.....x.....x...", "........x.......", "xxx.xxx.xxx.xxx."],
];
const BREAK: [Pattern; 4] = [
    ["x.x.......x..x..", "....x..o.o..x...", "x.x.x.x.x.x.x.x."],
    ["x.....x...x.....", "....x..o....x.o.", "x.xxx.x.x.xxx.x."],
    ["x..x..x...x.....", "....x.......x..o", "x.x.x.x.x.x.x.x."],
    ["x.........xx....", "....x.o.....x...", "xxx.x.x.xxx.x.x."],
];
const BASS: [&str; 5] = [
    "x..x..x...x.x...",
    "..x...x...x...x.",
    "x.xxx.xxx.xxx.xx",
    "x.......x..x....",
    "x...x..xx...x..x",
];

fn triangle(turns: f64) -> f64 {
    4.0 * ((turns - turns.floor()) - 0.5).abs() - 1.0
}

fn saw(turns: f64) -> f64 {
    2.0 * (turns - turns.floor()) - 1.0
}

/// 太鼓の音色: 2 段に落ちるキック、輪の鳴るスネア、値を保つ雑音のハット。
struct Kit {
    low: f64,
    knee: f64,
    long: f64,
    ring: f64,
    grain: usize,
}

impl Kit {
    fn new(rng: &mut Rng) -> Self {
        Self {
            low: rng.between(40.0, 70.0),
            knee: rng.between(0.008, 0.03),
            long: rng.between(0.09, 0.35),
            ring: rng.between(1.2, 2.3),
            grain: rng.pick(&[2, 3, 5]),
        }
    }

    fn kick(&self, on: &mut Canvas, at: f64, level: f64) {
        on.add(at, self.long, |t| {
            let early = t.min(self.knee);
            // はじめの `knee` 秒で、5 倍の高さからまっすぐ落ちる。
            let turns = self.low * (t + 4.0 * (early - early * early / (2.0 * self.knee)));
            let fall = 1.0 - (t / self.long).powi(2);
            level * triangle(turns + 0.25) * fall
        });
    }

    fn snare(&self, on: &mut Canvas, rng: &mut Rng, at: f64, level: f64) {
        let (mut low, mut band) = (0.0, 0.0);
        on.add(at, 0.25, |t| {
            // 共鳴する雑音。
            low += 0.16 * band;
            band += 0.16 * (rng.noise() - low - 0.25 * band);
            let shell = triangle(210.0 * self.ring * t) * triangle(330.0 * t);
            level * (0.9 * band + 0.35 * shell * (-t / 0.03).exp()) * (1.0 - t / 0.25).powi(2)
        });
    }

    fn hat(&self, on: &mut Canvas, rng: &mut Rng, at: f64, level: f64) {
        let (mut held, mut left, mut before) = (0.0, 0_usize, 0.0);
        let length = 0.012 * self.grain as f64;
        on.add(at, length, |t| {
            if left == 0 {
                held = rng.noise();
                left = self.grain;
            }
            left -= 1;
            let edge = held - before;
            before = held;
            0.5 * level * edge * (1.0 - t / length)
        });
    }
}

fn size(pattern: &str, step: usize) -> f64 {
    match pattern.as_bytes()[step % 16] {
        b'x' => 1.0,
        b'o' => 0.35,
        _ => 0.0,
    }
}

fn truth(clock: &Clock, steady: bool) -> Truth {
    // 最後のものは、音の終わりで、拍ではない。
    let (_, beats) = clock.beats().split_last().expect("beats");
    Truth {
        bpm: clock.bpm(),
        beats: beats.to_vec(),
        steady,
    }
}

fn bars_in(seconds: f64, bpm: f64) -> usize {
    whole(seconds * bpm / 240.0).max(1)
}

/// 太鼓。ループは、ちょうどの小節で終わるか、そのあとに無音かこだまが付く。
fn drums(rng: &mut Rng, group: Group) -> (Canvas, Truth) {
    let bpm = match group {
        Group::HalfTime => rng.between(120.0, 180.0),
        Group::Breakbeat => rng.between(85.0, 185.0),
        _ => rng.between(64.0, 196.0),
    };
    let beat = 60.0 / bpm;
    let looped = matches!(group, Group::Loops | Group::TailedLoops);
    let bars = if looped {
        rng.pick(&[1, 2, 2, 4, 4, 8])
    } else {
        bars_in(17.0, bpm)
    };
    let front = match group {
        Group::Front => rng.between(0.1, 2.5),
        Group::Straight => rng.between(0.0, 0.05),
        _ => 0.0,
    };
    let tail = match group {
        Group::TailedLoops => rng.between(0.2, 2.0),
        _ => 0.0,
    };
    let clock = match group {
        Group::Drift => {
            let turns = rng.between(0.4, 1.6);
            Clock::drifting(front, bpm, bars * 4, 0.02, turns, rng.unit())
        }
        _ => Clock::steady(front, bpm, bars * 4),
    };
    let pattern = match group {
        Group::HalfTime => rng.pick(&HALF),
        Group::Breakbeat => rng.pick(&BREAK),
        _ if looped && rng.chance(0.4) => rng.pick(&BREAK),
        _ => rng.pick(&STRAIGHT),
    };
    let swing = match group {
        Group::Swung => rng.between(0.08, 0.32),
        _ => 0.0,
    };
    let length = front + bars as f64 * 4.0 * beat + tail;
    let mut on = Canvas::new(rng.pick(&[44_100, 48_000]), length);
    let kit = Kit::new(rng);
    if group == Group::Front && rng.chance(0.5) {
        // 弱起: 1 拍めの前の、弱い音 2 つ。
        for before in [0.5, 0.25] {
            kit.snare(&mut on, rng, front - before * beat, 0.4);
        }
    }
    let hats = rng.between(0.3, 0.9);
    for step in 0..bars * 16 {
        let late = if step % 2 == 1 { swing } else { 0.0 };
        let at = clock.at((step as f64 + late) / 4.0) + rng.between(0.0, 0.002);
        let [kick, snare, hat] = pattern.map(|line| size(line, step));
        if kick > 0.0 {
            kit.kick(&mut on, at, kick * rng.between(0.8, 1.0));
        }
        if snare > 0.0 {
            let level = snare * rng.between(0.7, 1.0);
            kit.snare(&mut on, rng, at, level);
        }
        if hat > 0.0 {
            kit.hat(&mut on, rng, at, hat * hats);
        }
    }
    if group == Group::TailedLoops && rng.chance(0.5) {
        let back = whole(rng.pick(&[0.5, 0.75, 1.0]) * beat * on.rate);
        for n in back..on.out.len() {
            on.out[n] += 0.4 * on.out[n - back];
        }
    }
    (on, truth(&clock, group != Group::Drift))
}

/// 歪んだ 4 つ打ち: 片側だけ強くつぶした、余韻の長いキック。裏に低音が返るもの、うるさいループが重なるものがある。
fn hard(rng: &mut Rng) -> (Canvas, Truth) {
    let bpm = rng.between(150.0, 220.0);
    let beat = 60.0 / bpm;
    let bars = bars_in(17.0, bpm);
    let clock = Clock::steady(0.0, bpm, bars * 4);
    let mut on = Canvas::new(rng.pick(&[44_100, 48_000]), bars as f64 * 4.0 * beat);
    let low = rng.between(42.0, 62.0);
    let (drop, hold) = (rng.between(0.02, 0.06), rng.between(0.5, 1.0));
    let reverse = rng.chance(0.4);
    for at in clock.beats() {
        on.add(*at, beat * hold, |t| {
            let early = t.min(drop);
            let turns = low * (t + 7.0 * (early - early * early / (2.0 * drop)));
            triangle(turns + 0.25) * (1.0 - 0.6 * t / (beat * hold))
        });
        if reverse {
            // 拍の裏で、ふくらんで返る低音。
            let length = beat * 0.5;
            on.add(at + length, length, |t| {
                0.6 * saw(low * 2.0 * t) * t / length
            });
        }
    }
    let (up, down) = (rng.ratio(2.0, 25.0), rng.ratio(1.0, 8.0));
    for x in &mut on.out {
        let driven = if *x > 0.0 { *x * up } else { *x * down };
        *x = driven / (1.0 + driven.abs());
    }
    if rng.chance(0.6) {
        // 1 小節でくり返す、きしむ音。
        let level = rng.between(0.2, 1.0);
        let notes: Vec<(f64, f64)> = (0..8)
            .map(|_| {
                let size = if rng.chance(0.7) { level } else { 0.0 };
                (size, rng.ratio(150.0, 1_500.0))
            })
            .collect();
        for eighth in 0..bars * 8 {
            let (size, hz) = notes[eighth % 8];
            on.add(eighth as f64 * beat / 2.0, beat / 2.0, |t| {
                let rough = saw(hz * t) * saw(hz * 1.414 * t);
                size * (rough + 0.4 * rng.noise())
            });
        }
        on.clip(rng.between(0.8, 2.0));
    }
    (on, truth(&clock, true))
}

fn bass(rng: &mut Rng) -> (Canvas, Truth) {
    let bpm = rng.between(70.0, 180.0);
    let beat = 60.0 / bpm;
    let bars = bars_in(17.0, bpm);
    let clock = Clock::steady(0.0, bpm, bars * 4);
    let mut on = Canvas::new(44_100, bars as f64 * 4.0 * beat);
    let line = rng.pick(&BASS);
    let steps: Vec<f64> = (0..16).map(|_| rng.pick(&[1.0, 1.0, 1.2, 1.5])).collect();
    let (root, soft) = (rng.between(38.0, 75.0), rng.between(0.003, 0.02));
    let hold = rng.between(0.2, 0.45) * beat;
    for step in (0..bars * 16).filter(|step| size(line, *step) > 0.0) {
        let hz = root * steps[step % 16];
        let mut dull = 0.0;
        on.add(step as f64 * beat / 4.0, hold, |t| {
            dull += (0.03 + 0.2 * (-t / 0.06).exp()) * (saw(hz * t) - dull);
            dull * (t / soft).min(1.0) * ((hold - t) / 0.015).clamp(0.0, 1.0)
        });
    }
    (on, truth(&clock, true))
}

/// 伸びる和音: 幅の動く矩形波が、だんだん近づくように立ち上がる。
fn pads(rng: &mut Rng) -> (Canvas, Truth) {
    let bpm = rng.between(66.0, 150.0);
    let beat = 60.0 / bpm;
    let bars = bars_in(20.0, bpm).max(4);
    let clock = Clock::steady(0.0, bpm, bars * 4);
    let mut on = Canvas::new(44_100, bars as f64 * 4.0 * beat);
    let swell = rng.between(0.02, 0.15);
    let every = rng.pick(&[2_usize, 4]);
    let roots: Vec<f64> = (0..4).map(|_| rng.between(110.0, 260.0)).collect();
    for start in (0..bars * 4).step_by(every) {
        let root = roots[start / every % 4];
        let length = every as f64 * beat;
        for (ratio, from) in [(1.0, 0.0), (1.2, 0.3), (1.5, 0.6)] {
            on.add(start as f64 * beat, length + 0.2, |t| {
                let wide = 0.5 + 0.3 * (TAU * (0.7 * t + from)).sin();
                let turns = root * ratio * t + from;
                let pulse = if turns - turns.floor() < wide {
                    1.0
                } else {
                    -1.0
                };
                let size = 1.0 - (-t / swell).exp();
                pulse * size * ((length + 0.2 - t) / 0.2).clamp(0.0, 1.0)
            });
        }
    }
    // 角を丸める。
    let mut dull = 0.0;
    for x in &mut on.out {
        dull += 0.15 * (*x - dull);
        *x = dull;
    }
    (on, truth(&clock, true))
}

/// こすり続ける弦のような音。近い弦どうしがうなる。
fn drone(rng: &mut Rng) -> Canvas {
    let mut on = Canvas::new(44_100, 15.0);
    let root = rng.between(55.0, 180.0);
    let strings = rng.pick(&[2_usize, 3, 4]);
    for _ in 0..strings {
        let hz = root * rng.pick(&[1.0, 1.0, 1.5, 2.0]) + rng.between(-3.0, 3.0);
        let (from, slow) = (rng.unit(), rng.between(0.03, 0.2));
        on.add(0.0, 15.0, |t| {
            let bow = 1.0 + 0.3 * (TAU * (slow * t + from)).sin();
            bow * (saw(hz * t + from) + 0.1 * rng.noise())
        });
    }
    on
}

/// 雑音: ゆっくり明るさの変わる風。
fn noise(rng: &mut Rng) -> Canvas {
    let mut on = Canvas::new(44_100, 15.0);
    let (slow, from, mut dull) = (rng.between(0.05, 0.3), rng.unit(), 0.0);
    on.add(0.0, 15.0, |t| {
        let share = 0.2 + 0.15 * (TAU * (slow * t + from)).sin();
        dull += share * (rng.noise() - dull);
        dull
    });
    on
}

/// 話し声に似せたもの: 長さも間もばらばらの、声の帯のこもった音。
fn speech(rng: &mut Rng) -> Canvas {
    let mut on = Canvas::new(44_100, 15.0);
    let mut at = rng.between(0.0, 0.4);
    while at < 14.5 {
        let length = rng.between(0.06, 0.32);
        let (voice, glide) = (rng.between(95.0, 230.0), rng.between(-40.0, 40.0));
        let (vowel, level) = (rng.between(400.0, 1_400.0), rng.between(0.4, 1.0));
        on.add(at, length, |t| {
            let turns = voice * t + glide * t * t;
            let puff = (-(turns - turns.floor()) * 5.0).exp();
            let edge = (TAU * t / length / 2.0).sin();
            level * edge * (puff * (TAU * vowel * t).sin() + 0.05 * rng.noise())
        });
        let gap = if rng.chance(0.2) { 0.7 } else { 0.12 };
        at += length + rng.between(0.02, gap);
    }
    on
}

/// 間隔に決まりのない打音。
fn scatter(rng: &mut Rng) -> Canvas {
    let mut on = Canvas::new(48_000, 15.0);
    let kit = Kit::new(rng);
    let mean = rng.between(0.2, 0.7);
    let mut at = rng.unit();
    while at < 14.5 {
        let level = rng.between(0.3, 1.0);
        match rng.pick(&[0, 0, 1, 2]) {
            0 => kit.kick(&mut on, at, level),
            1 => kit.snare(&mut on, rng, at, level),
            _ => kit.hat(&mut on, rng, at, level),
        }
        // 待つ時間が前と関わりのない並び。
        at += 0.05 - mean * rng.unit().max(1e-6).ln();
    }
    on
}

pub fn case(group: Group, number: u64) -> Case {
    let mut rng = Rng::new(0xA2_0000_0000 + group as u64 * 7_368_787 + number);
    let rng = &mut rng;
    let beaten = |(on, truth)| (on, Some(truth));
    let (mut on, truth) = match group {
        Group::Hard => beaten(hard(rng)),
        Group::Bass => beaten(bass(rng)),
        Group::Pads => beaten(pads(rng)),
        Group::Noise => (noise(rng), None),
        Group::Drone => (drone(rng), None),
        Group::Speech => (speech(rng), None),
        Group::Scatter => (scatter(rng), None),
        _ => beaten(drums(rng, group)),
    };
    on.scale_to(0.8);
    on.floor(rng, 1e-4);
    Case {
        name: format!("second {group:?} {number}"),
        rate: on.hz,
        samples: on.out,
        truth,
    }
}
