//! サチュレーター。音を押し込んで歪ませる。任意で 2 倍のオーバーサンプリング。

use std::f64::consts::PI;

use aoto_core::SampleRate;

use super::{
    db_to_gain, is_finite, param, Frame, Processor, Smoother, Smoothing, PARAM_SMOOTH_SECONDS,
    SILENCE,
};

pub const MIN_DRIVE_DB: f64 = 0.0;
pub const MAX_DRIVE_DB: f64 = 48.0;
pub const MIN_OUTPUT_DB: f64 = -48.0;
pub const MAX_OUTPUT_DB: f64 = 24.0;

/// ハーフバンドフィルターの片側の長さ。全体は `4 * HALF - 1` タップ。
const HALF: usize = 16;
/// ハーフバンドフィルターの 0 でないタップの数 (真ん中を除く)。
const TAPS: usize = 2 * HALF;
/// カイザー窓の形。阻止域でおよそ -80 dB。
const KAISER_BETA: f64 = 8.0;

/// [`Oversampling::TwoTimes`] のときに出力が遅れるフレーム数 (上げるときと下げるときのフィルターの遅れ)。
pub const OVERSAMPLING_LATENCY_FRAMES: usize = 2 * HALF;

/// 歪みの形。どちらも 0 のまわりでは傾き 1 で、±1 を超えない。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SaturatorShape {
    /// tanh。どこまでもなめらかに ±1 へ近づく。
    Tanh,
    /// 3 次式 `x - 4x³/27`。|x| が 1.5 で ±1 に着き、その先は ±1 のまま。
    SoftClip,
}

/// 歪みの関数そのもの。奇関数 (`f(-x) = -f(x)`) で、単調に増える。
#[must_use]
pub fn saturate(shape: SaturatorShape, x: f64) -> f64 {
    match shape {
        SaturatorShape::Tanh => x.tanh(),
        SaturatorShape::SoftClip => {
            if x.abs() < 1.5 {
                x - 4.0 * x * x * x / 27.0
            } else {
                x.signum()
            }
        }
    }
}

/// オーバーサンプリングの有無。遅れが変わるので、作るときに決める。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Oversampling {
    /// なし。遅れなし。歪みで生まれた高い倍音が折り返す (エイリアシング)。
    Off,
    /// 2 倍。歪ませる前後でサンプルレートを 2 倍にして、折り返しを減らす。
    /// 出力が [`OVERSAMPLING_LATENCY_FRAMES`] 遅れる。
    TwoTimes,
}

/// 第 1 種の変形ベッセル関数 I0 (カイザー窓に使う)。
fn bessel_i0(x: f64) -> f64 {
    let quarter = x * x / 4.0;
    let mut term = 1.0;
    let mut sum = 1.0;
    for k in 1..40 {
        term *= quarter / f64::from(k * k);
        sum += term;
    }
    sum
}

/// ハーフバンドフィルター (カイザー窓をかけた sinc) の、奇数番めのタップ。合計は 1。
/// 偶数番めは真ん中の 1 つを除いて 0 なので、持たない。
fn halfband_taps() -> [f64; TAPS] {
    let mut taps = [0.0; TAPS];
    let edge = (TAPS - 1) as f64;
    for (k, tap) in taps.iter_mut().enumerate() {
        // 真ん中から数えた位置 (奇数): -(TAPS - 1), ..., -1, 1, ..., TAPS - 1。
        let n = 2.0 * k as f64 - edge;
        let sinc = (PI * n / 2.0).sin() / (PI * n / 2.0);
        let window = bessel_i0(KAISER_BETA * (1.0 - (n / edge).powi(2)).max(0.0).sqrt())
            / bessel_i0(KAISER_BETA);
        *tap = sinc * window;
    }
    let sum: f64 = taps.iter().sum();
    taps.map(|tap| tap / sum)
}

/// 1 チャンネルぶんの、2 倍に上げる・半分に下げるフィルターの履歴。
#[derive(Debug, Clone)]
struct Resampler {
    /// 入力の履歴 (新しい順)。
    up: [f64; TAPS],
    /// 2 倍のレートの、偶数番めと奇数番めの履歴 (新しい順)。
    down_even: [f64; HALF + 1],
    down_odd: [f64; TAPS],
}

fn push(history: &mut [f64], x: f64) {
    history.rotate_right(1);
    if let Some(newest) = history.first_mut() {
        *newest = x;
    }
}

