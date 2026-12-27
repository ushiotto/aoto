//! 打音の頭を探す。音を伸び縮みさせるとき (ワープ) に、頭をそのまま残すため。拍やテンポは、ここでは求めない。
//!
//! 隣のフレームとの差 (低い音ほど小さくなる) の強さを 1 ms ごとに見て、直前の 20 ms のどこよりも [`JUMP`] 倍を超えて強くなったところを
//! 頭とする。その 1 ms の中で、差がはじめて最大の 1/10 を超えたフレームが、頭のフレーム。
//!
//! 使う計算は、足し算・掛け算・比較だけ: どの OS でも同じ答えになる。

use aoto_core::SampleRate;

use crate::PAD_FRAMES;

/// 頭は、多くても 1 秒にこれだけ (50 ms に 1 つ)。それより近い頭は、前の頭の続きとみなす。
const GAPS_PER_SECOND: u32 = 20;
/// 強さ (2 乗) が、直前の何倍を超えたら頭か (約 9 dB)。
const JUMP: f64 = 8.0;
/// これより弱い差 (2 乗。約 -70 dB) は、無音とみなす。
const FLOOR: f64 = 1e-7;
/// 比べる、直前の区間の数。
const PAST: usize = 20;

/// 1 ms のフレーム数。
const fn hop(rate: SampleRate) -> usize {
    (rate.hz() / 1_000) as usize
}

/// 左右の列 (前後の無音つき) の、`frames` フレームの中の頭。
pub(crate) fn find(
    left: &[f32],
    right: Option<&[f32]>,
    frames: usize,
    rate: SampleRate,
) -> Vec<u32> {
    let hop = hop(rate).max(1);
    let gap = rate.hz() / GAPS_PER_SECOND;
    let mut found: Vec<u32> = Vec::new();
    let mut past = [0.0_f64; PAST];
    let columns = [Some(left), right];
    for (index, start) in (0..frames).step_by(hop).enumerate() {
        let end = (start + hop).min(frames);
        // 列の、`start` の 1 つ前から `end` の手前まで。
        let window = PAD_FRAMES + start - 1..PAD_FRAMES + end;
        let windows = columns.map(|column| column.and_then(|column| column.get(window.clone())));
        let steps = |at: usize| {
            let steps = windows.iter().flatten().map(move |samples| {
                let [before, now] = [at, at + 1].map(|at| samples.get(at).copied().unwrap_or(0.0));
                f64::from(now) - f64::from(before)
            });
            steps.map(|step| step * step).sum::<f64>()
        };
        let (mut sum, mut most) = (0.0, 0.0_f64);
        for at in 0..end - start {
            let step = steps(at);
            sum += step;
            most = most.max(step);
        }
        let strength = sum / (end - start) as f64;
        let before = past.iter().copied().fold(0.0, f64::max);
        if strength > before * JUMP + FLOOR {
            // 2 乗どうしなので、1/10 は 1/100。
            let first = (0..end - start).find(|at| steps(*at) > most * 0.01);
            let frame = u32::try_from(start + first.unwrap_or(0)).unwrap_or(u32::MAX);
            if found.last().is_none_or(|last| frame - last >= gap) {
                found.push(frame);
            }
        }
        if let Some(oldest) = past.get_mut(index % PAST) {
            *oldest = strength;
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: u32 = 48_000;

    fn onsets(samples: &[f32], right: Option<&[f32]>) -> Vec<usize> {
        let padded = |samples: &[f32]| {
            let pad = vec![0.0; PAD_FRAMES];
            [&pad, samples, &pad].concat()
        };
        let rate = SampleRate::new(RATE).expect("rate");
        let right = right.map(padded);
        let found = find(&padded(samples), right.as_deref(), samples.len(), rate);
        found.into_iter().map(|at| at as usize).collect()
    }

    /// 減っていく音を、`at` のそれぞれで叩く。
    fn hits(at: &[usize], frames: usize) -> Vec<f32> {
        let mut out = vec![0.0; frames];
        for start in at {
            for (n, out) in out[*start..].iter_mut().take(4_000).enumerate() {
                let t = n as f32 / RATE as f32;
                *out += 0.5 * (-t / 0.02).exp() * (t * 6_000.0).cos();
            }
        }
        out
    }

    #[test]
    fn every_hit_is_found_at_its_first_frame() {
        let at = [0, 5_000, 12_345, 20_047, 27_999];
        let samples = hits(&at, 40_000);
        assert_eq!(onsets(&samples, None), at);
        let silence = vec![0.0; 40_000];
        assert_eq!(onsets(&silence, Some(&samples)), at);
    }

    #[test]
    fn silence_and_a_steady_tone_have_no_hit_after_their_start() {
        assert_eq!(onsets(&vec![0.0; 48_000], None), []);
        let tone = |n: usize| (n as f32 * 0.03).sin() * 0.5;
        let tone: Vec<f32> = (0..48_000).map(tone).collect();
        assert_eq!(onsets(&tone, None).len(), 1);
    }

    /// 細かく叩き続けても、数は長さで決まる上限まで。
    #[test]
    fn hits_closer_than_the_gap_are_one_and_the_number_is_bounded() {
        let at: Vec<usize> = (0..400).map(|n| n * 1_100).collect();
        let found = onsets(&hits(&at, 450_000), None);
        assert!(found.windows(2).all(|pair| pair[1] - pair[0] >= 2_400));
        assert!(found.len() <= 450_000 / 2_400 + 1);
        assert_eq!(onsets(&[0.5], None), [0]);
    }
}
