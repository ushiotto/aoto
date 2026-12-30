//! フィルター: [`Svf`] 1 段。

use aoto_core::Filter as Shape;

use super::svf::{driven, ring_reach, Svf};
use super::{is_zero, Frame, ROUNDING};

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

    pub(super) fn tune(&mut self, shape: Shape, cutoff_hz: f64, resonance: f64, rate: f64) {
        self.svf = Svf::new(shape, cutoff_hz, resonance, rate);
        if self.svf.is_none() {
            // 残しておくと、戻したときに、オフにした瞬間の続きが鳴り出す。
            self.clear();
        }
    }

    pub(super) const fn clear(&mut self) {
        self.ic1 = [0.0; 2];
        self.ic2 = [0.0; 2];
    }

    /// [`super::Unit::is_at_rest`]。
    pub(super) fn is_at_rest(&self) -> bool {
        self.svf.is_none() || is_zero(&self.ic1) && is_zero(&self.ic2)
    }

    /// [`super::Unit::reach`]。
    pub(super) fn reach(&self, input: f64) -> f64 {
        self.svf.map_or(input, |svf| {
            ring_reach(svf.k(), svf.mix(), &self.ic1, &self.ic2, input) * ROUNDING
        })
    }

    /// [`super::Unit::gain`]。
    pub(super) fn gain(&self) -> f64 {
        self.svf.map_or(1.0, |svf| driven(svf.k(), svf.mix()))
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
