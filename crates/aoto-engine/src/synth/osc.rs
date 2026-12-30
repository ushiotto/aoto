//! 位相を毎フレーム足し込むオシレーター。段差と折れ目を `PolyBLEP` / `PolyBLAMP` でならす。

use std::f64::consts::TAU;

/// パルス幅 (矩形波の +1 の割合、三角波の上りの割合) の範囲。
pub(crate) const MIN_PULSE_WIDTH: f64 = 0.01;
pub(crate) const MAX_PULSE_WIDTH: f64 = 0.99;
/// 1 フレームで進む位相 (周波数 / サンプルレート) の上限。ナイキスト周波数にあたる。
pub(crate) const MAX_PHASE_INCREMENT: f64 = 0.5;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Waveform {
    Sine,
    #[default]
    Saw,
    /// パルス幅つきの矩形波。平均が 0 になるように上下にずらしてある。
    Square,
    /// 三角波。パルス幅で上りと下りの割合が変わる (0.5 で左右対称)。
    Triangle,
}

/// 高さ 2 の段差 (-1 から +1) を 2 フレームにならす補正。`phase` は段差からの位相 (0 以上 1 未満)。
#[must_use]
pub(crate) fn poly_blep(phase: f64, increment: f64) -> f64 {
    if phase < increment {
        let x = phase / increment;
        2.0 * x - x * x - 1.0
    } else if phase > 1.0 - increment {
        let x = (phase - 1.0) / increment;
        x * x + 2.0 * x + 1.0
    } else {
        0.0
    }
}

/// 傾きが 1 フレームあたり 1 だけ増える折れ目を 2 フレームにならす補正。`phase` は折れ目からの位相。
fn poly_blamp(phase: f64, increment: f64) -> f64 {
    let x = if phase < increment {
        1.0 - phase / increment
    } else if phase > 1.0 - increment {
        1.0 + (phase - 1.0) / increment
    } else {
        return 0.0;
    };
    x * x * x / 6.0
}

/// 位相を 0 以上 1 未満に戻す (`phase` は -1 以上 2 未満)。
fn wrap(phase: f64) -> f64 {
    if phase >= 1.0 {
        phase - 1.0
    } else if phase < 0.0 {
        phase + 1.0
    } else {
        phase
    }
}

/// サイン・ノコギリ・矩形・三角のオシレーター。
#[derive(Debug, Clone, Copy, Default)]
pub struct Oscillator {
    phase: f64,
}

impl Oscillator {
    #[must_use]
    pub const fn new() -> Self {
        Self { phase: 0.0 }
    }

    /// いまの位相 (0 以上 1 未満)。
    #[must_use]
    pub const fn phase(&self) -> f64 {
        self.phase
    }

    /// 位相を決める (小数部分だけを使う)。
    pub fn set_phase(&mut self, phase: f64) {
        self.phase = phase.rem_euclid(1.0);
    }

    /// いまの位相の値を返してから、`increment` (周波数 / サンプルレート) だけ進む。
    /// `increment` は 0 以上 [`MAX_PHASE_INCREMENT`] 以下、`pulse_width` は
    /// [`MIN_PULSE_WIDTH`] 以上 [`MAX_PULSE_WIDTH`] 以下に寄せる。
    pub fn tick(&mut self, waveform: Waveform, increment: f64, pulse_width: f64) -> f64 {
        let dt = increment.clamp(0.0, MAX_PHASE_INCREMENT);
        let p = self.phase;
        // 段差どうし・折れ目どうしが 1 フレームより近づかないようにする。
        let width = pulse_width
            .clamp(MIN_PULSE_WIDTH, MAX_PULSE_WIDTH)
            .clamp(dt, 1.0 - dt);
        let out = match waveform {
            Waveform::Sine => (TAU * p).sin(),
            Waveform::Saw => 2.0 * p - 1.0 - poly_blep(p, dt),
            Waveform::Square => {
                let naive = if p < width { 1.0 } else { -1.0 };
                let falling = wrap(p - width);
                naive + poly_blep(p, dt) - poly_blep(falling, dt) - (2.0 * width - 1.0)
            }
            Waveform::Triangle => {
                let naive = if p < width {
                    2.0 * p / width - 1.0
                } else {
                    1.0 - 2.0 * (p - width) / (1.0 - width)
                };
                let bend = (2.0 / width + 2.0 / (1.0 - width)) * dt;
                naive + bend * (poly_blamp(p, dt) - poly_blamp(wrap(p - width), dt))
            }
        };
        self.phase = wrap(p + dt);
        out
    }
}
