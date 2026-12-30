//! ビットクラッシャー: サンプルホールドと、段。

use aoto_core::{DeviceSettings, ParamId, SampleRate};

use super::effect::{
    no_ceiling, no_history, no_key, no_latency, no_reduction, no_sweep, Effect, Values,
};
use super::{peak, Around, DevicePlan, Frame, Tanks};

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

impl Effect for Crush {
    const BLENDS_ITSELF: bool = false;

    fn fresh(_tanks: &mut Tanks, _plan: &DevicePlan, _rate: SampleRate) -> Self {
        Self::new()
    }

    fn copy_from(&mut self, old: &Self) {
        *self = *old;
    }

    /// 止めたときのまま残す。
    fn shut(&mut self) {}

    fn tune(&mut self, plan: &DevicePlan, values: Values<'_>, rate: SampleRate) {
        let DeviceSettings::Crush { crush_bits, .. } = plan.settings else {
            return;
        };
        let levels = (crush_bits > 0)
            .then(|| 1u32.checked_shl(u32::from(crush_bits)))
            .flatten();
        self.per_sample = values.get(ParamId::CrushRateHz) / f64::from(rate.hz());
        self.step = levels.map(|levels| 2.0 / f64::from(levels));
    }

    fn shape(&mut self, _around: Around<'_>, _plan: &DevicePlan, _gate: f64, buf: &mut [Frame]) {
        self.run(buf);
    }

    /// 段は、違いを大きくしない (丸める境をまたぐフレームが、わずかに動くだけ)。
    fn gain(&self, _shut: bool) -> f64 {
        1.0
    }

    fn gliding(&self) -> bool {
        false
    }

    fn restart_clock(&mut self) {
        self.phase = 1.0;
    }

    fn clear(&mut self) {
        self.phase = 1.0;
        self.held = [0.0; 2];
    }

    fn is_at_rest(&self) -> bool {
        self.per_sample <= 0.0 || super::is_zero(&self.held)
    }

    fn reach(&self, _shut: bool, input: f64) -> f64 {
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

    fn rest(&mut self, frames: usize, shut: bool) {
        if !shut && self.per_sample > 0.0 {
            for _ in 0..frames {
                if self.phase >= 1.0 {
                    self.phase -= self.phase.floor();
                }
                self.phase += self.per_sample;
            }
        }
    }

    no_history!();
    no_reduction!();
    no_ceiling!();
    no_key!();
    no_latency!();
    no_sweep!();
}
