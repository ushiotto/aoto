//! もとの値を、目盛りの上で動かす: ノート 1 つずつの揺れ ([`crate::voices`] の `sway.rs`) が使う。

use super::Scale;

impl Scale {
    /// 目盛り全体の `share` だけ動かすもの: 対数なら掛ける倍率、直線なら足す量 ([`Self::tilt`] に渡す)。
    pub(crate) fn lean(&self, share: f64) -> f64 {
        self.log
            .map_or(share * (self.max - self.min), |span| (share * span).exp())
    }

    /// `row` のそれぞれの値を、[`Self::lean`] の `by` だけ動かして、範囲に収める。
    ///
    /// 範囲より下 (オフと、そこへ向かう途中) の値は、下の端が動いたのと同じ割合だけ動く: オフのままなら動かず、オフから出てきても飛ばない。
    pub(crate) fn tilt(&self, row: &mut [f64], by: &[f64]) {
        let (min, max) = (self.min, self.max);
        if self.log.is_some() {
            for (own, by) in row.iter_mut().zip(by) {
                let on = (own.max(min) * by).max(min).min(max);
                *own = if *own >= min { on } else { *own * (on / min) };
            }
        } else {
            for (own, by) in row.iter_mut().zip(by) {
                *own = (*own + by).max(min).min(max);
            }
        }
    }
}
