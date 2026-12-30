//! 音量。状態は持たない。

use aoto_core::{ParamId, SampleRate};

use super::effect::{
    no_ceiling, no_clock, no_history, no_key, no_latency, no_reduction, no_sweep, Effect, Values,
};
use super::{db_to_gain, Around, DevicePlan, Frame, Tanks};

#[derive(Debug, Clone, Copy)]
pub(super) struct Gain(f64);

impl Gain {
    pub(super) const fn new() -> Self {
        Self(1.0)
    }

    pub(super) fn run(self, buf: &mut [Frame]) {
        for x in buf.as_flattened_mut() {
            *x *= self.0;
        }
    }
}

impl Effect for Gain {
    const BLENDS_ITSELF: bool = false;

    fn fresh(_tanks: &mut Tanks, _plan: &DevicePlan, _rate: SampleRate) -> Self {
        Self::new()
    }

    fn copy_from(&mut self, old: &Self) {
        *self = *old;
    }

    fn clear(&mut self) {}

    fn shut(&mut self) {}

    fn tune(&mut self, _plan: &DevicePlan, values: Values<'_>, _rate: SampleRate) {
        self.0 = db_to_gain(values.get(ParamId::GainDb));
    }

    fn shape(&mut self, _around: Around<'_>, _plan: &DevicePlan, _gate: f64, buf: &mut [Frame]) {
        self.run(buf);
    }

    fn is_at_rest(&self) -> bool {
        true
    }

    fn reach(&self, _shut: bool, input: f64) -> f64 {
        input * self.0
    }

    fn gain(&self, _shut: bool) -> f64 {
        self.0
    }

    fn gliding(&self) -> bool {
        false
    }

    no_clock!();
    no_history!();
    no_reduction!();
    no_ceiling!();
    no_key!();
    no_latency!();
    no_sweep!();
}
