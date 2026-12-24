//! リバーブ。8 本の遅延線をアダマール行列でつないだ FDN (feedback delay network)。

use aoto_core::SampleRate;

use super::{
    flush, hz, is_finite, param, DelayLine, Frame, Interpolation, Processor, Smoother, Smoothing,
    PARAM_SMOOTH_SECONDS, SILENCE,
};

/// 残響時間 (60 dB 減るまで) の下限と上限 (秒)。
pub const MIN_DECAY_SECONDS: f64 = 0.1;
pub const MAX_DECAY_SECONDS: f64 = 30.0;

const LINES: usize = 8;
/// サイズが真ん中 (倍率 1) のときの、遅延線の長さ (ミリ秒)。互いに割り切れない長さにして、響きの山を重ねない。
const LINE_MS: [f64; LINES] = [22.6, 26.9, 31.3, 36.7, 41.9, 47.3, 53.9, 61.3];
/// サイズ 0 と 1 のときの、長さの倍率。
const MIN_SCALE: f64 = 0.4;
const MAX_SCALE: f64 = 1.6;
/// サイズを変えたとき、遅延線の長さが動く時間 (秒)。動いている間は音程が揺れる。
const SIZE_GLIDE_SECONDS: f64 = 0.1;
/// ダンピング 1 のときの、高域を落とすフィルターの係数。
const MAX_DAMPING_COEFFICIENT: f64 = 0.9;

/// 入力をにじませるオールパスの長さ (ミリ秒、左と右) と係数。左右で長さを変えて、広がりを出す。
const DIFFUSER_MS: [[f64; 2]; 2] = [[4.77, 3.59], [5.13, 3.31]];
const DIFFUSER_GAIN: f64 = 0.6;

/// どの遅延線に左・右の入力を入れるか、どの符号で左・右の出力に足すか。
/// 出力の 2 つは直交していて、左右の響きが別々になる。
const IN_LEFT: [f64; LINES] = [0.5, 0.0, -0.5, 0.0, 0.5, 0.0, -0.5, 0.0];
const IN_RIGHT: [f64; LINES] = [0.0, 0.5, 0.0, -0.5, 0.0, 0.5, 0.0, -0.5];
const OUT_LEFT: [f64; LINES] = [1.0, 1.0, -1.0, -1.0, 1.0, 1.0, -1.0, -1.0];
const OUT_RIGHT: [f64; LINES] = [1.0, -1.0, -1.0, 1.0, 1.0, -1.0, -1.0, 1.0];
const OUT_GAIN: f64 = 0.35;

/// 8 次のアダマール変換 (長さを変えない向きに 1/√8 を掛けてある)。
fn hadamard(v: [f64; LINES]) -> [f64; LINES] {
    let [x0, x1, x2, x3, x4, x5, x6, x7] = v;
    let [x0, x1, x2, x3, x4, x5, x6, x7] = [
        x0 + x1,
        x0 - x1,
        x2 + x3,
        x2 - x3,
        x4 + x5,
        x4 - x5,
        x6 + x7,
        x6 - x7,
    ];
    let [x0, x1, x2, x3, x4, x5, x6, x7] = [
        x0 + x2,
        x1 + x3,
        x0 - x2,
        x1 - x3,
        x4 + x6,
        x5 + x7,
        x4 - x6,
        x5 - x7,
    ];
    [
        x0 + x4,
        x1 + x5,
        x2 + x6,
        x3 + x7,
        x0 - x4,
        x1 - x5,
        x2 - x6,
        x3 - x7,
    ]
    .map(|x| x * 0.125f64.sqrt())
}

fn dot(a: &[f64; LINES], b: &[f64; LINES]) -> f64 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}

/// シュレーダーのオールパス。音色を変えずに、音を時間方向へにじませる。
#[derive(Debug, Clone)]
struct Allpass {
    line: DelayLine,
}

impl Allpass {
    fn new(milliseconds: f64, sample_rate: f64) -> Self {
        Self {
            line: DelayLine::new(line_frames(milliseconds, 1.0, sample_rate)),
        }
    }

    fn process(&mut self, x: f64) -> f64 {
        let delayed = self.line.tap(self.line.max_delay().saturating_sub(1));
        let v = x + DIFFUSER_GAIN * delayed;
        self.line.write(flush(v));
        delayed - DIFFUSER_GAIN * v
    }
}

/// FDN の 1 本。
#[derive(Debug, Clone)]
struct Line {
    delay: DelayLine,
    milliseconds: f64,
    /// 遅延線の長さ (フレーム)。落ち着いたときは整数。
    length: Smoother,
    /// 1 周するたびに掛ける倍率。長さに合わせてあり、どの線も同じ速さ (60 dB / 残響時間) で減る。
    gain: Smoother,
    damped: f64,
}

/// 遅延線の長さ (フレーム)。2 以上の整数。
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "長さは正で、サンプルレートの上限でも 10 万フレームに届かない"
)]
fn line_frames(milliseconds: f64, scale: f64, sample_rate: f64) -> usize {
    (milliseconds * scale * sample_rate / 1000.0)
        .round()
        .max(2.0) as usize
}

