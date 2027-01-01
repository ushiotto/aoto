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

/// 長さ `frames` の音に見つかる頭の数の上限。
pub(crate) fn most_hits(frames: u64, rate: u32) -> u64 {
    frames.div_ceil(u64::from(rate / GAPS_PER_SECOND).max(1))
}

/// 1 ms のフレーム数。
const fn hop(rate: SampleRate) -> usize {
    (rate.hz() / 1_000) as usize
}

/// 1 ms ずつ順に見て、頭を集める。
#[derive(Debug, Clone)]
struct Scan {
    gap: u32,
    past: [f64; PAST],
    /// これまでに見た、1 ms の数とフレームの数。
    seen: usize,
    start: usize,
    found: Vec<u32>,
}

impl Scan {
    const fn new(rate: SampleRate) -> Self {
        Self {
            gap: rate.hz() / GAPS_PER_SECOND,
            past: [0.0; PAST],
            seen: 0,
            start: 0,
            found: Vec::new(),
        }
    }

    /// 次の `length` フレーム。`windows` は、チャンネルごとの、その 1 つ前のフレームからの値。
    fn look(&mut self, windows: [Option<&[f32]>; 2], length: usize) {
        let steps = |at: usize| {
            let steps = windows.iter().flatten().map(move |samples| {
                let [before, now] = [at, at + 1].map(|at| samples.get(at).copied().unwrap_or(0.0));
                f64::from(now) - f64::from(before)
            });
            steps.map(|step| step * step).sum::<f64>()
        };
        let (mut sum, mut most) = (0.0, 0.0_f64);
        for at in 0..length {
            let step = steps(at);
            sum += step;
            most = most.max(step);
        }
        let strength = sum / length as f64;
        let before = self.past.iter().copied().fold(0.0, f64::max);
        if strength > before * JUMP + FLOOR {
            // 2 乗どうしなので、1/10 は 1/100。
            let first = (0..length).find(|at| steps(*at) > most * 0.01);
            let frame = u32::try_from(self.start + first.unwrap_or(0)).unwrap_or(u32::MAX);
            let last = self.found.last();
            if last.is_none_or(|last| frame - last >= self.gap) {
                self.found.push(frame);
            }
        }
        if let Some(oldest) = self.past.get_mut(self.seen % PAST) {
            *oldest = strength;
        }
        self.seen += 1;
        self.start += length;
    }
}

/// 左右の列 (前後の無音つき) の、`frames` フレームの中の頭。
pub(crate) fn find(
    left: &[f32],
    right: Option<&[f32]>,
    frames: usize,
    rate: SampleRate,
) -> Vec<u32> {
    let hop = hop(rate).max(1);
    let mut scan = Scan::new(rate);
    for start in (0..frames).step_by(hop) {
        let end = (start + hop).min(frames);
        // 列の、`start` の 1 つ前から `end` の手前まで。
        let window = PAD_FRAMES + start - 1..PAD_FRAMES + end;
        let columns = [Some(left), right];
        let windows = columns.map(|column| column.and_then(|column| column.get(window.clone())));
        scan.look(windows, end - start);
    }
    scan.found
}

/// 音を頭から順に受け取って、打音の頭を探す。[`crate::Pcm::onsets`] と同じ答えで、持つのは 1 ms ぶんの音と、見つけた頭だけ
/// (頭は、多くても 1 秒に 20)。
#[derive(Debug)]
pub struct HitFinder {
    scan: Scan,
    hop: usize,
    /// 1 つ前のフレームと、まだ見ていないフレーム。
    left: Vec<f32>,
    right: Option<Vec<f32>>,
}

impl HitFinder {
    /// `channels` チャンネル (1 か 2) の音のもの。
    #[must_use]
    pub fn new(channels: u16, rate: SampleRate) -> Option<Self> {
        Some(Self {
            scan: Scan::new(rate),
            hop: hop(rate).max(1),
            left: vec![0.0],
            right: match channels {
                1 => None,
                2 => Some(vec![0.0]),
                _ => return None,
            },
        })
    }

    /// チャンネル交互の、次の `samples`。1 フレームの途中では切らない。
    pub fn push(&mut self, samples: &[f64]) {
        // 数でない値は、鳴らすときと同じに 0 にする。数えるのは、読み込むとき。
        crate::in_batches(samples, &mut 0, |samples| self.push_clean(samples));
    }

    /// 0 にするものはもう 0 にしてある `samples` を足す。
    pub(crate) fn push_clean(&mut self, samples: &[f32]) {
        let step = if self.right.is_some() { 2 } else { 1 };
        for frame in samples.chunks(step) {
            self.left.extend(frame.first());
            if let Some(right) = &mut self.right {
                right.extend(frame.get(1));
            }
            if self.left.len() > self.hop {
                self.look();
            }
        }
    }

    /// たまっているぶんを見て、最後のフレームだけを残す。
    fn look(&mut self) {
        let windows = [Some(self.left.as_slice()), self.right.as_deref()];
        self.scan.look(windows, self.left.len() - 1);
        for column in std::iter::once(&mut self.left).chain(&mut self.right) {
            column.drain(..column.len().saturating_sub(1));
        }
    }

    /// 見つけた頭のフレーム。
    #[must_use]
    pub fn finish(mut self) -> Vec<u32> {
        if self.left.len() > 1 {
            self.look();
        }
        self.scan.found
    }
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

    /// どう区切って渡しても、読み込んだ音と同じ頭が見つかる。
    #[test]
    fn a_stream_has_the_hits_of_the_whole_sound() {
        let left = hits(&[0, 5_000, 12_345, 20_047, 27_999], 40_013);
        let mut right = hits(&[700, 9_000, 31_000], 40_013);
        right[100] = f32::NAN;
        for (rate, stereo) in [(48_000, true), (44_100, false), (8_000, true)] {
            let rate = SampleRate::new(rate).expect("rate");
            let mixed: Vec<f64> = if stereo {
                let pairs = left.iter().zip(&right);
                pairs.flat_map(|(l, r)| [*l, *r].map(f64::from)).collect()
            } else {
                left.iter().copied().map(f64::from).collect()
            };
            let channels = 1 + u16::from(stereo);
            let mut loader = crate::Loader::new(left.len() as u64, channels, rate).expect("room");
            loader.push(&mixed);
            let whole = loader.finish().expect("a sound");
            assert!(whole.onsets().len() >= 5);
            for block in [2, 34, 1_026, 8_192, mixed.len()] {
                let mut finder = HitFinder::new(channels, rate).expect("channels");
                mixed.chunks(block).for_each(|part| finder.push(part));
                assert_eq!(finder.finish(), whole.onsets(), "{rate:?} {block}");
            }
        }
        let rate = SampleRate::new(RATE).expect("rate");
        assert!(HitFinder::new(3, rate).is_none());
        assert_eq!(HitFinder::new(1, rate).map(HitFinder::finish), Some(vec![]));
    }
}
