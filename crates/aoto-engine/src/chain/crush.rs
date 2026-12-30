//! ビットクラッシャー: サンプルホールドと、段。

use super::{peak, Frame};

/// 取り込む時計 (`phase`) は左右で 1 つ、取り込んだ値は左右別々。
#[derive(Debug, Clone, Copy)]
pub(super) struct Crush {
    /// 1 から始まるので、最初のサンプルは必ず取り込まれる。
    phase: f64,
    held: Frame,
    /// 1 サンプルで進む位相 (0 で、サンプルホールドなし)。
    per_sample: f64,
    /// 段の幅 (ビット数がオフなら `None`)。
    step: Option<f64>,
}

impl Crush {
    pub(super) const fn new() -> Self {
        Self {
            phase: 1.0,
            held: [0.0; 2],
            per_sample: 0.0,
            step: None,
        }
    }

    pub(super) fn tune(&mut self, bits: u8, rate_hz: f64, rate: f64) {
        let levels = (bits > 0)
            .then(|| 1u32.checked_shl(u32::from(bits)))
            .flatten();
        self.per_sample = rate_hz / rate;
        self.step = levels.map(|levels| 2.0 / f64::from(levels));
    }

    pub(super) const fn clear(&mut self) {
        self.phase = 1.0;
        self.held = [0.0; 2];
    }

    /// [`super::Unit::restart_clock`]。
    pub(super) const fn restart(&mut self) {
        self.phase = 1.0;
    }

    /// [`super::Unit::is_at_rest`]。
    pub(super) fn is_at_rest(&self) -> bool {
        self.per_sample <= 0.0 || super::is_zero(&self.held)
    }

    /// [`super::Unit::reach`]。
    pub(super) fn reach(&self, input: f64) -> f64 {
        let held = if self.per_sample > 0.0 {
            peak(&self.held).max(input)
        } else {
            input
        };
        match self.step {
            // 段の半分に届かない音は、0 に丸まる。届く音は、多くても 2 倍に丸まる。
            Some(step) if held < step / 2.0 => 0.0,
            Some(_) => held * 2.0,
            None => held,
        }
    }

    /// [`super::Unit::rest`]。
    pub(super) fn rest(&mut self, frames: usize) {
        if self.per_sample > 0.0 {
            for _ in 0..frames {
                if self.phase >= 1.0 {
                    self.phase -= self.phase.floor();
                }
                self.phase += self.per_sample;
            }
        }
    }

    pub(super) fn run(&mut self, buf: &mut [Frame]) {
        if self.per_sample <= 0.0 && self.step.is_none() {
            return;
        }
        for frame in buf {
            if self.per_sample > 0.0 {
                if self.phase >= 1.0 {
                    self.phase -= self.phase.floor();
                    self.held = *frame;
                }
                self.phase += self.per_sample;
                *frame = self.held;
            }
            if let Some(step) = self.step {
                *frame = frame.map(|x| (x / step).round() * step);
            }
        }
    }
}
