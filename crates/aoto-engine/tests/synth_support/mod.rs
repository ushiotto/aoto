//! `synth_*.rs` のテストで共通に使う測定の道具。

use std::f64::consts::TAU;

pub const SR: f64 = 48_000.0;

/// 2 の累乗の長さの FFT。返すのは各 bin のパワー (0 から N/2 まで)。
pub fn power_spectrum(signal: &[f64]) -> Vec<f64> {
    let n = signal.len();
    assert!(n.is_power_of_two());
    let mut data: Vec<(f64, f64)> = signal.iter().map(|x| (*x, 0.0)).collect();
    let shift = usize::BITS - n.trailing_zeros();
    for i in 0..n {
        let j = i.reverse_bits() >> shift;
        if i < j {
            data.swap(i, j);
        }
    }
    let mut len = 2;
    while len <= n {
        let step = -TAU / len as f64;
        for chunk in data.chunks_exact_mut(len) {
            for k in 0..len / 2 {
                let (sin, cos) = (step * k as f64).sin_cos();
                let (ar, ai) = chunk[k];
                let (br, bi) = chunk[k + len / 2];
                let (tr, ti) = (br * cos - bi * sin, br * sin + bi * cos);
                chunk[k] = (ar + tr, ai + ti);
                chunk[k + len / 2] = (ar - tr, ai - ti);
            }
        }
        len *= 2;
    }
    data[..=n / 2]
        .iter()
        .map(|(re, im)| (re * re + im * im) / (n as f64 * n as f64))
        .collect()
}

/// Hann 窓をかけた信号の、周波数 `hz` の成分の大きさ。
fn magnitude_at(signal: &[f64], hz: f64) -> f64 {
    let n = signal.len() as f64;
    let (mut re, mut im) = (0.0, 0.0);
    for (i, x) in signal.iter().enumerate() {
        let window = 0.5 - 0.5 * (TAU * i as f64 / n).cos();
        let (sin, cos) = (TAU * hz * i as f64 / SR).sin_cos();
        re += x * window * cos;
        im += x * window * sin;
    }
    re.hypot(im)
}

/// `expected` Hz の近く (±`cents`) で、いちばん強い周波数を探す。
pub fn fundamental_near(signal: &[f64], expected: f64, cents: f64) -> f64 {
    let ratio = (cents / 1200.0).exp2();
    let (mut low, mut high) = (expected / ratio, expected * ratio);
    // まず粗く探してから、山の近くを 3 分探索で詰める。
    let steps = 24;
    let coarse = (0..=steps)
        .map(|i| low + (high - low) * f64::from(i) / f64::from(steps))
        .map(|hz| (magnitude_at(signal, hz), hz))
        .fold(
            (0.0, expected),
            |best, x| if x.0 > best.0 { x } else { best },
        )
        .1;
    let width = (high - low) / f64::from(steps);
    (low, high) = (coarse - width, coarse + width);
    for _ in 0..40 {
        let a = low + (high - low) / 3.0;
        let b = high - (high - low) / 3.0;
        if magnitude_at(signal, a) < magnitude_at(signal, b) {
            low = a;
        } else {
            high = b;
        }
    }
    f64::midpoint(low, high)
}

/// 2 つの周波数の差 (セント)。
pub fn cents_between(measured: f64, expected: f64) -> f64 {
    1200.0 * (measured / expected).log2()
}

pub fn db(power_ratio: f64) -> f64 {
    10.0 * power_ratio.log10()
}

pub fn rms(signal: &[f64]) -> f64 {
    (signal.iter().map(|x| x * x).sum::<f64>() / signal.len() as f64).sqrt()
}

/// 0 以上の値の整数部分。
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "テストの中で、0 以上の小さい値 (フレーム数や bin の番号) にだけ使う"
)]
pub fn whole(x: f64) -> usize {
    x as usize
}
