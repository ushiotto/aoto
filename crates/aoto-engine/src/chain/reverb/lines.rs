//! 遅延線の係数: 残響時間と線の長さから決まるもの ([`Shape`])。

use super::{one_pole, Glide, BRIGHT, DARKEST, DIFFUSION, LINES, TAPS};

#[cfg(test)]
thread_local! {
    /// 係数を作った回数。
    pub(super) static SHAPES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// 線 1 組の長さから決まる係数。
#[derive(Debug, Clone)]
pub(super) struct Lines {
    /// 1 度通るたびの倍率。
    pub(super) gain: [f64; LINES],
    /// ローパスの、1 フレームで近づく割合。0 にはならない ([`DARKEST`])。
    pub(super) pass: [f64; LINES],
    /// 出口の倍率: `gain` を、線の平均の大きさが 1 になるように直したもの。
    pub(super) out: [f64; LINES],
    /// 入れる大きさ。
    pub(super) level: f64,
}

impl Lines {
    pub(super) const IDLE: Self = Self {
        gain: [0.0; LINES],
        pass: [1.0; LINES],
        out: [0.0; LINES],
        level: 0.0,
    };

    /// `lengths` フレームの線が、低い音で `decay`、[`BRIGHT`] で `bright` フレームかけて -60 dB になる係数。
    pub(super) fn new(lengths: &[usize], decay: f64, bright: f64, rate: f64) -> Self {
        let mut lines = Self::IDLE;
        let cos = (std::f64::consts::TAU * BRIGHT.min(rate * 0.4) / rate).cos();
        let each = -3.0 * std::f64::consts::LN_10;
        let slowest = one_pole(DARKEST, rate);
        let own = lines.gain.iter_mut().zip(&mut lines.pass);
        for ((gain, pass), length) in own.zip(lengths) {
            let length = *length as f64;
            *gain = (each * length / decay).exp();
            // 1 次のローパスが、[`BRIGHT`] でちょうど `ratio` 倍になる極。
            let ratio = (each * length * (1.0 / bright - 1.0 / decay)).exp().powi(2);
            *pass = if ratio < 1.0 - 1e-12 {
                // 極は `1 + e - sqrt(e(e + 2))`。1 からの差を、桁落ちしない形で求める。
                let e = ratio * (1.0 - cos) / (1.0 - ratio);
                (2.0 * e / (e + (e * (e + 2.0)).sqrt())).max(slowest)
            } else {
                1.0
            };
        }
        let kept = lines.gain.iter().map(|gain| gain * gain).sum::<f64>() / LINES as f64;
        // 左右に雑音を入れたとき、線の 1/16 ずつを読む左右の出口に、同じ大きさの雑音が出る。
        lines.level = (LINES as f64 / 2.0 * (1.0 - kept)).sqrt();
        lines.out = lines.gain.map(|gain| gain / kept.sqrt());
        lines
    }

    pub(super) fn blend(&self, next: &Self, share: f64) -> Self {
        let mix = |a: f64, b: f64| a * (1.0 - share) + b * share;
        let each = |own: &[f64; LINES], next: &[f64; LINES]| {
            let mut out = *own;
            for (x, next) in out.iter_mut().zip(next) {
                *x = mix(*x, *next);
            }
            out
        };
        Self {
            gain: each(&self.gain, &next.gain),
            pass: each(&self.pass, &next.pass),
            out: each(&self.out, &next.out),
            level: mix(self.level, next.level),
        }
    }
}

/// ある残響時間での係数。
#[derive(Debug, Clone)]
pub(super) struct Shape {
    /// 残響時間 (フレーム)。低い音と、[`BRIGHT`] で。
    pub(super) decay: [f64; 2],
    /// `taps.from` と `taps.to` の線の係数。
    pub(super) from: Lines,
    pub(super) to: Lines,
    /// 拡散の係数 ([`DIFFUSION`] まで)。
    pub(super) diffusion: f64,
}

impl Shape {
    pub(super) const IDLE: Self = Self {
        decay: [1.0; 2],
        from: Lines::IDLE,
        to: Lines::IDLE,
        diffusion: DIFFUSION,
    };

    /// `longest` は、拡散のいちばん長い遅れ。
    pub(super) fn new(decay: [f64; 2], taps: &Glide<TAPS>, longest: f64, rate: f64) -> Self {
        #[cfg(test)]
        SHAPES.set(SHAPES.get() + 1);
        let [slow, bright] = decay;
        let from = Lines::new(&taps.from, slow, bright, rate);
        Self {
            decay,
            to: if taps.from == taps.to {
                from.clone()
            } else {
                Lines::new(&taps.to, slow, bright, rate)
            },
            from,
            diffusion: DIFFUSION.min(10f64.powf(-6.0 * longest / slow)),
        }
    }

    pub(super) fn blend(&self, next: &Self, share: f64) -> Self {
        Self {
            decay: next.decay,
            from: self.from.blend(&next.from, share),
            to: self.to.blend(&next.to, share),
            diffusion: self.diffusion * (1.0 - share) + next.diffusion * share,
        }
    }
}
