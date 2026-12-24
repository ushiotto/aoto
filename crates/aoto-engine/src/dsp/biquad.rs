//! 2 次のフィルター (RBJ の Audio EQ Cookbook、転置直接型 II)。

use std::f64::consts::TAU;

use aoto_core::SampleRate;

use super::{flush, hz, is_finite, seconds_to_frames, Frame, Processor, SILENCE};

/// 周波数の下限 (Hz)。
pub const MIN_FREQ_HZ: f64 = 10.0;
/// 周波数の上限 (サンプルレートとの比)。ナイキスト周波数の少し手前。
pub const MAX_FREQ_RATIO: f64 = 0.49;
pub const MIN_Q: f64 = 0.1;
pub const MAX_Q: f64 = 40.0;
/// 山も谷もない Q (バターワース)。
pub const DEFAULT_Q: f64 = std::f64::consts::FRAC_1_SQRT_2;
pub const MIN_GAIN_DB: f64 = -36.0;
pub const MAX_GAIN_DB: f64 = 36.0;
/// 設定を変えたとき、係数を古い値から新しい値へ直線で動かす時間 (秒)。
pub const COEFFICIENT_RAMP_SECONDS: f64 = 0.005;

const DEFAULT_FREQ_HZ: f64 = 1000.0;

/// フィルターの種類。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BiquadKind {
    /// 中心周波数のまわりを `gain_db` だけ持ち上げる (下げる)。
    Peaking,
    /// 周波数より下を `gain_db` だけ持ち上げる (下げる)。
    LowShelf,
    /// 周波数より上を `gain_db` だけ持ち上げる (下げる)。
    HighShelf,
    /// 周波数より上を切る (12 dB/oct)。`gain_db` は使わない。
    LowPass,
    /// 周波数より下を切る (12 dB/oct)。`gain_db` は使わない。
    HighPass,
    /// 中心周波数だけを消す。`gain_db` は使わない。
    Notch,
}

/// フィルターの設定。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BiquadParams {
    pub kind: BiquadKind,
    /// [`MIN_FREQ_HZ`] 以上、サンプルレートの [`MAX_FREQ_RATIO`] 倍以下。
    pub freq_hz: f64,
    /// [`MIN_Q`] 以上 [`MAX_Q`] 以下。
    pub q: f64,
    /// [`MIN_GAIN_DB`] 以上 [`MAX_GAIN_DB`] 以下。
    pub gain_db: f64,
}

impl BiquadParams {
    /// 何も変えない設定 (0 dB のピーキング)。
    pub const FLAT: Self = Self {
        kind: BiquadKind::Peaking,
        freq_hz: DEFAULT_FREQ_HZ,
        q: DEFAULT_Q,
        gain_db: 0.0,
    };

    /// 範囲に寄せた設定。NaN は [`BiquadParams::FLAT`] の値にする。
    #[must_use]
    pub fn clamped(self, sample_rate: SampleRate) -> Self {
        let or = |value: f64, default: f64| if value.is_nan() { default } else { value };
        let max_freq = hz(sample_rate) * MAX_FREQ_RATIO;
        Self {
            kind: self.kind,
            freq_hz: or(self.freq_hz, DEFAULT_FREQ_HZ).clamp(MIN_FREQ_HZ, max_freq),
            q: or(self.q, DEFAULT_Q).clamp(MIN_Q, MAX_Q),
            gain_db: or(self.gain_db, 0.0).clamp(MIN_GAIN_DB, MAX_GAIN_DB),
        }
    }
}

/// 伝達関数 `(b0 + b1 z^-1 + b2 z^-2) / (1 + a1 z^-1 + a2 z^-2)` の係数。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Coefficients {
    pub b0: f64,
    pub b1: f64,
    pub b2: f64,
    pub a1: f64,
    pub a2: f64,
}

impl Coefficients {
    /// 何も変えない。
    pub const IDENTITY: Self = Self {
        b0: 1.0,
        b1: 0.0,
        b2: 0.0,
        a1: 0.0,
        a2: 0.0,
    };

    /// 設定から係数を作る。設定は [`BiquadParams::clamped`] で範囲に寄せる。
    #[must_use]
    pub fn design(params: BiquadParams, sample_rate: SampleRate) -> Self {
        let BiquadParams {
            kind,
            freq_hz,
            q,
            gain_db,
        } = params.clamped(sample_rate);
        let w0 = TAU * freq_hz / hz(sample_rate);
        let cos = w0.cos();
        let alpha = w0.sin() / (2.0 * q);
        let a = 10f64.powf(gain_db / 40.0);
        let shelf = 2.0 * a.sqrt() * alpha;
        let (b0, b1, b2, a0, a1, a2) = match kind {
            BiquadKind::Peaking => (
                1.0 + alpha * a,
                -2.0 * cos,
                1.0 - alpha * a,
                1.0 + alpha / a,
                -2.0 * cos,
                1.0 - alpha / a,
            ),
            BiquadKind::LowShelf => (
                a * ((a + 1.0) - (a - 1.0) * cos + shelf),
                2.0 * a * ((a - 1.0) - (a + 1.0) * cos),
                a * ((a + 1.0) - (a - 1.0) * cos - shelf),
                (a + 1.0) + (a - 1.0) * cos + shelf,
                -2.0 * ((a - 1.0) + (a + 1.0) * cos),
                (a + 1.0) + (a - 1.0) * cos - shelf,
            ),
            BiquadKind::HighShelf => (
                a * ((a + 1.0) + (a - 1.0) * cos + shelf),
                -2.0 * a * ((a - 1.0) + (a + 1.0) * cos),
                a * ((a + 1.0) + (a - 1.0) * cos - shelf),
                (a + 1.0) - (a - 1.0) * cos + shelf,
                2.0 * ((a - 1.0) - (a + 1.0) * cos),
                (a + 1.0) - (a - 1.0) * cos - shelf,
            ),
            BiquadKind::LowPass => (
                (1.0 - cos) / 2.0,
                1.0 - cos,
                (1.0 - cos) / 2.0,
                1.0 + alpha,
                -2.0 * cos,
                1.0 - alpha,
            ),
            BiquadKind::HighPass => (
                f64::midpoint(1.0, cos),
                -(1.0 + cos),
                f64::midpoint(1.0, cos),
                1.0 + alpha,
                -2.0 * cos,
                1.0 - alpha,
            ),
            BiquadKind::Notch => (1.0, -2.0 * cos, 1.0, 1.0 + alpha, -2.0 * cos, 1.0 - alpha),
        };
        Self {
            b0: b0 / a0,
            b1: b1 / a0,
            b2: b2 / a0,
            a1: a1 / a0,
            a2: a2 / a0,
        }
    }

