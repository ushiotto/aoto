//! 耳に聞こえる大きさ (LUFS) と、サンプルのあいだまで見たピーク (dBTP)。書き出しながら、少しずつ渡して測る。
//!
//! - 大きさは ITU-R BS.1770-4: 重みを付けた (K 特性) 音の、400 ms のかたまりを 100 ms ごとに見て、-70 LUFS より小さいところと、残りの平均より
//!   10 LU 小さいところを除いた平均。
//! - 大きさの幅 (LRA) は EBU Tech 3342: 3 秒のかたまりを同じように見て、下から 10 % と 95 % の差。
//! - ピークは、サンプルのあいだを [`FINER`] 倍細かく補って見る。
//!
//! 使うメモリは、長さによらない: かたまりは、0.01 LU ごとの箱に、数と、そのままの和を入れる。箱に分けて変わるのは、境のかたまりを
//! 数えるかどうかだけ。渡し方の切れ目によらず、結果は 1 ビットも違わない。

use std::f64::consts::PI;

pub mod heard;

/// 1 秒に見るかたまりの数。
const HOPS_PER_SECOND: u32 = 10;
/// 400 ms と 3 秒は、かたまりの頭の間隔 (100 ms) いくつぶんか。
const BLOCK: usize = 4;
const SHORT: usize = 30;

/// 数えるいちばん小さい大きさ (LUFS)。
const FLOOR: f64 = -70.0;
/// 残りの平均より、これだけ小さいところは除く (LU)。大きさと、大きさの幅。
const GATE: f64 = -10.0;
const RANGE_GATE: f64 = -20.0;

/// 箱 1 つの幅は 1/100 LU。いちばん上の箱 (+50 LUFS) には、それより大きいものも入る。
const BINS_PER_LU: f64 = 100.0;
const BINS: usize = 12_000;

/// 補う細かさ。
const FINER: usize = 8;
/// 補う点 1 つに使うサンプル数。前後に半分ずつ。
const TAPS: usize = 48;
/// これより小さい超え方 (0.004 dB) は、見つけなくてよい。
const CLOSE: f32 = 1.0005;
/// まとめて補うフレーム数。
const RUN: usize = 64;

/// 2 次のフィルター。左右を 1 度に進める。
///
/// 出力を戻さずに、2 つの状態だけで次の状態を作る形: 前のフレームを待つ計算が短く、そのぶん速い。
#[derive(Debug, Clone, Copy)]
struct Biquad {
    b: [f64; 3],
    a: [f64; 2],
    z: [[f64; 2]; 2],
}

impl Biquad {
    const fn new(b: [f64; 3], a: [f64; 2]) -> Self {
        Self {
            b,
            a,
            z: [[0.0; 2]; 2],
        }
    }

    #[inline]
    fn next(&mut self, [left, right]: [f64; 2]) -> [f64; 2] {
        let ([b0, b1, b2], [a1, a2]) = (self.b, self.a);
        let (on_first, on_second) = (b1 - a1 * b0, b2 - a2 * b0);
        let [[l1, r1], [l2, r2]] = self.z;
        self.z = [
            [
                (on_first * left + l2) - a1 * l1,
                (on_first * right + r2) - a1 * r1,
            ],
            [on_second * left - a2 * l1, on_second * right - a2 * r1],
        ];
        [b0 * left + l1, b0 * right + r1]
    }
}

