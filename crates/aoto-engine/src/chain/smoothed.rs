//! パラメータの、いまの値 ([`Smoothed`])。

use aoto_core::{SampleRate, Smoothing};

use crate::envelope::Pace;

/// パラメータ 1 つの、いまの値と、向かっている目標値。
#[derive(Debug, Clone, Copy)]
pub(crate) struct Smoothed {
    current: f64,
    target: f32,
    /// 1 フレームで進む量。
    step: f64,
    /// 目標値に着くまでのフレーム数。0 なら、着いている。
    left: u32,
}

impl Smoothed {
    pub(crate) const IDLE: Self = Self {
        current: 0.0,
        target: 0.0,
        step: 0.0,
        left: 0,
    };

    pub(crate) const fn current(&self) -> f64 {
        self.current
    }

    /// 目標値へ向かっている途中か。
    pub(crate) const fn ramping(&self) -> bool {
        self.left > 0
    }

    /// 目標値に着くまでのフレーム数。
    pub(crate) const fn left(&self) -> u32 {
        self.left
    }

    /// `target` に着いている値。
    pub(crate) const fn at(target: f32) -> Self {
        Self {
            current: target as f64,
            target,
            step: 0.0,
            left: 0,
        }
    }

    /// いますぐ `target` にする。
    pub(crate) fn snap(&mut self, target: f32) {
        *self = Self::at(target);
    }

    /// `target` へ、`frames` フレームかけて向かう。目標値が (ビットまで) 同じなら、何も変えない。
    pub(crate) fn aim(&mut self, target: f32, frames: u32) {
        if target.to_bits() == self.target.to_bits() {
            return;
        }
        if frames == 0 {
            self.snap(target);
            return;
        }
        self.step = (f64::from(target) - self.current) / f64::from(frames);
        self.target = target;
        self.left = frames;
    }

    /// まとめて動かしたあとで、途中のフレームの値 `current` を見せる。最後のフレームの値を見せれば、もとに戻る。
    pub(crate) const fn show(&mut self, current: f64) {
        self.current = current;
    }

    /// これからの `frames` フレームで、動いている目標 ([`Self::chase`]) に追いつく。
    pub(crate) const fn hurry(&mut self, frames: u32) {
        self.left = frames;
    }

    /// 動いている目標 `target` を、1 フレームぶん追う (エンベロープの値)。追いついているあいだは、いつも `target` ちょうど。
    /// 途中なら、残りのフレームで割ったぶんだけ、目盛りの上で寄る。どのフレームでも、`pace` より速くは動かない: 目標が逃げれば、
    /// 着くのが遅れる。
    pub(crate) fn chase(&mut self, target: f32, pace: &Pace) {
        let next = (pace.ramp > 0).then(|| pace.toward(self.current, target.into(), self.left));
        let Some(next) = next.flatten() else {
            self.snap(target);
            return;
        };
        self.current = next;
        self.left = self.left.saturating_sub(1).max(1);
        self.target = target;
        self.step = 0.0;
    }

    /// 追うのをやめて、`target` へ `frames` フレームかけて向かう。
    pub(crate) fn release(&mut self, target: f32, frames: u32) {
        let from = self.current;
        self.snap(target);
        if from.to_bits() != self.current.to_bits() && frames > 0 {
            self.step = (self.current - from) / f64::from(frames);
            (self.current, self.left) = (from, frames);
        }
    }

    /// いますぐ、向かっている目標値にする。
    pub(crate) fn arrive(&mut self) {
        self.snap(self.target);
    }

    /// 1 フレーム進む。着いたフレームでは、目標値ちょうどになる (足し込んだ誤差を残さない)。
    pub(crate) fn advance(&mut self) {
        if self.left == 0 {
            return;
        }
        self.left -= 1;
        self.current = if self.left == 0 {
            f64::from(self.target)
        } else {
            self.current + self.step
        };
    }
}

/// パラメータの値そのものが動く時間。つなぐもの ([`Smoothing::Fade`]) は、デバイスが 2 つの音をつなぐので、値は途中を通らない。
pub(super) fn ramp_frames(smoothing: Smoothing, rate: SampleRate) -> u32 {
    match smoothing {
        Smoothing::Fade { .. } | Smoothing::Step | Smoothing::NextNote => 0,
        Smoothing::Ramp { .. } => smoothing.frames(rate),
    }
}
