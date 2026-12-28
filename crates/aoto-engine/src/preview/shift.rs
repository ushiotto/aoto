//! ファイルのレートの音を、出力のレートにする ([`Shift`])。読む側のスレッドで動く: 確保してよい。
//!
//! 補間は、サンプラーと同じ表 ([`crate::voices::kernel`])。レートが同じなら、値は 1 ビットも変わらない。

use crate::to_sample;
use crate::voices::kernel::{Kernel, Kernels};
use aoto_core::SampleRate;

/// 1 つの音を、頭から順に変えていくもの。持つのは、窓に入るフレームだけ。
#[derive(Debug)]
pub struct Shift {
    kernel: Option<&'static Kernel>,
    from: u64,
    to: u64,
    /// まだ要る入力 (左、右)。頭が、次の出力の窓の頭。はじめは、音の前の無音。
    held: [Vec<f32>; 2],
    /// 次の出力の位置の、フレームに満たない端数 (`to` 分のいくつ)。
    part: u64,
    /// `held` に届くまでに、まだ捨てる入力の数 (1 度に窓より長く進むとき)。
    skip: u64,
}

impl Shift {
    /// `from` Hz の音を `to` にするもの。`from` が 0 なら、何も出さない。
    #[must_use]
    pub fn new(from: u32, to: SampleRate) -> Self {
        let speed = f64::from(from) / f64::from(to.hz());
        let kernel = Kernels::shared().at(speed).filter(|_| from > 0);
        let before = kernel.map_or(0, |kernel| kernel.half() - 1);
        Self {
            kernel,
            from: u64::from(from),
            to: u64::from(to.hz()),
            held: [vec![0.0; before], vec![0.0; before]],
            part: 0,
            skip: 0,
        }
    }

    /// 続きの入力 `frames` を足し、そこまでで決まる出力を `out` のうしろに足す。
    pub fn push(&mut self, frames: &[[f32; 2]], out: &mut Vec<[f32; 2]>) {
        let Some(kernel) = self.kernel else {
            return;
        };
        let [left, right] = &mut self.held;
        for [l, r] in frames {
            if self.skip > 0 {
                self.skip -= 1;
                continue;
            }
            left.push(*l);
            right.push(*r);
        }
        let taps = kernel.half() * 2;
        let mut at = 0;
        while let (Some(l), Some(r)) = (left.get(at..at + taps), right.get(at..at + taps)) {
            // 端数は `to` より小さいので、商は 32 bit に収まる。
            let fraction = u32::try_from((self.part << 32) / self.to).unwrap_or(u32::MAX);
            out.push([l, r].map(|side| to_sample(kernel.read(fraction, side))));
            self.part += self.from;
            at += usize::try_from(self.part / self.to).unwrap_or(usize::MAX - taps);
            self.part %= self.to;
        }
        let gone = at.min(left.len());
        self.skip += (at - gone) as u64;
        left.drain(..gone);
        right.drain(..gone);
    }

    /// 入力は、ここで終わり。残りの出力を `out` のうしろに足す。全部の長さは、入力の長さ × 出力のレート / 入力のレートの切り上げ。
    pub fn finish(mut self, out: &mut Vec<[f32; 2]>) {
        let after = self.kernel.map_or(0, Kernel::half);
        self.push(&vec![[0.0; 2]; after], out);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shifted(input: &[[f32; 2]], from: u32, to: u32, block: usize) -> Vec<[f32; 2]> {
        let mut shift = Shift::new(from, SampleRate::clamped(to));
        let mut out = Vec::new();
        for frames in input.chunks(block) {
            shift.push(frames, &mut out);
        }
        shift.finish(&mut out);
        out
    }

    fn sine(hz: f64, rate: u32, frames: u32) -> Vec<[f32; 2]> {
        let at = |n: u32| (std::f64::consts::TAU * hz * f64::from(n) / f64::from(rate)).sin();
        (0..frames)
            .map(|n| [to_sample(at(n)), to_sample(-at(n) / 2.0)])
            .collect()
    }

    #[test]
    fn the_same_rate_changes_no_bit() {
        let input: Vec<_> = sine(997.0, 48_000, 5_000)
            .into_iter()
            .map(|frame| frame.map(|value| value * 2.0))
            .collect();
        assert_eq!(shifted(&input, 48_000, 48_000, 1_000), input);
    }

    /// 長さは切り上げで決まり、値は、入力の渡し方によらない。
    #[test]
    fn the_length_is_exact_and_the_blocks_do_not_matter() {
        for (from, to) in [
            (44_100, 48_000),
            (96_000, 44_100),
            (8_000, 48_000),
            (768_000, 44_100),
            // 窓より長く進む、ありえないレートのファイル。
            (48_000_000, 48_000),
        ] {
            for frames in [1, 7, 4_801] {
                let input = sine(100.0, from, frames);
                let whole = shifted(&input, from, to, input.len());
                let length = (u64::from(frames) * u64::from(to)).div_ceil(u64::from(from));
                assert_eq!(whole.len() as u64, length, "{from} -> {to}, {frames}");
                assert_eq!(shifted(&input, from, to, 13), whole, "{from} -> {to}");
            }
        }
    }

    /// 高さも、始まりの位置も、大きさも、左右も、そのまま。
    #[test]
    fn a_tone_keeps_its_pitch_place_and_size() {
        for (from, to) in [(44_100, 48_000), (96_000, 44_100), (8_000, 48_000)] {
            let out = shifted(&sine(440.0, from, from / 2), from, to, 1_024);
            let wanted = sine(440.0, to, to / 2);
            for (n, (out, wanted)) in out.iter().zip(&wanted).enumerate().skip(100).take(10_000) {
                for (out, wanted) in out.iter().zip(wanted) {
                    assert!((out - wanted).abs() < 1e-3, "{from} -> {to} at {n}");
                }
            }
        }
    }

    #[test]
    fn a_rate_of_zero_gives_nothing() {
        assert_eq!(shifted(&[[1.0; 2]; 100], 0, 48_000, 10), [[0.0; 2]; 0]);
    }
}
