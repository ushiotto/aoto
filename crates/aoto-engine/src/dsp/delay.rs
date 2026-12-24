//! 遅延線と、フィードバックつきのディレイ。

use aoto_core::{FrameRange, SampleRate};

use super::{
    flush, is_finite, param, Frame, Processor, Smoother, Smoothing, PARAM_SMOOTH_SECONDS, SILENCE,
};

/// 遅延線の長さの上限 (フレーム)。
pub const MAX_DELAY_LINE_FRAMES: usize = 1 << 24;
/// [`Delay`] の遅れの下限 (フレーム)。フィードバックは 1 フレーム前までしか読めない。
pub const MIN_DELAY_FRAMES: f64 = 1.0;
/// フィードバックの大きさの上限。1 未満なので、残響は必ず減っていく (発散しない)。
pub const MAX_FEEDBACK: f64 = 0.99;

/// 遅れの時間を変えたときに、テープの速さを変えたように滑らかに追いかける時間 (秒)。
const DELAY_GLIDE_SECONDS: f64 = 0.05;

/// フレームの間の値の求め方。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Interpolation {
    /// 隣り合う 2 点を直線で結ぶ。誤差は (角周波数)² / 8 以下。
    Linear,
    /// 4 点を通る 3 次式 (ラグランジュ)。誤差は 3 × (角周波数)⁴ / 128 以下。
    /// 遅れが 1 フレーム未満のところは、前の点がないので直線になる。
    Cubic,
}

/// モノラルの遅延線。長さの上限を作るときに決め、あとから確保しない。
#[derive(Debug, Clone)]
pub struct DelayLine {
    buffer: Vec<f64>,
    mask: usize,
    write: usize,
    max_delay: usize,
}

impl DelayLine {
    /// `max_delay_frames` フレーム前まで読める遅延線を作る ([`MAX_DELAY_LINE_FRAMES`] まで)。
    #[must_use]
    pub fn new(max_delay_frames: usize) -> Self {
        let max_delay = max_delay_frames.min(MAX_DELAY_LINE_FRAMES);
        // 3 次の補間は、いちばん遠い点のさらに 2 つ先まで読む。
        let len = (max_delay + 3).next_power_of_two();
        Self {
            buffer: vec![0.0; len],
            mask: len - 1,
            write: 0,
            max_delay,
        }
    }

    /// 読める遅れの上限 (フレーム)。
    #[must_use]
    pub fn max_delay(&self) -> usize {
        self.max_delay
    }

    pub fn reset(&mut self) {
        self.buffer.fill(0.0);
        self.write = 0;
    }

    /// 次の 1 サンプルを書く。
    pub fn write(&mut self, x: f64) {
        if let Some(slot) = self.buffer.get_mut(self.write) {
            *slot = x;
        }
        self.write = (self.write + 1) & self.mask;
    }

    /// `delay` サンプル前に書いた値。0 は最後に書いた値。上限を超えた遅れは上限に寄せる。
    #[must_use]
    pub fn tap(&self, delay: usize) -> f64 {
        self.at(delay.min(self.max_delay))
    }

    /// フレームの間の遅れを読む。0 は最後に書いた値。範囲の外の遅れは端に寄せ、NaN は 0 として読む。
    #[must_use]
    pub fn read(&self, delay: f64, interpolation: Interpolation) -> f64 {
        let delay = param(delay, 0.0, self.max_delay as f64, 0.0);
        let whole = delay.floor();
        let t = delay - whole;
        let i = whole_frames(whole);
        let (x0, x1) = (self.at(i), self.at(i + 1));
        if interpolation == Interpolation::Linear || i == 0 {
            return x0 + t * (x1 - x0);
        }
        let (before, x2) = (self.at(i - 1), self.at(i + 2));
        before * (-t * (t - 1.0) * (t - 2.0) / 6.0)
            + x0 * ((t + 1.0) * (t - 1.0) * (t - 2.0) / 2.0)
            + x1 * (-(t + 1.0) * t * (t - 2.0) / 2.0)
            + x2 * ((t + 1.0) * t * (t - 1.0) / 6.0)
    }

