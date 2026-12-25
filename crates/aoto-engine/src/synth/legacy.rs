//! #26 より前のエンジンの 3 つの音源 (saw / kick / hat) を、状態を持つ発音に移したもの。
//!
//! 前のエンジンは「ノート先頭からの経過時間」から毎フレーム波形を計算し直していた。
//! こちらは位相と音量を状態として持ち、1 フレームずつ進める。出す音は同じ
//! (`tests/synth_legacy.rs` が、前のエンジンの式とどこまで一致するかを数値で確かめる)。
//! いまのエンジンの音源は `crate::voices` (消音のあとに余韻が付く。違いは、そちらの先頭のコメント)。
//!
//! 前の音源は、ノートの終わりの手前 [`RELEASE_SECONDS`] から音量を絞る。そのため長さを先に渡す
//! ([`NoteOn::gate_seconds`])。長さが分からないまま鳴らしたときは、[`Voice::note_off`] から
//! [`RELEASE_SECONDS`] かけて絞る。

use std::f64::consts::TAU;

use super::noise::white;
use super::osc::poly_blep;
use super::{pitch_to_hz, NoteOn, Voice};

pub const ATTACK_SECONDS: f64 = 0.002;
pub const RELEASE_SECONDS: f64 = 0.005;
/// ノート 1 つ (velocity 1) のピーク振幅。
pub const SAW_AMP: f64 = 0.2;
pub const KICK_AMP: f64 = 0.8;
pub const HAT_AMP: f64 = 0.3;
/// キックの音程が落ちる速さと、音量が減る速さ (秒)。
pub const KICK_SWEEP_SECONDS: f64 = 0.025;
pub const KICK_DECAY_SECONDS: f64 = 0.18;
/// 叩いた瞬間は基音の何倍の高さから落ちてくるか (基音に足す分)。
pub const KICK_SWEEP_RATIO: f64 = 4.0;
/// ハットの金属音を作る矩形波の周波数 (Hz、ノート 60 のとき)。
pub const HAT_PARTIALS: [f64; 6] = [2490.0, 3170.0, 4150.0, 5230.0, 6540.0, 8150.0];
/// ハットの音量が減る速さ (秒) の範囲。ノートの長さの 1/4 を、この範囲に寄せる。
pub const MIN_HAT_DECAY_SECONDS: f64 = 0.005;
pub const MAX_HAT_DECAY_SECONDS: f64 = 0.5;

/// ノートの中の時刻と、終わりに向けた音量の絞り。3 つの音源で共通。
#[derive(Debug, Clone, Copy)]
struct Gate {
    sample_rate: f64,
    /// 発音してから進んだフレーム数。
    frames: u64,
    sub_frame: f64,
    /// 鳴り終わる時刻 (ノート先頭からの秒)。
    end: f64,
    /// 強さ (0 以上 1 以下)。
    level: f64,
    active: bool,
}

impl Gate {
    const fn idle(sample_rate: f64) -> Self {
        Self {
            sample_rate,
            frames: 0,
            sub_frame: 0.0,
            end: 0.0,
            level: 0.0,
            active: false,
        }
    }

    /// 発音する。返すのは最初のフレームの時刻 (秒)。
    fn open(&mut self, note: &NoteOn) -> f64 {
        self.frames = 0;
        self.sub_frame = note.sub_frame.clamp(0.0, 1.0);
        self.end = note.gate_seconds.map_or(f64::INFINITY, |s| s.max(0.0));
        self.level = note.velocity.clamp(0.0, 1.0);
        let start = self.time();
        self.active = start < self.end;
        start
    }

    /// 次のフレームの、ノート先頭からの時刻 (秒)。
    fn time(&self) -> f64 {
        (self.sub_frame + self.frames as f64) / self.sample_rate
    }

    fn close(&mut self) {
        self.end = self.end.min(self.time() + RELEASE_SECONDS);
        self.active &= self.time() < self.end;
    }

    /// 次のフレームの時刻と音量を返して 1 フレーム進む。鳴り終わっていたら `None`。
    fn tick(&mut self) -> Option<(f64, f64)> {
        if !self.active {
            return None;
        }
        let t = self.time();
        self.frames += 1;
        self.active = self.time() < self.end;
        let release = ((self.end - t) / RELEASE_SECONDS).min(1.0);
        Some((t, release * self.level))
    }
}

/// ノコギリ波 (`aoto_core::Instrument::Saw`)。
#[derive(Debug, Clone, Copy)]
pub struct LegacySaw {
    gate: Gate,
    phase: f64,
    increment: f64,
}

impl LegacySaw {
    #[must_use]
    pub const fn new(sample_rate: f64) -> Self {
        Self {
            gate: Gate::idle(sample_rate),
            phase: 0.0,
            increment: 0.0,
        }
    }
}

impl Voice for LegacySaw {
    type Params = ();

    fn note_on(&mut self, note: &NoteOn, _previous_pitch: Option<f64>) {
        let start = self.gate.open(note);
        let hz = pitch_to_hz(note.pitch);
        self.phase = (start * hz).fract();
        self.increment = hz / self.gate.sample_rate;
    }

    fn note_off(&mut self) {
        self.gate.close();
    }

    fn tick(&mut self, (): &()) -> f64 {
        let Some((t, level)) = self.gate.tick() else {
            return 0.0;
        };
        let p = self.phase;
        self.phase = (p + self.increment).fract();
        let attack = (t / ATTACK_SECONDS).min(1.0);
        (2.0 * p - 1.0 - poly_blep(p, self.increment.min(0.5))) * attack * SAW_AMP * level
    }

    fn is_active(&self) -> bool {
        self.gate.active
    }
}