/// 響きを足すリバーブ。作るときにすべての遅延線を確保する。
///
/// - サイズ: 遅延線の長さ (部屋の大きさ)。0 以上 1 以下。
/// - ディケイ: 残響時間。低域が 60 dB 減るまでの秒数。
/// - ダンピング: 高域が早く減る度合い。0 以上 1 以下 (0 は全帯域が同じ速さで減る)。
/// - ミックス: 元の音と響きの割合。0 以上 1 以下。
#[derive(Debug, Clone)]
pub struct Reverb {
    sample_rate: f64,
    size: f64,
    decay: f64,
    lines: [Line; LINES],
    diffusers: [[Allpass; 2]; 2],
    damping: Smoother,
    mix: Smoother,
}

impl Reverb {
    /// 作りたては、サイズ 0.5、ディケイ 2 秒、ダンピング 0.3、ミックス 0.3。
    #[must_use]
    pub fn new(sample_rate: SampleRate) -> Self {
        let rate = hz(sample_rate);
        let linear = |seconds, value| Smoother::new(sample_rate, Smoothing::Linear, seconds, value);
        let mut reverb = Self {
            sample_rate: rate,
            size: 0.5,
            decay: 2.0,
            lines: LINE_MS.map(|milliseconds| Line {
                delay: DelayLine::new(line_frames(milliseconds, MAX_SCALE, rate) + 1),
                milliseconds,
                length: linear(SIZE_GLIDE_SECONDS, 2.0),
                gain: linear(PARAM_SMOOTH_SECONDS, 0.0),
                damped: 0.0,
            }),
            diffusers: DIFFUSER_MS.map(|channel| channel.map(|ms| Allpass::new(ms, rate))),
            damping: linear(PARAM_SMOOTH_SECONDS, 0.3 * MAX_DAMPING_COEFFICIENT),
            mix: linear(PARAM_SMOOTH_SECONDS, 0.3),
        };
        reverb.retarget();
        reverb.reset();
        reverb
    }

    pub fn set_size(&mut self, size: f64) {
        self.size = param(size, 0.0, 1.0, self.size);
        self.retarget();
    }

    /// 残響時間 ([`MIN_DECAY_SECONDS`] 以上 [`MAX_DECAY_SECONDS`] 以下)。
    pub fn set_decay(&mut self, seconds: f64) {
        self.decay = param(seconds, MIN_DECAY_SECONDS, MAX_DECAY_SECONDS, self.decay);
        self.retarget();
    }

    pub fn set_damping(&mut self, damping: f64) {
        let current = self.damping.target() / MAX_DAMPING_COEFFICIENT;
        self.damping
            .set_target(param(damping, 0.0, 1.0, current) * MAX_DAMPING_COEFFICIENT);
    }

    pub fn set_mix(&mut self, mix: f64) {
        self.mix.set_target(param(mix, 0.0, 1.0, self.mix.target()));
    }

    /// サイズとディケイから、各線の長さと 1 周の倍率を決める。
    fn retarget(&mut self) {
        let scale = MIN_SCALE + (MAX_SCALE - MIN_SCALE) * self.size;
        for line in &mut self.lines {
            let frames = line_frames(line.milliseconds, scale, self.sample_rate) as f64;
            line.length.set_target(frames);
            line.gain
                .set_target(10f64.powf(-3.0 * frames / (self.decay * self.sample_rate)));
        }
    }

    fn clear(&mut self) {
        for line in &mut self.lines {
            line.delay.reset();
            line.damped = 0.0;
        }
        for allpass in self.diffusers.iter_mut().flatten() {
            allpass.line.reset();
        }
    }
}

impl Processor for Reverb {
    fn reset(&mut self) {
        self.clear();
        for line in &mut self.lines {
            line.length.reset();
            line.gain.reset();
        }
        self.damping.reset();
        self.mix.reset();
    }

    fn process(&mut self, input: Frame) -> Frame {
        let damping = self.damping.tick();
        let mix = self.mix.tick();
        let mut diffused = input;
        for (x, channel) in diffused.iter_mut().zip(&mut self.diffusers) {
            for allpass in channel {
                *x = allpass.process(*x);
            }
        }

        let mut taps = [0.0; LINES];
        let mut fed_back = [0.0; LINES];
        for ((line, tap), back) in self.lines.iter_mut().zip(&mut taps).zip(&mut fed_back) {
            // まだ今回のサンプルを書いていないので、遅れ 1 が「最後に書いた値」。
            *tap = line
                .delay
                .read(line.length.tick() - 1.0, Interpolation::Linear);
            line.damped = flush(*tap + damping * (line.damped - *tap));
            *back = line.damped * line.gain.tick();
        }
        let mixed = hadamard(fed_back);
        for (((line, back), left), right) in
            self.lines.iter_mut().zip(mixed).zip(IN_LEFT).zip(IN_RIGHT)
        {
            line.delay
                .write(flush(back + diffused[0] * left + diffused[1] * right));
        }

        let wet = [dot(&taps, &OUT_LEFT), dot(&taps, &OUT_RIGHT)].map(|x| x * OUT_GAIN);
        let output = [
            input[0] * (1.0 - mix) + wet[0] * mix,
            input[1] * (1.0 - mix) + wet[1] * mix,
        ];
        if is_finite(output) {
            output
        } else {
            self.clear();
            SILENCE
        }
    }
}
