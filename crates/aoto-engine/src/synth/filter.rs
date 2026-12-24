//! 遅れのない帰還 (zero-delay feedback) のフィルター。カットオフを毎フレーム動かしても発散しない。

use std::f64::consts::PI;

/// カットオフの範囲 (Hz)。上はサンプルレートの 0.49 倍でも抑える。
pub const MIN_FILTER_HZ: f64 = 10.0;
pub const MAX_FILTER_HZ: f64 = 22_000.0;
/// ラダーフィルターの入力の倍率の範囲。1 より上で歪みが増える。
pub const MIN_LADDER_DRIVE: f64 = 0.1;
pub const MAX_LADDER_DRIVE: f64 = 20.0;
/// ラダーフィルターの、レゾナンス 1 のときの帰還の量。4 が発振の境目。
pub const LADDER_MAX_FEEDBACK: f64 = 4.5;

/// 台形積分の係数 `g = tan(pi * fc / fs)`。
fn warp(cutoff_hz: f64, sample_rate: f64) -> f64 {
    let top = MAX_FILTER_HZ.min(sample_rate * 0.49);
    (PI * cutoff_hz.clamp(MIN_FILTER_HZ.min(top), top) / sample_rate).tan()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SvfMode {
    #[default]
    Lowpass,
    Bandpass,
    Highpass,
}

/// 2 次のステートバリアブルフィルター (台形積分)。`crate::Engine` のトラックのフィルターと同じ形。
///
/// レゾナンスは 0 以上 1 以下。0 で Q = 0.5 (山なし)、1 で Q = 25。
#[derive(Debug, Clone, Copy)]
pub struct Svf {
    ic1: f64,
    ic2: f64,
    cutoff_hz: f64,
    resonance: f64,
    k: f64,
    a1: f64,
    a2: f64,
    a3: f64,
}

impl Default for Svf {
    fn default() -> Self {
        Self::new()
    }
}

impl Svf {
    #[must_use]
    pub const fn new() -> Self {
        Self {
            ic1: 0.0,
            ic2: 0.0,
            cutoff_hz: f64::NAN,
            resonance: f64::NAN,
            k: 2.0,
            a1: 0.0,
            a2: 0.0,
            a3: 0.0,
        }
    }

    /// 状態を消す (設定は残る)。
    pub fn reset(&mut self) {
        self.ic1 = 0.0;
        self.ic2 = 0.0;
    }

    /// カットオフとレゾナンスを決める。前と同じ値なら何もしない。
    pub fn set(&mut self, cutoff_hz: f64, resonance: f64, sample_rate: f64) {
        if cutoff_hz == self.cutoff_hz && resonance == self.resonance {
            return;
        }
        self.cutoff_hz = cutoff_hz;
        self.resonance = resonance;
        let g = warp(cutoff_hz, sample_rate);
        self.k = 2.0 - 1.96 * resonance.clamp(0.0, 1.0);
        self.a1 = 1.0 / (1.0 + g * (g + self.k));
        self.a2 = g * self.a1;
        self.a3 = g * self.a2;
    }

    pub fn tick(&mut self, x: f64, mode: SvfMode) -> f64 {
        let v3 = x - self.ic2;
        let v1 = self.a1 * self.ic1 + self.a2 * v3;
        let v2 = self.ic2 + self.a2 * self.ic1 + self.a3 * v3;
        self.ic1 = 2.0 * v1 - self.ic1;
        self.ic2 = 2.0 * v2 - self.ic2;
        match mode {
            SvfMode::Lowpass => v2,
            SvfMode::Bandpass => v1,
            SvfMode::Highpass => x - self.k * v1 - v2,
        }
    }
}

/// 4 次のラダー型ローパス (24 dB/oct)。帰還の手前に `tanh` があり、入力を上げるほど歪む。
///
/// レゾナンスは 0 以上 1 以下で、帰還の量は [`LADDER_MAX_FEEDBACK`] 倍まで。4 倍 (レゾナンス 0.89) を超えると
/// 自己発振する。`tanh` が帰還を抑えるので、発振しても大きさは有限。
/// 出力の大きさは補正しない (歪ませるほど ±1 あたりで頭打ちになる。これがこの部品の音)。
#[derive(Debug, Clone, Copy)]
pub struct Ladder {
    stages: [f64; 4],
    cutoff_hz: f64,
    /// `g / (1 + g)`。
    gain: f64,
}

impl Default for Ladder {
    fn default() -> Self {
        Self::new()
    }
}

impl Ladder {
    #[must_use]
    pub const fn new() -> Self {
        Self {
            stages: [0.0; 4],
            cutoff_hz: f64::NAN,
            gain: 0.0,
        }
    }

    /// 状態を消す (設定は残る)。
    pub fn reset(&mut self) {
        self.stages = [0.0; 4];
    }

    /// カットオフを決める。前と同じ値なら何もしない。
    pub fn set(&mut self, cutoff_hz: f64, sample_rate: f64) {
        if cutoff_hz == self.cutoff_hz {
            return;
        }
        self.cutoff_hz = cutoff_hz;
        let g = warp(cutoff_hz, sample_rate);
        self.gain = g / (1.0 + g);
    }

    pub fn tick(&mut self, input: f64, resonance: f64, drive: f64) -> f64 {
        let gain = self.gain;
        let feedback = LADDER_MAX_FEEDBACK * resonance.clamp(0.0, 1.0);
        // 4 段ぶんの状態が、この 1 フレームの出力に寄与する量。これで帰還を遅れなしで解く。
        let held = self.stages.iter().fold(0.0, |acc, s| acc * gain + s) * (1.0 - gain);
        let driven = input * drive.clamp(MIN_LADDER_DRIVE, MAX_LADDER_DRIVE);
        let loop_gain = feedback * gain * gain * gain * gain;
        let mut out = ((driven - feedback * held) / (1.0 + loop_gain)).tanh();
        for stage in &mut self.stages {
            let step = (out - *stage) * gain;
            out = step + *stage;
            *stage = out + step;
        }
        out
    }
}
