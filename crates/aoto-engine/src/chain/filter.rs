//! フィルター: [`Svf`] 1 段。
//!
//! 鳴っているあいだに種類を変えると、前の種類の音と新しい種類の音を、表の時間 ([`ParamId::Filter`] の `Ramp`) をかけてつなぐ。
//! どの種類も同じ積分器から取り、オフは元の音なので、つなぐのは出力の取り方だけ。つなぎ終えたフレームからは、はじめから
//! その種類だったのと 1 ビットも違わない (オフから戻したときは、オフを離れたフレームで、空の積分器から始めた音)。

use aoto_core::{DeviceSettings, Filter as Kind, ParamId, SampleRate, Smoothing};

use super::effect::{
    no_ceiling, no_history, no_key, no_latency, no_reduction, no_sweep, Effect, Values,
};
use super::svf::{driven, ring_reach, Svf};
use super::{is_zero, Around, DevicePlan, Frame, Tanks, ROUNDING};

/// 種類が替わるのにかける時間。
const TURN: Smoothing = ParamId::Filter.descriptor().smoothing;

#[derive(Debug, Clone, Copy)]
pub(super) struct Filter {
    ic1: Frame,
    ic2: Frame,
    /// `None` なら、フィルターなし (積分器は空)。オフへつないでいる途中は、まだある。
    svf: Option<Svf>,
    /// 目標の種類。
    kind: Kind,
    /// 種類ごとの、混ぜる割合 ([`Kind::ALL`] の順)。和は 1。つないでいる途中でなければ、`kind` だけが 1。
    shares: [f64; Kind::ALL.len()],
    /// つなぎ終えるまでのフレーム数。
    left: u32,
    /// 最後に入った音。
    last: Frame,
}

/// `kind` だけが 1 の割合。
fn only(kind: Kind) -> [f64; Kind::ALL.len()] {
    Kind::ALL.map(|own| if own == kind { 1.0 } else { 0.0 })
}

impl Filter {
    pub(super) fn new() -> Self {
        Self {
            ic1: [0.0; 2],
            ic2: [0.0; 2],
            svf: None,
            kind: Kind::Off,
            shares: only(Kind::Off),
            left: 0,
            last: [0.0; 2],
        }
    }

    /// 積分器が空か。
    fn is_empty(&self) -> bool {
        is_zero(&self.ic1) && is_zero(&self.ic2)
    }

    /// いますぐ、目標の種類だけにする。オフなら、積分器も空にする: 残しておくと、戻したときに、オフにした瞬間の続きが鳴り出す。
    fn settle(&mut self) {
        (self.left, self.shares) = (0, only(self.kind));
        if self.kind == Kind::Off {
            (self.ic1, self.ic2, self.svf) = ([0.0; 2], [0.0; 2], None);
        }
    }

    /// `kind` へ、`frames` フレームかけて、いまの混ざり方から向かう。鳴っていなければ、つなぐものがないので、いますぐ。
    fn turn_to(&mut self, kind: Kind, frames: u32) {
        if kind == self.kind {
            return;
        }
        (self.kind, self.left) = (kind, frames);
        if frames == 0 || is_zero(&self.last) && self.is_empty() {
            self.settle();
        }
    }

    /// 割合を 1 フレーム進める。
    fn step(&mut self) {
        let left = f64::from(self.left);
        for (share, target) in self.shares.iter_mut().zip(only(self.kind)) {
            *share += (target - *share) / left;
        }
        self.left -= 1;
    }

    pub(super) fn run(&mut self, buf: &mut [Frame]) {
        let mut done = 0;
        while self.left > 0 {
            let Some(frame) = buf.get_mut(done) else {
                return;
            };
            if is_zero(frame) && self.is_empty() {
                // 音が途切れた。つなぐものは、もうない。
                self.settle();
                break;
            }
            self.step();
            let Some(svf) = self.svf.filter(|_| self.left > 0) else {
                self.settle();
                break;
            };
            self.last = *frame;
            svf.blend(&self.shares, &mut self.ic1, &mut self.ic2, frame);
            done += 1;
        }
        let rest = buf.get_mut(done..).unwrap_or_default();
        let Some(last) = rest.last() else {
            return;
        };
        self.last = *last;
        if let Some(svf) = &self.svf {
            svf.run(&mut self.ic1, &mut self.ic2, rest);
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
        self.turn_to(filter, TURN.frames(rate));
        self.svf = (self.left > 0 || filter != Kind::Off).then(|| {
            let (cutoff, resonance) = (
                values.get(ParamId::CutoffHz),
                values.get(ParamId::Resonance),
            );
            Svf::tuned(filter, cutoff, resonance, rate.hz().into())
        });
    }

    fn shape(&mut self, _around: Around<'_>, _plan: &DevicePlan, _gate: f64, buf: &mut [Frame]) {
        self.run(buf);
    }

    fn gliding(&self) -> bool {
        self.left > 0
    }

    fn clear(&mut self) {
        (self.ic1, self.ic2, self.last) = ([0.0; 2], [0.0; 2], [0.0; 2]);
        self.settle();
    }

    fn is_at_rest(&self) -> bool {
        self.svf.is_none() || self.is_empty()
    }

    /// つないでいる途中は、前の種類の音が、これより大きいことがある。そのあいだ、余韻は [`Self::gliding`] が待たせる。
    fn reach(&self, _shut: bool, input: f64) -> f64 {
        self.svf.map_or(input, |svf| {
            ring_reach(svf.k(), svf.mix(), &self.ic1, &self.ic2, input) * ROUNDING
        })
    }

    fn gain(&self, _shut: bool) -> f64 {
        self.svf.map_or(1.0, |svf| driven(svf.k(), svf.mix()))
    }

    fn restart_clock(&mut self) {}

    fn rest(&mut self, frames: usize, _shut: bool) {
        if frames > 0 {
            // 余韻がないので、つないでいる途中でも、無音の 1 フレームめで終わる。
            self.last = [0.0; 2];
            self.settle();
        }
    }

    no_history!();
    no_reduction!();
    no_ceiling!();
    no_key!();
    no_latency!();
    no_sweep!();
}

#[cfg(test)]
mod tests;