/// キック (`aoto_core::Instrument::Kick`)。高いところから基音まで一気に落ちるサイン波。
#[derive(Debug, Clone, Copy)]
pub struct LegacyKick {
    gate: Gate,
    /// 位相 (周期)。
    phase: f64,
    /// 基音ぶんの、1 フレームの位相の進み。
    increment: f64,
    /// 音程の上乗せぶんの、次の 1 フレームの位相の進み。毎フレーム `sweep_decay` 倍に減る。
    sweep: f64,
    sweep_decay: f64,
    amp: f64,
    amp_decay: f64,
}

impl LegacyKick {
    #[must_use]
    pub const fn new(sample_rate: f64) -> Self {
        Self {
            gate: Gate::idle(sample_rate),
            phase: 0.0,
            increment: 0.0,
            sweep: 0.0,
            sweep_decay: 0.0,
            amp: 0.0,
            amp_decay: 0.0,
        }
    }
}

impl Voice for LegacyKick {
    type Params = ();

    fn note_on(&mut self, note: &NoteOn, _previous_pitch: Option<f64>) {
        let start = self.gate.open(note);
        let frame = 1.0 / self.gate.sample_rate;
        let base = pitch_to_hz(note.pitch);
        // 周波数 base * (1 + R * exp(-t / S)) を 0 から t まで積分したものが位相。
        // 1 フレームぶんの積分を足していくので、足し込みでも元の式と同じ値になる。
        let depth = base * KICK_SWEEP_RATIO * KICK_SWEEP_SECONDS;
        let fallen = -(-start / KICK_SWEEP_SECONDS).exp_m1();
        self.phase = (base * start + depth * fallen).fract();
        self.increment = base * frame;
        self.sweep_decay = (-frame / KICK_SWEEP_SECONDS).exp();
        self.sweep =
            depth * (-start / KICK_SWEEP_SECONDS).exp() * -(-frame / KICK_SWEEP_SECONDS).exp_m1();
        self.amp = (-start / KICK_DECAY_SECONDS).exp();
        self.amp_decay = (-frame / KICK_DECAY_SECONDS).exp();
    }

    fn note_off(&mut self) {
        self.gate.close();
    }

    fn tick(&mut self, (): &()) -> f64 {
        let Some((_, level)) = self.gate.tick() else {
            return 0.0;
        };
        let out = (TAU * self.phase).sin() * self.amp * KICK_AMP * level;
        self.phase = (self.phase + self.increment + self.sweep).fract();
        self.sweep *= self.sweep_decay;
        self.amp *= self.amp_decay;
        out
    }

    fn is_active(&self) -> bool {
        self.gate.active
    }
}

/// ハイハット (`aoto_core::Instrument::Hat`)。倍音関係にない矩形波 6 本と高域の雑音。
///
/// 矩形波は元の音源と同じく、段差をならしていない (折り返し雑音も音色のうち)。
/// 雑音の種は [`NoteOn::seed`] (元の音源ではクリップの中のノートの番号)。
#[derive(Debug, Clone, Copy)]
pub struct LegacyHat {
    gate: Gate,
    phases: [f64; 6],
    increments: [f64; 6],
    seed: u64,
    /// 1 つ前のフレームの白色雑音。
    previous: f64,
    amp: f64,
    amp_decay: f64,
}

impl LegacyHat {
    #[must_use]
    pub const fn new(sample_rate: f64) -> Self {
        Self {
            gate: Gate::idle(sample_rate),
            phases: [0.0; 6],
            increments: [0.0; 6],
            seed: 0,
            previous: 0.0,
            amp: 0.0,
            amp_decay: 0.0,
        }
    }
}

impl Voice for LegacyHat {
    type Params = ();

    fn note_on(&mut self, note: &NoteOn, _previous_pitch: Option<f64>) {
        let start = self.gate.open(note);
        let sample_rate = self.gate.sample_rate;
        let scale = ((note.pitch - 60.0) / 12.0).exp2();
        let partials = self.phases.iter_mut().zip(&mut self.increments);
        for ((phase, increment), partial) in partials.zip(HAT_PARTIALS) {
            let hz = partial * scale;
            *phase = (start * hz).fract();
            *increment = hz / sample_rate;
        }
        self.seed = note.seed;
        self.previous = white(u64::MAX, note.seed);
        let decay = note.gate_seconds.map_or(MAX_HAT_DECAY_SECONDS, |s| {
            (s / 4.0).clamp(MIN_HAT_DECAY_SECONDS, MAX_HAT_DECAY_SECONDS)
        });
        self.amp = (-start / decay).exp();
        self.amp_decay = (-1.0 / (sample_rate * decay)).exp();
    }

    fn note_off(&mut self) {
        self.gate.close();
    }

    fn tick(&mut self, (): &()) -> f64 {
        let index = self.gate.frames;
        let Some((_, level)) = self.gate.tick() else {
            return 0.0;
        };
        let mut metal = 0.0;
        for (phase, increment) in self.phases.iter_mut().zip(&self.increments) {
            metal += if *phase < 0.5 { 1.0 } else { -1.0 };
            *phase = (*phase + increment).fract();
        }
        // 隣り合うサンプルの差を取ると低域が消える。
        let noise = white(index, self.seed);
        let hiss = (noise - self.previous) * 0.5;
        self.previous = noise;
        let out =
            (metal / HAT_PARTIALS.len() as f64 * 0.5 + hiss * 0.5) * self.amp * HAT_AMP * level;
        self.amp *= self.amp_decay;
        out
    }

    fn is_active(&self) -> bool {
        self.gate.active
    }
}