/// K 特性の 2 段。BS.1770-4 の表は 48 kHz のものだけなので、同じ応答になるアナログの形から、どのレートのものも作る。
fn weighting(sample_rate: u32) -> [Biquad; 2] {
    let warp = |hz: f64, rate: f64| (PI * hz / rate).tan();
    let rate = f64::from(sample_rate);
    let shelf = {
        const HZ: f64 = 1_681.974_450_955_533;
        const Q: f64 = 0.707_175_236_955_419_6;
        const DB: f64 = 3.999_843_853_973_347;
        let k = warp(HZ, rate);
        let high = 10.0_f64.powf(DB / 20.0);
        let middle = high.powf(0.499_666_774_154_541_6);
        let whole = 1.0 + k / Q + k * k;
        Biquad::new(
            [
                (high + middle * k / Q + k * k) / whole,
                2.0 * (k * k - high) / whole,
                (high - middle * k / Q + k * k) / whole,
            ],
            [2.0 * (k * k - 1.0) / whole, (1.0 - k / Q + k * k) / whole],
        )
    };
    let low_cut = {
        const HZ: f64 = 38.135_470_876_024_44;
        const Q: f64 = 0.500_327_037_323_877_3;
        let whole = |rate| {
            let k = warp(HZ, rate);
            1.0 + k / Q + k * k
        };
        let (k, own) = (warp(HZ, rate), whole(rate));
        // 表の分子は 1, -2, 1。どのレートでも、通すところの大きさを、表のものにそろえる。
        let gain = whole(48_000.0) / own;
        Biquad::new(
            [gain, -2.0 * gain, gain],
            [2.0 * (k * k - 1.0) / own, (1.0 - k / Q + k * k) / own],
        )
    };
    [shelf, low_cut]
}

/// 平均の 2 乗 (左右の和) の、大きさ (LUFS)。
fn lufs(power: f64) -> f64 {
    -0.691 + 10.0 * power.log10()
}

/// かたまりの大きさの散らばり。
#[derive(Debug, Clone)]
struct Spread {
    /// 箱ごとの、かたまりの数と、2 乗平均の和。
    bins: Vec<(u64, f64)>,
}

impl Spread {
    fn new() -> Self {
        Self {
            bins: vec![(0, 0.0); BINS],
        }
    }

    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "正の数。大きすぎれば usize の端に寄り、いちばん上の箱に入る"
    )]
    fn add(&mut self, power: f64) {
        let above = lufs(power) - FLOOR;
        // ちょうど -70 LUFS と、無音 (負の無限大) は数えない。
        if above > 0.0 {
            let at = ((above * BINS_PER_LU) as usize).min(BINS - 1);
            if let Some((count, sum)) = self.bins.get_mut(at) {
                *count += 1;
                *sum += power;
            }
        }
    }

    fn clear(&mut self) {
        self.bins.fill((0, 0.0));
    }

    /// 平均より `gate` LU 小さいところまでの、空でない箱。
    fn above(&self, gate: f64) -> impl Iterator<Item = (u64, f64)> + '_ {
        let used = || self.bins.iter().copied().filter(|(count, _)| *count > 0);
        let least = mean(used()).map_or(0.0, |own| own * 10.0_f64.powf(gate / 10.0));
        used().filter(move |(count, sum)| sum / *count as f64 > least)
    }

    fn loudness(&self) -> Option<f64> {
        mean(self.above(GATE)).map(lufs)
    }

    fn range(&self) -> Option<f64> {
        let count: u64 = self.above(RANGE_GATE).map(|own| own.0).sum();
        // 小さいほうから数えて、`share` のところの大きさ。
        let at = |share: u64| {
            let place = (count.checked_sub(1)? * share + 50) / 100;
            let mut before = 0;
            let found = self.above(RANGE_GATE).find(|(own, _)| {
                before += own;
                before > place
            });
            found.map(|(count, sum)| lufs(sum / count as f64))
        };
        Some(at(95)? - at(10)?)
    }
}

fn mean(bins: impl Iterator<Item = (u64, f64)>) -> Option<f64> {
    let (count, sum) = bins.fold((0, 0.0), |(count, sum), own| (count + own.0, sum + own.1));
    (count > 0).then_some(sum / count as f64)
}

