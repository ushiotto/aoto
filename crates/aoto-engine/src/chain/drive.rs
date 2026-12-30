//! 歪み: 折り返すか、切る。状態は持たない。

use aoto_core::{DeviceSettings, Distortion, ParamId, SampleRate};

use super::effect::{
    no_ceiling, no_clock, no_history, no_key, no_latency, no_reduction, no_sweep, Effect, Values,
};
use super::{db_to_gain, Around, DevicePlan, Frame, Tanks};

/// `None` なら歪みなし。
#[derive(Debug, Clone, Copy)]
pub(super) struct Drive(Option<(Distortion, f64)>);

impl Drive {
    pub(super) const fn new() -> Self {
        Self(None)
    }

    pub(super) fn run(&self, buf: &mut [Frame]) {
        match self.0 {
            None => {}
            Some((Distortion::Fold, gain)) => {
                for x in buf.as_flattened_mut() {
                    *x = fold(*x * gain);
                }
            }
            Some((Distortion::Clip, gain)) => {
                for x in buf.as_flattened_mut() {
                    *x = (*x * gain).clamp(-1.0, 1.0);
                }
            }
        }
    }
}

impl Effect for Drive {
    const BLENDS_ITSELF: bool = false;

    fn fresh(_tanks: &mut Tanks, _plan: &DevicePlan, _rate: SampleRate) -> Self {
        Self::new()
    }

    fn copy_from(&mut self, old: &Self) {
        *self = *old;
    }

    fn clear(&mut self) {}

    fn shut(&mut self) {}

    fn tune(&mut self, plan: &DevicePlan, values: Values<'_>, _rate: SampleRate) {
        let DeviceSettings::Drive { distortion, .. } = plan.settings else {
            return;
        };
        let db = values.get(ParamId::DriveDb);
        self.0 = (db > 0.0).then(|| (distortion, db_to_gain(db)));
    }

    fn shape(&mut self, _around: Around<'_>, _plan: &DevicePlan, _gate: f64, buf: &mut [Frame]) {
        self.run(buf);
    }

    fn is_at_rest(&self) -> bool {
        true
    }

    fn gliding(&self) -> bool {
        false
    }

    fn reach(&self, _shut: bool, input: f64) -> f64 {
        match self.0 {
            None => input,
            // 折り返しても切っても、入った大きさを超えず、1 も超えない。ただし折り返しは、1 を足してから引くので、1 の刻みに丸まる
            // (とても小さな音では、入った大きさより大きくなる)。
            Some((Distortion::Fold, gain)) if input > 0.0 => {
                (input * gain * super::ROUNDING + f64::EPSILON).min(1.0)
            }
            Some((_, gain)) => (input * gain).min(1.0),
        }
    }

    fn gain(&self, _shut: bool) -> f64 {
        self.0.map_or(1.0, |(_, gain)| gain)
    }

    no_clock!();
    no_history!();
    no_reduction!();
    no_ceiling!();
    no_key!();
    no_latency!();
    no_sweep!();
}

/// [-1, 1] をはみ出した分を折り返す。|x| <= 1 では何もしない。
pub(super) fn fold(x: f64) -> f64 {
    1.0 - 4.0 * ((x + 1.0).rem_euclid(4.0) / 4.0 - 0.5).abs()
}

#[cfg(test)]
mod tests {
    use super::fold;

    #[test]
    fn fold_is_identity_inside_and_bounded_outside() {
        for i in -100..=100 {
            let x = f64::from(i) / 100.0;
            assert!((fold(x) - x).abs() < 1e-12);
        }
        for i in -1000..=1000 {
            assert!(fold(f64::from(i) / 50.0).abs() <= 1.0 + 1e-12);
        }
        assert!((fold(1.5) - 0.5).abs() < 1e-12);
    }
}
