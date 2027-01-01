//! 拍の推定を測るための素材の、部品: 決まった乱数、拍の時計、音を足す台紙。
//!
//! 素材はどれも、ここで計算して作ったもの。本物の音楽ではない。

use std::f64::consts::TAU;

/// 毎回同じ乱数。
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        // 近い種でも、はじめから違う並びにする。
        let mut own = Self(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        for _ in 0..8 {
            own.unit();
        }
        own
    }

    /// 0 以上 1 未満。
    pub fn unit(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        f64::from(u32::try_from(self.0 >> 40).expect("24 bits")) / f64::from(1_u32 << 24)
    }

    pub fn between(&mut self, low: f64, high: f64) -> f64 {
        low + (high - low) * self.unit()
    }

    /// 比が一様になるように選ぶ (テンポのため)。
    pub fn ratio(&mut self, low: f64, high: f64) -> f64 {
        low * (high / low).powf(self.unit())
    }

    pub fn chance(&mut self, part: f64) -> bool {
        self.unit() < part
    }

    pub fn pick<T: Copy>(&mut self, from: &[T]) -> T {
        from[whole(self.unit() * from.len() as f64)]
    }

    /// -1 以上 1 未満。
    pub fn noise(&mut self) -> f64 {
        2.0 * self.unit() - 1.0
    }
}

/// 0 以上の数の、整数のところ。
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "素材の長さと番号は、0 以上で小さい"
)]
pub fn whole(x: f64) -> usize {
    x as usize
}

/// 拍の時刻 (秒)。拍 0 は 1 小節めの頭。前後の拍 (弱起) は、端のテンポのまま延ばす。
pub struct Clock {
    beats: Vec<f64>,
}

impl Clock {
    /// `start` 秒から、`bpm` のまま。
    pub fn steady(start: f64, bpm: f64, beats: usize) -> Self {
        let beat = |n: usize| start + n as f64 * 60.0 / bpm;
        Self {
            beats: (0..=beats).map(beat).collect(),
        }
    }

    /// テンポが、`bpm` のまわりで `depth` の割合だけ、`turns` 回ゆれる。
    pub fn drifting(start: f64, bpm: f64, beats: usize, depth: f64, turns: f64, from: f64) -> Self {
        let mut now = start;
        let mut times = vec![now];
        for n in 0..beats {
            let along = n as f64 / beats as f64;
            now += 60.0 / (bpm * (1.0 + depth * (TAU * (turns * along + from)).sin()));
            times.push(now);
        }
        Self { beats: times }
    }

    pub fn at(&self, beat: f64) -> f64 {
        let last = self.beats.len() - 2;
        let edge = beat.floor().clamp(0.0, last as f64);
        let n = whole(edge);
        self.beats[n] + (beat - edge) * (self.beats[n + 1] - self.beats[n])
    }

    /// すべての拍の時刻。
    pub fn beats(&self) -> &[f64] {
        &self.beats
    }

    /// 平均のテンポ。
    pub fn bpm(&self) -> f64 {
        let length = self.beats[self.beats.len() - 1] - self.beats[0];
        (self.beats.len() - 1) as f64 * 60.0 / length
    }
}

/// 音を足していくところ (モノラル)。
pub struct Canvas {
    pub rate: f64,
    pub hz: u32,
    pub out: Vec<f64>,
}

impl Canvas {
    pub fn new(rate: u32, seconds: f64) -> Self {
        let hz = rate;
        let rate = f64::from(rate);
        Self {
            rate,
            hz,
            out: vec![0.0; whole((seconds * rate).round())],
        }
    }

    pub fn seconds(&self) -> f64 {
        self.out.len() as f64 / self.rate
    }

    /// `at` 秒から `length` 秒、`wave` (はじめからの秒 → 値) を足す。端からはみ出すぶんは、捨てる。
    pub fn add(&mut self, at: f64, length: f64, mut wave: impl FnMut(f64) -> f64) {
        let first = whole((at * self.rate).ceil().max(0.0));
        let last = whole(((at + length) * self.rate).ceil().max(0.0));
        let last = last.min(self.out.len());
        for n in first..last {
            self.out[n] += wave(n as f64 / self.rate - at);
        }
    }

    /// いちばん大きいところを `peak` にする。
    pub fn scale_to(&mut self, peak: f64) {
        let most = self.out.iter().fold(0.0_f64, |most, x| most.max(x.abs()));
        if most > 0.0 {
            for x in &mut self.out {
                *x *= peak / most;
            }
        }
    }

    /// `drive` 倍にして、±1 で切る。
    pub fn clip(&mut self, drive: f64) {
        for x in &mut self.out {
            *x = (*x * drive).clamp(-1.0, 1.0);
        }
    }

    /// ごく小さい雑音の床。
    pub fn floor(&mut self, rng: &mut Rng, level: f64) {
        for x in &mut self.out {
            *x += level * rng.noise();
        }
    }
}

/// どちらの組の音か。2 つの組は、種だけでなく、音の作り方も並びも違う。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    /// 作るときに見てよい組。
    Tune,
    /// 合否を決める組。
    Judge,
}

/// 1 つの素材を通して同じ、太鼓の音色。
pub struct Kit {
    side: Side,
    low: f64,
    ring: f64,
    bright: f64,
}

impl Kit {
    pub fn new(side: Side, rng: &mut Rng) -> Self {
        Self {
            side,
            low: rng.between(42.0, 65.0),
            ring: rng.between(0.06, 0.22),
            bright: rng.between(0.6, 1.4),
        }
    }