/// サンプルのあいだまで見たピーク。左右の大きいほう。
#[derive(Debug, Clone)]
pub struct TruePeak {
    /// サンプルのあいだの点ごとの重み。サンプルちょうどの点は、サンプルそのもの。真ん中、1/4 と 3/4、1/8 おきの残り、の順。
    phases: [[f32; TAPS]; FINER - 1],
    /// 補った値は、前後のサンプルのいちばん大きいものの、この倍までにしかならない。
    reach: f32,
    slack: Slack,
    /// 左右の、前の [`TAPS`] - 1 サンプルと、まだ補っていない続き。
    held: [[f32; TAPS - 1 + RUN]; 2],
    /// 続きの長さ。
    fresh: usize,
    peak: f32,
}

impl Default for TruePeak {
    fn default() -> Self {
        let shares = [4.0, 2.0, 6.0, 1.0, 3.0, 5.0, 7.0].map(|at| at / FINER as f64);
        let phases = shares.map(between);
        let sums = phases.iter().map(|own| own.iter().map(|x| x.abs()).sum());
        let slack = phases.iter().zip(shares);
        let slack = slack.map(|(phase, share)| Slack::of(phase, share)).fold(
            Slack {
                bend: 0.0,
                lean: 0.0,
            },
            |most, own| Slack {
                bend: most.bend.max(own.bend),
                lean: most.lean.max(own.lean),
            },
        );
        Self {
            phases,
            // 和の丸めのぶん、少し大きく見ておく。
            reach: sums.fold(0.0, f32::max) * 1.001,
            slack,
            held: [[0.0; TAPS - 1 + RUN]; 2],
            fresh: 0,
            peak: 0.0,
        }
    }
}

impl TruePeak {
    /// ステレオ interleaved の続き。
    pub fn add(&mut self, samples: &[f32]) {
        let mut rest = samples.as_chunks::<2>().0;
        while !rest.is_empty() {
            let (now, later) = rest.split_at((RUN - self.fresh).min(rest.len()));
            let [on_left, on_right] = &mut self.held;
            let places = on_left.iter_mut().zip(on_right);
            for (place, frame) in places.skip(TAPS - 1 + self.fresh).zip(now) {
                (*place.0, *place.1) = (frame[0], frame[1]);
            }
            self.fresh += now.len();
            if self.fresh == RUN {
                self.look();
            }
            rest = later;
        }
    }

    /// 溜めた続きのぶんを補って、前へ送る。
    ///
    /// 粗いほうから細かくしていき、いまのピークに届かないと分かったところでやめる。帯域のある音の頂点は、2 倍に細かくした点の
    /// 1 / cos(π/4) = 1.41 倍、4 倍に細かくした点の 1 / cos(π/8) = 1.08 倍までにしかならない (少し大きく見ておく)。
    fn look(&mut self) {
        let [left, right] = &self.held;
        // 中央に置いたトラックは、左右が同じ。
        let own = self.risen(left, self.peak);
        self.peak = if left == right {
            own
        } else {
            self.risen(right, own)
        };
        for held in &mut self.held {
            held.copy_within(RUN.., 0);
        }
        self.fresh = 0;
    }

    /// `held` の続きのぶんも見た、`peak` からのピーク。
    fn risen(&self, held: &[f32; TAPS - 1 + RUN], peak: f32) -> f32 {
        let mut most = largest(held);
        let mut peak = peak.max(most);
        let step = steps(held);
        let bend = steps(&step);
        // 最後の 1 つは、まだ来ていないサンプルとの差なので見ない。
        let bend = bend.split_at(bend.len() - 2).0;
        let above = self.slack.bend * largest(bend) + self.slack.lean * largest(&step);
        if most + above <= peak * CLOSE {
            return peak;
        }
        let (half, finer) = self.phases.split_at(1);
        let (quarters, eighths) = finer.split_at(2);
        let reaches = [self.reach, 1.5, 1.1];
        for (phases, reach) in [half, quarters, eighths].into_iter().zip(reaches) {
            if most * reach <= peak * CLOSE {
                break;
            }
            for phase in phases {
                most = most.max(largest(&filled(held, phase)));
            }
            peak = peak.max(most);
        }
        peak
    }