fn convolve(history: &[f64; TAPS], taps: &[f64; TAPS]) -> f64 {
    history.iter().zip(taps).map(|(x, tap)| x * tap).sum()
}

impl Resampler {
    const CLEAN: Self = Self {
        up: [0.0; TAPS],
        down_even: [0.0; HALF + 1],
        down_odd: [0.0; TAPS],
    };

    /// 1 サンプルを、2 倍のレートの 2 サンプルにする。
    fn up(&mut self, taps: &[f64; TAPS], x: f64) -> [f64; 2] {
        push(&mut self.up, x);
        [self.up[HALF], convolve(&self.up, taps)]
    }

    /// 2 倍のレートの 2 サンプルを、高域を落として 1 サンプルにする。
    fn down(&mut self, taps: &[f64; TAPS], [even, odd]: [f64; 2]) -> f64 {
        push(&mut self.down_even, even);
        let y = f64::midpoint(self.down_even[HALF], convolve(&self.down_odd, taps));
        push(&mut self.down_odd, odd);
        y
    }
}

/// サチュレーター。`drive` で押し込み、[`saturate`] で歪ませ、`output` で音量を戻す。
///
/// 歪みの出口は ±1 を超えない (そこに `output` のゲインが掛かる)。これはこの部品の音そのもので、
/// 挿さなければ何も止めない。
#[derive(Debug, Clone)]
pub struct Saturator {
    shape: SaturatorShape,
    oversampling: Oversampling,
    drive: Smoother,
    output: Smoother,
    taps: [f64; TAPS],
    resamplers: [Resampler; 2],
}

impl Saturator {
    /// 作りたては、tanh、ドライブ 0 dB、出力 0 dB。
    #[must_use]
    pub fn new(sample_rate: SampleRate, oversampling: Oversampling) -> Self {
        let linear =
            |value| Smoother::new(sample_rate, Smoothing::Linear, PARAM_SMOOTH_SECONDS, value);
        Self {
            shape: SaturatorShape::Tanh,
            oversampling,
            drive: linear(0.0),
            output: linear(0.0),
            taps: halfband_taps(),
            resamplers: [Resampler::CLEAN; 2],
        }
    }

    /// 歪みの形。切り替えた次のフレームから変わる。
    pub fn set_shape(&mut self, shape: SaturatorShape) {
        self.shape = shape;
    }

    /// 歪ませる前のゲイン ([`MIN_DRIVE_DB`] 以上 [`MAX_DRIVE_DB`] 以下)。
    pub fn set_drive_db(&mut self, db: f64) {
        self.drive
            .set_target(param(db, MIN_DRIVE_DB, MAX_DRIVE_DB, self.drive.target()));
    }

    /// 歪ませたあとのゲイン ([`MIN_OUTPUT_DB`] 以上 [`MAX_OUTPUT_DB`] 以下)。
    pub fn set_output_db(&mut self, db: f64) {
        self.output.set_target(param(
            db,
            MIN_OUTPUT_DB,
            MAX_OUTPUT_DB,
            self.output.target(),
        ));
    }

    fn clear(&mut self) {
        self.resamplers = [Resampler::CLEAN; 2];
    }
}

impl Processor for Saturator {
    fn reset(&mut self) {
        self.clear();
        self.drive.reset();
        self.output.reset();
    }

    fn process(&mut self, input: Frame) -> Frame {
        let drive = db_to_gain(self.drive.tick());
        let gain = db_to_gain(self.output.tick());
        let shape = self.shape;
        let mut output = SILENCE;
        for ((x, y), resampler) in input.iter().zip(&mut output).zip(&mut self.resamplers) {
            let shaped = match self.oversampling {
                Oversampling::Off => saturate(shape, x * drive),
                Oversampling::TwoTimes => {
                    let doubled = resampler
                        .up(&self.taps, *x)
                        .map(|sample| saturate(shape, sample * drive));
                    resampler.down(&self.taps, doubled)
                }
            };
            *y = shaped * gain;
        }
        if is_finite(output) {
            output
        } else {
            self.clear();
            SILENCE
        }
    }

    fn latency_frames(&self) -> usize {
        match self.oversampling {
            Oversampling::Off => 0,
            Oversampling::TwoTimes => OVERSAMPLING_LATENCY_FRAMES,
        }
    }
}
