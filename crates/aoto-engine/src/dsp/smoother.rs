//! 設定の変更をならす。1 フレームに 1 度 [`Smoother::tick`] を呼ぶ。

use aoto_core::SampleRate;

use super::{hz, one_pole_coefficient, param, seconds_to_frames};

/// ならす時間の上限 (秒)。
pub const MAX_SMOOTH_SECONDS: f64 = 10.0;

/// これより目標に近づいたら (目標の大きさとの比)、目標ちょうどにする。
const SETTLE_RATIO: f64 = 1e-9;

/// ならし方。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Smoothing {
    /// 1 次の遅れ。指定した時間で差の 63% が埋まる。
    OnePole,
    /// 直線。指定した時間ちょうどで目標に着く。
    Linear,
}

/// 値を目標へ少しずつ動かす。
#[derive(Debug, Clone)]
pub struct Smoother {
    kind: Smoothing,
    current: f64,
    target: f64,
    coefficient: f64,
    ramp_frames: usize,
    remaining: usize,
    step: f64,
}

impl Smoother {
    /// `seconds` は 0 以上 [`MAX_SMOOTH_SECONDS`] 以下。0 なら即座に目標へ飛ぶ。
    #[must_use]
    pub fn new(sample_rate: SampleRate, kind: Smoothing, seconds: f64, initial: f64) -> Self {
        let seconds = param(seconds, 0.0, MAX_SMOOTH_SECONDS, 0.0);
        let initial = if initial.is_finite() { initial } else { 0.0 };
        Self {
            kind,
            current: initial,
            target: initial,
            coefficient: one_pole_coefficient(seconds, hz(sample_rate)),
            ramp_frames: seconds_to_frames(seconds, hz(sample_rate)),
            remaining: 0,
            step: 0.0,
        }
    }

    /// 目標を変える。有限でない値と、いまの目標と同じ値は無視する。
    pub fn set_target(&mut self, target: f64) {
        if !target.is_finite() || target == self.target {
            return;
        }
        self.target = target;
        if self.ramp_frames == 0 {
            self.current = target;
            self.remaining = 0;
        } else {
            self.remaining = self.ramp_frames;
            self.step = (target - self.current) / self.ramp_frames as f64;
        }
    }

    /// 途中を飛ばして、いまの値を目標にそろえる。
    pub fn reset(&mut self) {
        self.current = self.target;
        self.remaining = 0;
    }

    /// 1 フレーム進めて、そのフレームの値を返す。
    pub fn tick(&mut self) -> f64 {
        match self.kind {
            Smoothing::Linear => {
                if self.remaining > 0 {
                    self.remaining -= 1;
                    self.current = if self.remaining == 0 {
                        self.target
                    } else {
                        self.current + self.step
                    };
                }
            }
            Smoothing::OnePole => {
                let difference = self.target - self.current;
                self.current = if difference.abs() <= SETTLE_RATIO * self.target.abs().max(1.0) {
                    self.target
                } else {
                    self.current + difference * self.coefficient
                };
            }
        }
        self.current
    }

    /// 最後に返した値。
    #[must_use]
    pub fn current(&self) -> f64 {
        self.current
    }

    #[must_use]
    pub fn target(&self) -> f64 {
        self.target
    }

    /// 目標に着いているか。
    #[must_use]
    pub fn is_settled(&self) -> bool {
        self.current == self.target
    }
}