    /// 前に呼んでから見えたピーク (1.0 が 0 dB)。ここから数え直す。
    ///
    /// まだ補っていない、多くて [`TAPS`] / 2 + [`RUN`] サンプルのぶんは、次に見える。
    const fn take(&mut self) -> f32 {
        std::mem::replace(&mut self.peak, 0.0)
    }

    /// ピーク (dBTP)。無音なら `None`。最後のサンプルのあとは無音として、残りを補う。
    #[must_use]
    pub fn finish(mut self) -> Option<f64> {
        self.add(&[0.0; (TAPS - 1 + RUN) * 2]);
        (self.peak > 0.0).then(|| 20.0 * f64::from(self.peak).log10())
    }
}

/// まとめて比べる数。
const LANES: usize = 8;

/// 絶対値のいちばん大きいもの。
fn largest(samples: &[f32]) -> f32 {
    let (whole, rest) = samples.as_chunks::<LANES>();
    let mut most = [0.0_f32; LANES];
    for own in whole {
        for (most, own) in most.iter_mut().zip(own) {
            *most = most.max(own.abs());
        }
    }
    let rest = rest.iter().chain(&most);
    rest.fold(0.0, |most, own| most.max(own.abs()))
}

/// 隣り合う値の差。いちばん後ろは 0。
fn steps(own: &[f32; TAPS - 1 + RUN]) -> [f32; TAPS - 1 + RUN] {
    let mut steps = [0.0; TAPS - 1 + RUN];
    let pairs = own.iter().zip(own.iter().skip(1));
    for (step, (from, to)) in steps.iter_mut().zip(pairs) {
        *step = to - from;
    }
    steps
}

/// 補った値が、両隣のサンプルを結ぶ直線から、どれだけ離れうるか: サンプルの差の差のいちばん大きいものの `bend` 倍と、
/// 差のいちばん大きいものの `lean` 倍の和まで。
#[derive(Debug, Clone, Copy)]
struct Slack {
    bend: f32,
    lean: f32,
}

impl Slack {
    /// 重みから直線の重みを引いた残りは、和が 0。差の差ごとにまとめ直せるように、傾きのずれ (`lean`) を除くと、2 度足し込んだ重みの
    /// 大きさの和が `bend` になる。
    fn of(phase: &[f32; TAPS], share: f64) -> Self {
        let near = TAPS / 2 - 1;
        let mut rest = phase.map(f64::from);
        let slope: f64 = (0..TAPS)
            .zip(rest)
            .map(|(at, own)| own * (at as f64 - near as f64))
            .sum();
        let (mut line, mut sum, mut bend) = ([1.0 - slope, slope].into_iter(), 0.0, 0.0);
        for own in rest.iter_mut().skip(near) {
            *own -= line.next().unwrap_or(0.0);
        }
        let mut twice = 0.0_f64;
        for own in rest {
            sum += own;
            twice += sum;
            bend += twice.abs();
        }
        #[expect(
            clippy::cast_possible_truncation,
            reason = "上限として、少し大きく見ておく"
        )]
        let above = |own: f64| (own * 1.001) as f32;
        Self {
            bend: above(bend),
            lean: above((slope - share).abs()),
        }
    }
}

/// `phase` のところを補った、続きのサンプル数だけの値。
fn filled(held: &[f32; TAPS - 1 + RUN], phase: &[f32; TAPS]) -> [f32; RUN] {
    let mut sums = [0.0_f32; RUN];
    for (weight, from) in phase.iter().zip(held.array_windows::<RUN>()) {
        for (sum, sample) in sums.iter_mut().zip(from) {
            *sum += weight * sample;
        }
    }
    sums
}

