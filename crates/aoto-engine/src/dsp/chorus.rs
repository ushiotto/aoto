//! コーラス。遅れをゆっくり揺らした音を、元の音に重ねる。

use std::f64::consts::TAU;

use aoto_core::SampleRate;

use super::{
    flush, hz, is_finite, param, seconds_to_frames, DelayLine, Frame, Interpolation, Processor,
    Smoother, Smoothing, PARAM_SMOOTH_SECONDS, SILENCE,
};

/// 揺れの速さの下限と上限 (Hz)。
pub const MIN_CHORUS_RATE_HZ: f64 = 0.01;
pub const MAX_CHORUS_RATE_HZ: f64 = 10.0;
/// フィードバックの大きさの上限。
pub const MAX_CHORUS_FEEDBACK: f64 = 0.9;
/// 揺れの中心の遅れ (秒)。
pub const CHORUS_CENTER_SECONDS: f64 = 0.012;
/// 深さ 1 のときに、中心から前後へ揺れる幅 (秒)。
pub const CHORUS_DEPTH_SECONDS: f64 = 0.008;

/// 右チャンネルの揺れを左からどれだけずらすか (1 周を 1 として)。1/4 周ずらして左右に広げる。
const RIGHT_PHASE: f64 = 0.25;

/// ステレオのコーラス。
#[derive(Debug, Clone)]
pub struct Chorus {
    sample_rate: f64,
    lines: [DelayLine; 2],
    rate_hz: f64,
    /// 揺れの位置 (0 以上 1 未満)。
    phase: f64,
    depth: Smoother,
    feedback: Smoother,
    mix: Smoother,
}

impl Chorus {
    /// 作りたては、速さ 0.8 Hz、深さ 0.5、フィードバック 0、ミックス 0.5。
    #[must_use]
    pub fn new(sample_rate: SampleRate) -> Self {
        let rate = hz(sample_rate);
        let longest = seconds_to_frames(CHORUS_CENTER_SECONDS + CHORUS_DEPTH_SECONDS, rate);
        let line = DelayLine::new(longest + 2);
        let linear =
            |value| Smoother::new(sample_rate, Smoothing::Linear, PARAM_SMOOTH_SECONDS, value);
        Self {
            sample_rate: rate,
            lines: [line.clone(), line],
            rate_hz: 0.8,
            phase: 0.0,
            depth: linear(0.5),
            feedback: linear(0.0),
            mix: linear(0.5),
        }
    }

    /// 揺れの速さ ([`MIN_CHORUS_RATE_HZ`] 以上 [`MAX_CHORUS_RATE_HZ`] 以下)。
    pub fn set_rate_hz(&mut self, rate_hz: f64) {
        self.rate_hz = param(
            rate_hz,
            MIN_CHORUS_RATE_HZ,
            MAX_CHORUS_RATE_HZ,
            self.rate_hz,
        );
    }

    /// 揺れの深さ (0 以上 1 以下。1 で前後 [`CHORUS_DEPTH_SECONDS`])。
    pub fn set_depth(&mut self, depth: f64) {
        self.depth
            .set_target(param(depth, 0.0, 1.0, self.depth.target()));
    }

    /// フィードバック (-[`MAX_CHORUS_FEEDBACK`] 以上 [`MAX_CHORUS_FEEDBACK`] 以下)。
    pub fn set_feedback(&mut self, feedback: f64) {
        self.feedback.set_target(param(
            feedback,
            -MAX_CHORUS_FEEDBACK,
            MAX_CHORUS_FEEDBACK,
            self.feedback.target(),
        ));
    }

    /// 元の音と揺らした音の割合 (0 で元の音だけ、1 で揺らした音だけ)。
    pub fn set_mix(&mut self, mix: f64) {
        self.mix.set_target(param(mix, 0.0, 1.0, self.mix.target()));
    }

    fn clear(&mut self) {
        for line in &mut self.lines {
            line.reset();
        }
    }
}

impl Processor for Chorus {
    fn reset(&mut self) {
        self.clear();
        self.phase = 0.0;
        self.depth.reset();
        self.feedback.reset();
        self.mix.reset();
    }

    fn process(&mut self, input: Frame) -> Frame {
        let depth = self.depth.tick() * CHORUS_DEPTH_SECONDS * self.sample_rate;
        let feedback = self.feedback.tick();
        let mix = self.mix.tick();
        let center = CHORUS_CENTER_SECONDS * self.sample_rate;
        let mut output = SILENCE;
        for (((x, y), line), offset) in input
            .iter()
            .zip(&mut output)
            .zip(&mut self.lines)
            .zip([0.0, RIGHT_PHASE])
        {
            let delay = center + depth * (TAU * (self.phase + offset)).sin();
            let wet = line.read(delay - 1.0, Interpolation::Cubic);
            line.write(flush(x + feedback * wet));
            *y = x * (1.0 - mix) + wet * mix;
        }
        self.phase += self.rate_hz / self.sample_rate;
        self.phase -= self.phase.floor();
        if is_finite(output) {
            output
        } else {
            self.clear();
            SILENCE
        }
    }
}
