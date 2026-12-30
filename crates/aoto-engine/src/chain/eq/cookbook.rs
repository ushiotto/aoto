//! EQ のバンドの突き合わせの相手: RBJ の Audio EQ Cookbook の 2 次フィルターの特性。音は出さない。
//!
//! [`super`] の式とは別の道 (直接型の係数から求めた伝達関数) で同じ特性になることを、テストが見る。

use std::f64::consts::TAU;

#[derive(Debug, Clone, Copy)]
pub(super) enum Kind {
    Bell,
    LowShelf,
    HighShelf,
    LowPass,
    HighPass,
}

/// フィルター 1 つの設定。カットは `gain_db` を使わない。
#[derive(Debug, Clone, Copy)]
pub(super) struct Recipe {
    pub(super) kind: Kind,
    pub(super) freq_hz: f64,
    pub(super) q: f64,
    pub(super) gain_db: f64,
}

impl Recipe {
    /// 伝達関数の分子と分母 (`z` の 0 乗、-1 乗、-2 乗の順)。
    fn design(&self, rate: f64) -> [[f64; 3]; 2] {
        let (sin, cos) = (TAU * self.freq_hz / rate).sin_cos();
        let alpha = sin / (2.0 * self.q);
        let a = 10f64.powf(self.gain_db / 40.0);
        let tilt = 2.0 * a.sqrt() * alpha;
        let (up, down) = (a + 1.0, a - 1.0);
        let cut = [1.0 + alpha, -2.0 * cos, 1.0 - alpha];
        match self.kind {
            Kind::Bell => [
                [1.0 + alpha * a, -2.0 * cos, 1.0 - alpha * a],
                [1.0 + alpha / a, -2.0 * cos, 1.0 - alpha / a],
            ],
            Kind::LowShelf => [
                [
                    a * (up - down * cos + tilt),
                    2.0 * a * (down - up * cos),
                    a * (up - down * cos - tilt),
                ],
                [
                    up + down * cos + tilt,
                    -2.0 * (down + up * cos),
                    up + down * cos - tilt,
                ],
            ],
            Kind::HighShelf => [
                [
                    a * (up + down * cos + tilt),
                    -2.0 * a * (down + up * cos),
                    a * (up + down * cos - tilt),
                ],
                [
                    up - down * cos + tilt,
                    2.0 * (down - up * cos),
                    up - down * cos - tilt,
                ],
            ],
            Kind::LowPass => {
                let side = (1.0 - cos) / 2.0;
                [[side, 1.0 - cos, side], cut]
            }
            Kind::HighPass => {
                let side = f64::midpoint(1.0, cos);
                [[side, -(1.0 + cos), side], cut]
            }
        }
    }

    /// `hz` の正弦波が、何 dB 変わるか。
    pub(super) fn magnitude_db(&self, hz: f64, rate: f64) -> f64 {
        let w = TAU * hz / rate;
        let power = |[c0, c1, c2]: [f64; 3]| {
            let re = c0 + c1 * w.cos() + c2 * (2.0 * w).cos();
            let im = c1 * w.sin() + c2 * (2.0 * w).sin();
            re * re + im * im
        };
        let [above, below] = self.design(rate);
        10.0 * (power(above) / power(below)).log10()
    }
}