/// サンプルとサンプルの、`share` (0 から 1) のところの値を作る重み (窓を掛けた sinc)。
#[expect(
    clippy::cast_possible_truncation,
    reason = "重みは f32 で足りる: 丸めの誤差は 0.0001 dB より小さい"
)]
fn between(share: f64) -> [f32; TAPS] {
    /// カイザー窓の形。
    const SHAPE: f64 = 3.0;
    let half = TAPS as f64 / 2.0;
    let mut own = [0.0_f64; TAPS];
    for (at, weight) in own.iter_mut().enumerate() {
        let x = at as f64 - (half - 1.0) - share;
        let sinc = if x == 0.0 {
            1.0
        } else {
            (PI * x).sin() / (PI * x)
        };
        let edge = (1.0 - (x / half).powi(2)).max(0.0).sqrt();
        *weight = sinc * bessel(SHAPE * edge) / bessel(SHAPE);
    }
    let whole: f64 = own.iter().sum();
    own.map(|weight| (weight / whole) as f32)
}

/// 0 次の変形ベッセル関数。
fn bessel(x: f64) -> f64 {
    let (mut term, mut sum) = (1.0, 1.0);
    for at in 1..40 {
        term *= (x / 2.0 / f64::from(at)).powi(2);
        sum += term;
    }
    sum
}

/// 測った大きさ。どれも、測れなければ `None`。
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Loudness {
    /// 全体の大きさ (LUFS)。0.4 秒より短いか、どこも -70 LUFS を超えなければ、測れない。
    pub lufs: Option<f64>,
    /// 大きさの幅 (LU)。3 秒より短ければ、測れない。
    pub range_lu: Option<f64>,
    /// サンプルのあいだまで見たピーク (dBTP)。無音なら `None`。
    pub true_peak_db: Option<f64>,
}

/// 少しずつ渡された音の [`Loudness`]。
#[derive(Debug, Clone)]
pub struct LoudnessMeter {
    gated: Gated,
    peak: TruePeak,
}

impl LoudnessMeter {
    #[must_use]
    pub fn new(sample_rate: u32) -> Self {
        Self {
            gated: Gated::new(sample_rate),
            peak: TruePeak::default(),
        }
    }

    /// ステレオ interleaved の続き。
    pub fn add(&mut self, samples: &[f32]) {
        self.gated.add(samples);
        self.peak.add(samples);
    }

    #[must_use]
    pub fn finish(self) -> Loudness {
        Loudness {
            lufs: self.gated.lufs(),
            range_lu: self.gated.range_lu(),
            true_peak_db: self.peak.finish(),
        }
    }
}

/// 重みを付けた音の、100 ms ごとの 2 乗和。
#[derive(Debug, Clone)]
struct Weighted {
    filters: [Biquad; 2],
    /// 100 ms のフレーム数と、いまの 100 ms に入れた数、その 2 乗和。
    hop: u32,
    filled: u32,
    sum: f64,
}

impl Weighted {
    fn new(sample_rate: u32) -> Self {
        Self {
            filters: weighting(sample_rate.max(1)),
            hop: sample_rate
                .saturating_add(HOPS_PER_SECOND / 2)
                .div_euclid(HOPS_PER_SECOND)
                .max(1),
            filled: 0,
            sum: 0.0,
        }
    }

    /// `frames` のうち、いまの 100 ms に入るぶんと、残り。
    fn split<'a>(&self, frames: &'a [[f32; 2]]) -> (&'a [[f32; 2]], &'a [[f32; 2]]) {
        let left = usize::try_from(self.hop - self.filled).unwrap_or(usize::MAX);
        frames.split_at(left.min(frames.len()))
    }

    /// いまの 100 ms の続き ([`split`](Self::split) の前半)。そろったら、その 2 乗和。
    fn add(&mut self, now: &[[f32; 2]]) -> Option<f64> {
        let ([mut first, mut second], mut sum) = (self.filters, self.sum);
        for frame in now {
            let [left, right] = second.next(first.next(frame.map(f64::from)));
            sum += left * left + right * right;
        }
        (self.filters, self.sum) = ([first, second], sum);
        self.filled += u32::try_from(now.len()).unwrap_or(u32::MAX);
        (self.filled == self.hop).then(|| {
            self.restart();
            sum
        })
    }

    /// 途中の 100 ms を捨てて、ここから数え直す。フィルターの状態は続ける (音は途切れていない)。
    const fn restart(&mut self) {
        (self.filled, self.sum) = (0, 0.0);
    }

    /// 長く動かし続けるときに、100 ms ごとに呼ぶ。無音のあとのフィルターを、非正規化数のまま残さず、ちょうど 0 にする。
    /// 数でない値が入っていたら、まっさらに戻す: そのままでは、あとの音がすべて測れない。
    fn settle(&mut self) {
        let states = self.filters.iter_mut().flat_map(|own| &mut own.z);
        for state in states.flatten() {
            if !state.is_finite() || state.abs() < crate::QUIET {
                *state = 0.0;
            }
        }
    }
}