    /// 周波数 `freq_hz` の正弦波が何 dB 変わるか (伝達関数から求めた値)。
    #[must_use]
    pub fn magnitude_db(&self, freq_hz: f64, sample_rate: SampleRate) -> f64 {
        let w = TAU * freq_hz / hz(sample_rate);
        let power = |c0: f64, c1: f64, c2: f64| {
            let re = c0 + c1 * w.cos() + c2 * (2.0 * w).cos();
            let im = c1 * w.sin() + c2 * (2.0 * w).sin();
            re * re + im * im
        };
        10.0 * (power(self.b0, self.b1, self.b2) / power(1.0, self.a1, self.a2)).log10()
    }

    fn zip_with(self, other: Self, f: impl Fn(f64, f64) -> f64) -> Self {
        Self {
            b0: f(self.b0, other.b0),
            b1: f(self.b1, other.b1),
            b2: f(self.b2, other.b2),
            a1: f(self.a1, other.a1),
            a2: f(self.a2, other.a2),
        }
    }
}

/// 2 次のフィルター 1 段 (ステレオ)。
///
/// 設定を変えると、係数が [`COEFFICIENT_RAMP_SECONDS`] かけて直線で動く。安定な係数どうしを
/// 直線で結んだ途中も安定 (a1・a2 の安定な範囲は三角形で、凸) なので、動かしている間も発散しない。
#[derive(Debug, Clone)]
pub struct Biquad {
    sample_rate: SampleRate,
    params: BiquadParams,
    current: Coefficients,
    target: Coefficients,
    step: Coefficients,
    ramp_frames: usize,
    remaining: usize,
    s1: Frame,
    s2: Frame,
}

impl Biquad {
    #[must_use]
    pub fn new(sample_rate: SampleRate, params: BiquadParams) -> Self {
        let params = params.clamped(sample_rate);
        let coefficients = Coefficients::design(params, sample_rate);
        Self {
            sample_rate,
            params,
            current: coefficients,
            target: coefficients,
            step: Coefficients::IDENTITY,
            ramp_frames: seconds_to_frames(COEFFICIENT_RAMP_SECONDS, hz(sample_rate)),
            remaining: 0,
            s1: SILENCE,
            s2: SILENCE,
        }
    }

    /// 設定を変える。次のフレームから、係数が新しい値へ動きはじめる。
    pub fn set_params(&mut self, params: BiquadParams) {
        let params = params.clamped(self.sample_rate);
        if params == self.params {
            return;
        }
        self.params = params;
        self.target = Coefficients::design(params, self.sample_rate);
        if self.ramp_frames == 0 {
            self.current = self.target;
            self.remaining = 0;
        } else {
            let frames = self.ramp_frames as f64;
            self.step = self
                .target
                .zip_with(self.current, |to, from| (to - from) / frames);
            self.remaining = self.ramp_frames;
        }
    }

    /// いまの設定 (範囲に寄せたあとの値)。
    #[must_use]
    pub fn params(&self) -> BiquadParams {
        self.params
    }

    /// 動かし終わったときの係数。
    #[must_use]
    pub fn coefficients(&self) -> Coefficients {
        self.target
    }

    fn clear(&mut self) {
        self.s1 = SILENCE;
        self.s2 = SILENCE;
    }
}

impl Processor for Biquad {
    fn reset(&mut self) {
        self.clear();
        self.current = self.target;
        self.remaining = 0;
    }

    fn process(&mut self, input: Frame) -> Frame {
        if self.remaining > 0 {
            self.remaining -= 1;
            self.current = if self.remaining == 0 {
                self.target
            } else {
                self.current.zip_with(self.step, |c, step| c + step)
            };
        }
        let c = self.current;
        let mut output = SILENCE;
        for (((x, y), s1), s2) in input
            .iter()
            .zip(&mut output)
            .zip(&mut self.s1)
            .zip(&mut self.s2)
        {
            *y = c.b0 * x + *s1;
            *s1 = flush(c.b1 * x - c.a1 * *y + *s2);
            *s2 = flush(c.b2 * x - c.a2 * *y);
        }
        if is_finite(output) {
            output
        } else {
            self.clear();
            SILENCE
        }
    }
}