    fn at(&self, delay: usize) -> f64 {
        let index = self.write.wrapping_sub(1).wrapping_sub(delay) & self.mask;
        self.buffer.get(index).copied().unwrap_or(0.0)
    }
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "呼ぶ側が 0 以上、遅延線の長さ以下に寄せた整数値を渡す"
)]
fn whole_frames(whole: f64) -> usize {
    whole as usize
}

/// フィードバックつきのステレオディレイ。
///
/// 遅れはフレーム数で受け取る。拍にそろえるときは、呼ぶ側が `TempoClock::frame_at` で求めた
/// 区間を [`Delay::set_delay_span`] に渡す (テンポが変わったら、もう一度渡す)。
#[derive(Debug, Clone)]
pub struct Delay {
    lines: [DelayLine; 2],
    time: Smoother,
    feedback: Smoother,
    mix: Smoother,
}

impl Delay {
    /// 遅れの上限 `max_delay_frames` を決めて作る。作りたては、上限いっぱいの遅れ、
    /// フィードバック 0、ミックス 1 (遅れた音だけ)。
    #[must_use]
    pub fn new(sample_rate: SampleRate, max_delay_frames: usize) -> Self {
        let line = DelayLine::new(max_delay_frames.max(1));
        let max_delay = line.max_delay() as f64;
        let linear =
            |value| Smoother::new(sample_rate, Smoothing::Linear, PARAM_SMOOTH_SECONDS, value);
        Self {
            lines: [line.clone(), line],
            time: Smoother::new(
                sample_rate,
                Smoothing::OnePole,
                DELAY_GLIDE_SECONDS,
                max_delay,
            ),
            feedback: linear(0.0),
            mix: linear(1.0),
        }
    }

    /// 遅れの上限 (フレーム)。
    #[must_use]
    pub fn max_delay_frames(&self) -> usize {
        self.lines
            .iter()
            .map(DelayLine::max_delay)
            .min()
            .unwrap_or(0)
    }

    /// 遅れをフレーム数で決める ([`MIN_DELAY_FRAMES`] 以上、上限以下。端数も使える)。
    pub fn set_delay_frames(&mut self, frames: f64) {
        let max = self.max_delay_frames() as f64;
        self.time
            .set_target(param(frames, MIN_DELAY_FRAMES, max, self.time.target()));
    }

    /// 遅れを区間の長さにする。拍にそろえるときは `FrameRange::new(clock.frame_at(a), clock.frame_at(b))`。
    pub fn set_delay_span(&mut self, span: FrameRange) {
        self.set_delay_frames(span.len() as f64);
    }

    /// フィードバック (-[`MAX_FEEDBACK`] 以上 [`MAX_FEEDBACK`] 以下)。
    pub fn set_feedback(&mut self, feedback: f64) {
        self.feedback.set_target(param(
            feedback,
            -MAX_FEEDBACK,
            MAX_FEEDBACK,
            self.feedback.target(),
        ));
    }

    /// 元の音と遅れた音の割合 (0 で元の音だけ、1 で遅れた音だけ)。
    pub fn set_mix(&mut self, mix: f64) {
        self.mix.set_target(param(mix, 0.0, 1.0, self.mix.target()));
    }

    fn clear(&mut self) {
        for line in &mut self.lines {
            line.reset();
        }
    }
}

impl Processor for Delay {
    fn reset(&mut self) {
        self.clear();
        self.time.reset();
        self.feedback.reset();
        self.mix.reset();
    }

    fn process(&mut self, input: Frame) -> Frame {
        let delay = self.time.tick();
        let feedback = self.feedback.tick();
        let mix = self.mix.tick();
        let mut output = SILENCE;
        for ((x, y), line) in input.iter().zip(&mut output).zip(&mut self.lines) {
            // まだ今回のサンプルを書いていないので、遅れ 1 が「最後に書いた値」。
            let wet = line.read(delay - 1.0, Interpolation::Cubic);
            line.write(flush(x + feedback * wet));
            *y = x * (1.0 - mix) + wet * mix;
        }
        if is_finite(output) {
            output
        } else {
            self.clear();
            SILENCE
        }
    }
}