/// 100 ms ごとの 2 乗平均の、直近の 3 秒。
#[derive(Debug, Clone)]
struct Recent {
    /// 古い順。
    hops: [f64; SHORT],
    heard: usize,
}

impl Recent {
    const NONE: Self = Self {
        hops: [0.0; SHORT],
        heard: 0,
    };

    /// `hop` は、2 乗平均でも、いつも同じ長さの 2 乗和でもよい。
    fn add(&mut self, hop: f64) {
        self.hops.rotate_left(1);
        if let Some(last) = self.hops.last_mut() {
            *last = hop;
        }
        self.heard = (self.heard + 1).min(SHORT);
    }

    /// 最後の `N` 個の和。まだそろっていなければ `None`。
    fn sum<const N: usize>(&self) -> Option<f64> {
        let own = self.hops.last_chunk::<N>();
        own.filter(|_| self.heard >= N).map(|own| own.iter().sum())
    }
}

/// 大きさと、その幅だけ (ピークは見ない)。
#[derive(Debug, Clone)]
pub struct Gated {
    weighted: Weighted,
    recent: Recent,
    blocks: Spread,
    shorts: Spread,
}

impl Gated {
    #[must_use]
    pub fn new(sample_rate: u32) -> Self {
        Self {
            weighted: Weighted::new(sample_rate),
            recent: Recent::NONE,
            blocks: Spread::new(),
            shorts: Spread::new(),
        }
    }

    /// ステレオ interleaved の続き。
    pub fn add(&mut self, samples: &[f32]) {
        let mut rest = samples.as_chunks::<2>().0;
        while !rest.is_empty() {
            let (now, later) = self.weighted.split(rest);
            if let Some(sum) = self.weighted.add(now) {
                self.turn(sum);
            }
            rest = later;
        }
    }

    /// 100 ms がそろった。
    fn turn(&mut self, sum: f64) {
        self.recent.add(sum);
        let hop = f64::from(self.weighted.hop);
        if let Some(sum) = self.recent.sum::<BLOCK>() {
            self.blocks.add(sum / (BLOCK as f64 * hop));
        }
        if let Some(sum) = self.recent.sum::<SHORT>() {
            self.shorts.add(sum / (SHORT as f64 * hop));
        }
    }

    /// 全体の大きさ (LUFS)。
    #[must_use]
    pub fn lufs(&self) -> Option<f64> {
        self.blocks.loudness()
    }