    pub fn kick(&self, on: &mut Canvas, rng: &mut Rng, at: f64, level: f64) {
        let Self {
            low, ring, bright, ..
        } = *self;
        match self.side {
            Side::Tune => on.add(at, ring * 6.0, |t| {
                let phase = low * t + 180.0 * bright * 0.02 * (1.0 - (-t / 0.02).exp());
                level * (TAU * phase).sin() * (-t / ring).exp()
            }),
            Side::Judge => on.add(at, ring * 5.0, |t| {
                let phase = low * t + 250.0 * bright * 0.01 * (1.0 + t / 0.01).ln();
                let corner = 2.0 * (2.0 * (phase - phase.floor()) - 1.0).abs() - 1.0;
                let click = if t < 0.003 { 0.5 * rng.noise() } else { 0.0 };
                let fall = (1.0 - t / (ring * 5.0)).max(0.0).powi(3);
                level * ((2.5 * corner).tanh() * fall + click)
            }),
        }
    }

    pub fn snare(&self, on: &mut Canvas, rng: &mut Rng, at: f64, level: f64) {
        let bright = self.bright;
        match self.side {
            Side::Tune => on.add(at, 0.35, |t| {
                let body = (TAU * 185.0 * bright * t).sin() * (-t / 0.04).exp();
                level * (0.6 * body + 0.7 * rng.noise() * (-t / (0.06 * bright)).exp())
            }),
            // 手拍子: 近い 3 つの雑音のあとに、尾。
            Side::Judge => {
                let mut before = 0.0;
                on.add(at, 0.3, |t| {
                    let burst = (0..3_u32).map(|n| t - 0.011 * f64::from(n));
                    let burst = burst.filter(|t| *t >= 0.0);
                    let size = burst.map(|t| (-t / 0.004).exp()).fold(0.0, f64::max);
                    let tail = 0.5 * (-t / (0.07 * bright)).exp();
                    let now = rng.noise();
                    let band = f64::midpoint(now, before);
                    before = now;
                    level * band * size.max(tail)
                });
            }
        }
    }

    pub fn hat(&self, on: &mut Canvas, rng: &mut Rng, at: f64, level: f64) {
        let bright = self.bright;
        match self.side {
            Side::Tune => {
                let mut before = 0.0;
                on.add(at, 0.12, |t| {
                    let now = rng.noise();
                    let high = now - before;
                    before = now;
                    0.35 * level * high * (-t / (0.018 * bright)).exp()
                });
            }
            Side::Judge => on.add(at, 0.16, |t| {
                let metal = [3_130.0, 4_270.0, 5_510.0, 7_390.0].map(|hz: f64| {
                    let phase = hz * bright * t;
                    if phase - phase.floor() < 0.5 {
                        1.0
                    } else {
                        -1.0
                    }
                });
                let fall = (-t / (0.03 * bright)).exp();
                0.12 * level * metal.iter().sum::<f64>() * fall
            }),
        }
    }
}

/// 音の高さ (A1 から `steps` 半音上)。
pub fn pitch(steps: i32) -> f64 {
    55.0 * 2.0_f64.powf(f64::from(steps) / 12.0)
}

/// 低い音 1 つ。
pub fn bass(on: &mut Canvas, side: Side, at: f64, length: f64, hz: f64, soft: f64) {
    match side {
        Side::Tune => on.add(at, length, |t| {
            let wave = (1..=6_u32).map(|n| (TAU * hz * f64::from(n) * t).sin() / f64::from(n));
            let wave: f64 = wave.sum();
            let edge = (t / soft).min(1.0) * ((length - t) / 0.01).clamp(0.0, 1.0);
            0.4 * wave * edge * (0.4 + 0.6 * (-t / 0.15).exp())
        }),
        Side::Judge => on.add(at, length, |t| {
            let bend = 2.5 * (-t / 0.12).exp();
            let wave = (TAU * hz * t + bend * (TAU * hz * 2.0 * t).sin()).sin();
            let edge = (t / soft).min(1.0) * ((length - t) / 0.02).clamp(0.0, 1.0);
            0.6 * wave * edge
        }),
    }
}

/// 伸びる和音 1 つ。`swell` 秒かけて立ち上がる。
pub fn chord(on: &mut Canvas, side: Side, at: f64, length: f64, notes: &[f64], swell: f64) {
    for (n, hz) in notes.iter().enumerate() {
        match side {
            Side::Tune => on.add(at, length, |t| {
                let wave = (1..=4_u32).map(|n| (TAU * hz * f64::from(n) * t).sin() / f64::from(n));
                let edge = (t / swell).min(1.0) * ((length - t) / 0.03).clamp(0.0, 1.0);
                0.12 * wave.sum::<f64>() * edge
            }),
            Side::Judge => {
                let speed = 4.5 + 0.4 * n as f64;
                let release = 0.25_f64.min(length);
                on.add(at, length + release, |t| {
                    let sway = 0.004 * (TAU * speed * t).sin();
                    let pair = [1.0, 1.006].map(|off| {
                        let phase = TAU * hz * off * t + sway * hz / speed;
                        phase.sin() + 0.4 * (2.0 * phase).sin() + 0.2 * (3.0 * phase).sin()
                    });
                    let rise = (t / swell).min(1.0);
                    let edge = rise * rise * ((length + release - t) / release).clamp(0.0, 1.0);
                    0.08 * (pair[0] + pair[1]) * edge
                });
            }
        }
    }
}
