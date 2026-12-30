//! 歪み: 折り返すか、切る。状態は持たない。

use aoto_core::Distortion;

use super::{db_to_gain, Frame};

/// `None` なら歪みなし。
#[derive(Debug, Clone, Copy)]
pub(super) struct Drive(Option<(Distortion, f64)>);

impl Drive {
    pub(super) const fn new() -> Self {
        Self(None)
    }

    pub(super) fn tune(&mut self, distortion: Distortion, db: f64) {
        self.0 = (db > 0.0).then(|| (distortion, db_to_gain(db)));
    }

    /// [`super::Unit::reach`]。
    pub(super) fn reach(&self, input: f64) -> f64 {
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

    /// [`super::Unit::gain`]。
    pub(super) fn gain(&self) -> f64 {
        self.0.map_or(1.0, |(_, gain)| gain)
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