    /// 大きさの幅 (LU)。
    #[must_use]
    pub fn range_lu(&self) -> Option<f64> {
        self.shorts.range()
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    /// BS.1770-4 の表 1 と表 2 (48 kHz)。
    #[test]
    fn the_filters_at_48_khz_are_the_ones_of_the_standard() {
        let table = [
            (
                [
                    1.535_124_859_586_97,
                    -2.691_696_189_406_38,
                    1.198_392_810_852_85,
                ],
                [-1.690_659_293_182_41, 0.732_480_774_215_85],
            ),
            (
                [1.0, -2.0, 1.0],
                [-1.990_047_454_833_98, 0.990_072_250_366_21],
            ),
        ];
        for (own, (b, a)) in weighting(48_000).iter().zip(table) {
            for (own, told) in own.b.iter().chain(&own.a).zip(b.iter().chain(&a)) {
                assert!((own - told).abs() < 1e-8, "{own} {told}");
            }
        }
    }

    /// K 特性の大きさ (dB)。
    fn response(rate: u32, hz: f64) -> f64 {
        let w = 2.0 * PI * hz / f64::from(rate);
        let size = |own: [f64; 3]| {
            let part = |f: fn(f64) -> f64| own[0] + own[1] * f(w) + own[2] * f(2.0 * w);
            (part(f64::cos)).hypot(part(f64::sin) - own[0])
        };
        let each = weighting(rate).map(|own| size(own.b) / size([1.0, own.a[0], own.a[1]]));
        20.0 * (each[0] * each[1]).log10()
    }

    /// ほかのレートでも、48 kHz と同じ応答。
    #[test]
    fn the_filters_answer_alike_at_every_rate() {
        for rate in [44_100, 88_200, 96_000, 176_400, 192_000] {
            for step in 0..90 {
                let hz = 20.0 * 2.0_f64.powf(f64::from(step) / 10.0);
                let (own, told) = (response(rate, hz), response(48_000, hz));
                assert!(
                    (own - told).abs() < 0.1,
                    "{rate} Hz, {hz:.0} Hz: {own} {told}"
                );
            }
        }
    }

    /// 音 1 つ。`kind` で、割った雑音 (なめらかさを変えて)、ナイキスト周波数の近くの正弦波、その 2 つのうなり、矩形波。
    fn sound(kind: usize, seed: u64, drive: f32, hz: f32) -> Vec<f32> {
        let mut state = seed | 1;
        let mut last = 0.0;
        (0..3_000_u16)
            .map(|at| {
                state ^= state << 13;
                state ^= state >> 7;
                state ^= state << 17;
                let noise = (state >> 40) as f32 / (1_u32 << 23) as f32 - 1.0;
                let at = f32::from(at);
                let turn = |share: f32| (std::f32::consts::PI * share * at).sin();
                let own = match kind {
                    0..4 => {
                        last += [1.0, 0.4, 0.05, 0.005][kind] * (noise - last);
                        last * drive
                    }
                    // 0.8〜1.0: ナイキスト周波数を 1 とした高さ。
                    4 => drive * turn(0.8 + 0.2 * hz),
                    5 => drive * (turn(0.8 + 0.2 * hz) + turn(0.999 - 0.1 * hz)) / 2.0,
                    _ => turn(hz * hz).signum(),
                };
                own.clamp(-1.0, 1.0) * (1.0 + 0.5 * (at / 300.0 + hz * 6.0).sin())
            })
            .collect()
    }

    /// 全部の点を、飛ばさずに見たピーク (dB)。
    fn plain(sound: &[f32]) -> f64 {
        let whole = [&[0.0; TAPS][..], sound, &[0.0; TAPS + RUN]].concat();
        let phases = TruePeak::default().phases;
        let mut peak = largest(&whole);
        for held in whole.array_windows().step_by(RUN) {
            for phase in &phases {
                peak = peak.max(largest(&filled(held, phase)));
            }
        }
        20.0 * f64::from(peak).log10()
    }

    proptest! {
        #![proptest_config(aoto_cases::usual(400))]

        /// 途中でやめても、全部の点を見たものと、[`CLOSE`] の余裕 (0.0043 dB) までしか違わない。
        #[test]
        fn stopping_early_misses_no_peak(
            kind in 0_usize..7,
            seed: u64,
            drive in prop::sample::select(vec![0.7_f32, 1.0, 3.0, 20.0, 900.0]),
            hz in 0.0_f32..1.0,
            other in prop::sample::select(vec![0.0_f32, 1.0, -0.8]),
        ) {
            let sound = sound(kind, seed, drive, hz);
            let frames: Vec<f32> = sound.iter().flat_map(|x| [*x, x * other]).collect();
            let mut own = TruePeak::default();
            own.add(&frames);
            let (own, told) = (own.finish(), plain(&sound));
            prop_assert!(own.is_some_and(|own| own <= told + 1e-5 && own > told - 0.0044), "{own:?} {told}");
        }
    }
}
