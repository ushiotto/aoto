use crate::Error;
use std::{collections::VecDeque, f64::consts::PI};

/// モノラルの入力を逐次変換する。多チャンネルでは各チャンネルに一つずつ使う。
/// 前後はゼロ埋め。出力長は入力長 × 出力レート / 入力レートの切り上げ。
/// # Errors
/// どちらかのレートが 0 の場合。
pub fn resample(
    input: impl Iterator<Item = f64>,
    source: u32,
    target: u32,
) -> Result<impl Iterator<Item = f64>, Error> {
    if source == 0 || target == 0 {
        return Err(Error::Rate);
    }
    // 狭い方の Nyquist 周波数の 94% で切る。低域通過に合わせて窓も広げる。
    let ratio = (f64::from(target) / f64::from(source)).min(1.);
    let radius = (64 * u64::from(source)).div_ceil(u64::from(target)).max(64);
    let mut input = input.fuse();
    let mut window = VecDeque::new();
    let mut start = 0u64;
    let mut end = 0u64;
    let mut center = 0u64;
    let mut phase = 0u64;
    Ok(std::iter::from_fn(move || {
        while start < center.saturating_sub(radius) && window.pop_front().is_some() {
            start += 1;
        }
        while end <= center + radius {
            let Some(x) = input.next() else { break };
            window.push_back(x);
            end += 1;
        }
        if center >= end {
            return None;
        }
        let fraction = phase as f64 / f64::from(target);
        let mut sum = 0.;
        for (i, x) in (start..).zip(&window) {
            let distance = ((i - start) as f64 - (center - start) as f64 - fraction) * ratio;
            if distance.abs() <= 64. {
                let angle = PI * distance / 64.;
                let blackman = 0.42 + 0.5 * angle.cos() + 0.08 * (2. * angle).cos();
                let t = PI * distance * 0.94;
                let sinc = if t == 0. { 1. } else { t.sin() / t };
                sum += x * blackman * sinc;
            }
        }
        // 整数の位相で、長時間でも丸め誤差がたまらない。
        phase += u64::from(source);
        center += phase / u64::from(target);
        phase %= u64::from(target);
        Some(sum * ratio * 0.94)
    }))
}
