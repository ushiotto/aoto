//! フィルター: [`Svf`] 1 段。

use aoto_core::{DeviceSettings, ParamId, SampleRate};

use super::effect::{
    no_ceiling, no_clock, no_history, no_key, no_latency, no_reduction, no_sweep, Effect, Values,
};
use super::svf::{driven, ring_reach, Svf};
use super::{is_zero, Around, DevicePlan, Frame, Tanks, ROUNDING};

/// `svf` が `None` ならフィルターなし (積分器は空)。
#[derive(Debug, Clone, Copy)]
pub(super) struct Filter {
    ic1: Frame,
    ic2: Frame,
    svf: Option<Svf>,
}

impl Filter {
    pub(super) const fn new() -> Self {
        Self {
            ic1: [0.0; 2],
            ic2: [0.0; 2],
            svf: None,
        }
    }

    pub(super) fn run(&mut self, buf: &mut [Frame]) {
        if let Some(svf) = &self.svf {
            svf.run(&mut self.ic1, &mut self.ic2, buf);
        }
    }

    /// 積分器の値。
    #[cfg(test)]
    pub(super) fn state(&self) -> Vec<f64> {
        [self.ic1, self.ic2].concat()
    }
}

impl Effect for Filter {
    const BLENDS_ITSELF: bool = false;

    fn fresh(_tanks: &mut Tanks, _plan: &DevicePlan, _rate: SampleRate) -> Self {
        Self::new()
    }

    fn copy_from(&mut self, old: &Self) {
        *self = *old;
    }

    fn shut(&mut self) {
        self.clear();
    }

    fn tune(&mut self, plan: &DevicePlan, values: Values<'_>, rate: SampleRate) {
        let DeviceSettings::Filter { filter, .. } = plan.settings else {
            return;
        };
        let (cutoff, resonance) = (
            values.get(ParamId::CutoffHz),
            values.get(ParamId::Resonance),
        );
        self.svf = Svf::new(filter, cutoff, resonance, rate.hz().into());
        if self.svf.is_none() {
            // 残しておくと、戻したときに、オフにした瞬間の続きが鳴り出す。
            self.clear();
        }
    }

    fn shape(&mut self, _around: Around<'_>, _plan: &DevicePlan, _gate: f64, buf: &mut [Frame]) {
        self.run(buf);
    }

    fn gliding(&self) -> bool {
        false
    }

    fn clear(&mut self) {
        self.ic1 = [0.0; 2];
        self.ic2 = [0.0; 2];
    }

    fn is_at_rest(&self) -> bool {
        self.svf.is_none() || is_zero(&self.ic1) && is_zero(&self.ic2)
    }

    fn reach(&self, _shut: bool, input: f64) -> f64 {
        self.svf.map_or(input, |svf| {
            ring_reach(svf.k(), svf.mix(), &self.ic1, &self.ic2, input) * ROUNDING
        })
    }

    fn gain(&self, _shut: bool) -> f64 {
        self.svf.map_or(1.0, |svf| driven(svf.k(), svf.mix()))
    }

    no_clock!();
    no_history!();
    no_reduction!();
    no_ceiling!();
    no_key!();
    no_latency!();
    no_sweep!();
}
