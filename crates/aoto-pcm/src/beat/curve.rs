//! 拍の手がかりの曲線: 3 つの帯の強さが、5 ms ごとにどれだけ増えたか。
//!
//! 打音の頭 ([`crate::HitFinder`]) だけでは足りない: 急に強くならない音 (和音、やわらかい低音) には、頭が見つからない。

use aoto_core::SampleRate;

/// 1 秒に書く点の数。
pub(crate) const PER_SECOND: usize = 200;
/// 帯の数: 低 (キック、低音)、中、高 (スネア、ハット)。
pub(crate) const BANDS: usize = 3;
/// 帯の境 (Hz)。
const EDGES: [f64; 2] = [150.0, 2_500.0];
/// 全体の強さの、これだけ下までは、どの帯でも増えたとみなさない (雑音の床を、打音と取り違えない)。
const FLOOR: f64 = 0.02;
/// 増え方を見る間 (点の数)。
const APART: usize = 2;

/// 増えたとみなす、いちばん小さい増え方 (帯のふつうの強さに対して)。
const LEAST: f64 = 0.03;

/// 帯ごとの、強さをならす長さ (点の数)。低い音の 1 周期より短いと、伸びているだけの音が、さざ波のように増えて見える。
const CALM: [usize; BANDS] = [4, 4, 1];

/// 低域を通す 1 次のフィルターを 2 つ並べたもの。
#[derive(Debug, Clone, Copy, Default)]
struct Low([f64; 2]);

impl Low {
    fn pass(&mut self, input: f64, share: f64) -> f64 {
        let [first, second] = &mut self.0;
        *first += share * (input - *first);
        *second += share * (*first - *second);
        *second
    }
}

/// 帯ごとの強さ (振幅) を、1/200 秒ごとに書く。
#[derive(Debug)]
pub(crate) struct Bands {
    stereo: bool,
    rate: u64,
    shares: [f64; 2],
    filters: [[Low; 2]; 2],
    sums: [f64; BANDS],
    /// いまの点に足したフレームの数と、受け取ったフレームの数。
    inside: u32,
    frames: u64,
    points: Vec<[f32; BANDS]>,
}

impl Bands {
    pub(crate) fn new(channels: u16, rate: SampleRate) -> Self {
        let share = |edge: f64| {
            // 1 次のフィルターの係数の、三角関数を使わない近似。
            let turn = std::f64::consts::TAU * edge / f64::from(rate.hz());
            turn / (1.0 + turn)
        };
        Self {
            stereo: channels == 2,
            rate: u64::from(rate.hz()),
            shares: EDGES.map(share),
            filters: [[Low::default(); 2]; 2],
            sums: [0.0; BANDS],
            inside: 0,
            frames: 0,
            points: Vec::new(),
        }
    }

    pub(crate) const fn frames(&self) -> u64 {
        self.frames
    }

    pub(crate) fn push(&mut self, samples: &[f32]) {
        let step = if self.stereo { 2 } else { 1 };
        for frame in samples.chunks_exact(step) {
            for (sample, [low, middle]) in frame.iter().zip(&mut self.filters) {
                let sample = f64::from(*sample);
                let bass = low.pass(sample, self.shares[0]);
                let below = middle.pass(sample, self.shares[1]);
                let parts = [bass, below - bass, sample - below];
                for (sum, part) in self.sums.iter_mut().zip(parts) {
                    *sum += part * part;
                }
            }
            self.inside += 1;
            self.frames += 1;
            let edge = (self.points.len() as u64 + 1) * self.rate / PER_SECOND as u64;
            if self.frames >= edge {
                let inside = f64::from(self.inside);
                self.points
                    .push(self.sums.map(|sum| narrow((sum / inside).sqrt())));
                self.sums = [0.0; BANDS];
                self.inside = 0;
            }
        }
    }

    pub(crate) fn finish(self) -> Vec<[f32; BANDS]> {
        self.points
    }
}

/// 0 以上の数の、整数のところ。
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "点とフレームの番号は、0 以上で小さい (負の数と NaN は 0 になる)"
)]
pub(super) const fn whole(x: f64) -> usize {
    x as usize
}

#[expect(clippy::cast_possible_truncation, reason = "32-bit float で足りる")]
pub(crate) const fn narrow(value: f64) -> f32 {
    value as f32
}

/// 打音 1 つの、ふつうの大きさ (4 点の和)。大きいものほど重く数えた平均。
pub(super) fn usual_hit<T: Copy + Into<f64>>(band: &[T]) -> f64 {
    let wide = band.windows(4);
    let wide = wide.map(|near| near.iter().map(|x| (*x).into()).sum::<f64>());
    let (sum, squares) = wide.fold((0.0, 0.0), |sum, x| (sum.0 + x, sum.1 + x * x));
    if sum > 0.0 {
        squares / sum
    } else {
        0.0
    }
}

/// 帯ごとの増え方と、その和。どれも平均が 1 (音のない帯は 0)。
pub(crate) struct Curve {
    pub(crate) bands: [Vec<f32>; BANDS],
    pub(crate) whole: Vec<f32>,
}

impl Curve {
    pub(crate) fn new(points: &[[f32; BANDS]]) -> Self {
        let count = points.len().max(1) as f64;
        let means = [0, 1, 2].map(|band: usize| {
            let sizes = points.iter().filter_map(|point| point.get(band));
            sizes.map(|size| f64::from(*size)).sum::<f64>() / count
        });
        let loud = means.iter().sum::<f64>();
        let bands: [Vec<f32>; BANDS] = [0, 1, 2].map(|band: usize| {
            let mean = means.get(band).copied().unwrap_or(0.0);
            let floor = mean * 0.05 + loud * FLOOR;
            let calm = CALM.get(band).copied().unwrap_or(1);
            let size = |at: usize| {
                let size = points.get(at).and_then(|point| point.get(band));
                size.copied().map_or(0.0, f64::from)
            };
            // ほとんど変わらない音 (伸びる和音のうなり) は、増えていない。
            let least = LEAST * (mean + floor).sqrt();
            let (mut sum, mut all) = (0.0, 0.0);
            let mut before = [floor.sqrt(); APART];
            // 長い音でも小さく済むように、途中の値は列にしない。
            let rises = (0..points.len()).map(|at| {
                sum += size(at) - at.checked_sub(calm).map_or(0.0, size);
                // 平方根で、大きい音だけが効くのを抑える。
                let now = (sum.max(0.0) / calm as f64 + floor).sqrt();
                let rise = (now - before[0] - least).max(0.0);
                before.rotate_left(1);
                before[APART - 1] = now;
                all += rise;
                narrow(rise)
            });
            let mut rises: Vec<f32> = rises.collect();
            let mean = all / count;
            let unit = narrow(if mean > 0.0 { 1.0 / mean } else { 0.0 });
            for rise in &mut rises {
                *rise *= unit;
            }
            rises
        });
        let [low, middle, high] = &bands;
        let whole = low.iter().zip(middle).zip(high);
        let whole = whole.map(|((low, middle), high)| (low + middle + high) / 3.0);
        Self {
            whole: whole.collect(),
            bands,
        }
    }
}
