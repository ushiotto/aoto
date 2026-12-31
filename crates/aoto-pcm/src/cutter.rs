//! どんな音からでも、ウェーブテーブルの波形を切る ([`Cutter`])。
//!
//! 範囲に等間隔に置いた場所ごとに 1 周期を切り、[`WAVETABLE_SIZE`] フレームに伸ばす。並べて音声ファイルにすれば、読み込みが
//! そのまま表にする ([`crate::table::Wavetable::cut`])。左右は、その読み込みと同じく平均し、大きさはそろえない。
//!
//! 切るのは、いつも整数のフレーム: 周期の端数は捨てる。表にすると、もとの高さは消えるので、端数は、つなぎ目のずれ (1/2 フレームまで) に
//! しかならない。だから、伸ばすのは読み込みと同じ計算 1 つで足り、もとの点では、もとの値を通る。
//!
//! **つなぎ目。** 表は繰り返すので、閉じない周期は、鳴らすあいだ続くうなりになる。終わりの少しを、頭の直前の音へ混ぜて閉じる
//! (直前がなければ、頭の少しを、終わりの直後の音から)。混ぜるところの外は変えないので、音の中の段差は残る。
//!
//! **頭の位置。** 高さで切った波形は、1 周期より小さく動かして、前の波形にいちばん合わせる。合わせないと、表の位置を動かしたとき、
//! 波形の中間で打ち消し合う。

use std::ops::Range;

use aoto_core::SampleRate;

use crate::table::{fft, stretched, MAX_WAVETABLE_FRAMES, WAVETABLE_SIZE};
use crate::Pcm;

/// 探す高さの範囲 (Hz)。
const LOWEST: u32 = 30;
const HIGHEST: u32 = 2_000;
/// 周期を探すときに見る長さ (いちばん長い周期の、いくつぶんか)。長いほど雑音に強く、短いほど、動く高さについていく。
const LOOKED_PERIODS: usize = 3;
/// 高さがはっきりしているとみなす下限。音を 1 周期ずらしたものとの相関 (同じなら 1)。
///
/// 作った音で測った中央値 (いちばん小さい値): 倍音の決まった音 0.98 (0.97) 以上、キック 0.996 (0.74)、同じくらいの大きさの雑音に
/// 埋もれた 110 Hz 0.57 (0.34)、白色雑音 0.05。
pub const CLEAR: f64 = 0.3;
/// いちばん高い相関に、これだけ近ければ、短い周期を選ぶ (2 周期ぶんを 1 周期と取り違えない)。
const NEARLY: f64 = 0.93;

/// 1 周期の長さの決め方。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CycleLength {
    /// 場所ごとに、高さを見つける。はっきりしない場所は、[`WAVETABLE_SIZE`] フレーム (範囲が短ければ、その長さ)。
    Pitch,
    /// 決まったフレーム数。
    Frames(usize),
}

/// 切り方。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Cutting {
    pub length: CycleLength,
    /// 波形の数。
    pub waves: usize,
    /// つなぎ目を混ぜる長さの、1 周期に対する割合 (0〜1)。0 なら、混ぜない。
    pub fade: f64,
}

impl Cutting {
    /// 決まった長さで切るときの、長さの範囲。
    pub const LENGTHS: std::ops::RangeInclusive<usize> = 2..=8_192;
    /// ふつうの、混ぜる割合。
    pub const FADE: f64 = 0.125;
}

/// 切れない理由。
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum CutError {
    /// 波形の数が、1〜[`MAX_WAVETABLE_FRAMES`] でない。
    Waves { found: usize },
    /// 長さが、[`Cutting::LENGTHS`] でない。
    Length { found: usize },
    /// 割合が、0〜1 でない。
    Fade { found: f64 },
    /// 範囲 (音の中にあるぶん) が、1 周期より短い。
    Short { frames: usize, needed: usize },
    /// 範囲に、音がない。
    Silent,
}

/// 切った 1 周期。
#[derive(Debug, Clone, PartialEq)]
pub struct OwnCycle {
    /// 切ったところ (もとの音のフレーム)。
    pub start: usize,
    pub frames: usize,
    /// 見つけた高さの、はっきりさ (0〜1)。[`CLEAR`] に届かず、決まった長さで切ったものも。長さを決めて頼まれたら `None`。
    pub clearness: Option<f64>,
    /// つなぎ目を混ぜて閉じたか。混ぜないと頼まれたか、前にも後ろにも混ぜる音がなければ、開いたまま。
    pub closed: bool,
    /// [`WAVETABLE_SIZE`] フレームの波形。
    pub wave: Vec<f32>,
}

impl OwnCycle {
    /// 高さを頼まれたのに、はっきりしなかったので、決まった長さで切ったか。
    #[must_use]
    pub fn is_unpitched(&self) -> bool {
        self.clearness.is_some_and(|clearness| clearness < CLEAR)
    }
}

/// 波形を 1 つずつ切る。途中でやめられるように、並びではなく、繰り返しにしてある。
#[derive(Debug)]
pub struct Cutter<'a> {
    sound: &'a Pcm,
    range: Range<usize>,
    cutting: Cutting,
    done: usize,
    /// 前の波形。
    before: Option<Vec<f32>>,
}

impl<'a> Cutter<'a> {
    /// `sound` の `range` (音の外は捨てる) を切る用意をする。
    ///
    /// # Errors
    ///
    /// 切り方の値が範囲の外のとき、範囲が 1 周期より短いか、無音のとき。
    pub fn new(sound: &'a Pcm, range: Range<usize>, cutting: Cutting) -> Result<Self, CutError> {
        let Cutting {
            length,
            waves,
            fade,
        } = cutting;
        if !(1..=MAX_WAVETABLE_FRAMES).contains(&waves) {
            return Err(CutError::Waves { found: waves });
        }
        if !(0.0..=1.0).contains(&fade) {
            return Err(CutError::Fade { found: fade });
        }
        let needed = match length {
            CycleLength::Pitch => *Cutting::LENGTHS.start(),
            CycleLength::Frames(frames) if Cutting::LENGTHS.contains(&frames) => frames,
            CycleLength::Frames(found) => return Err(CutError::Length { found }),
        };
        let range = range.start..range.end.min(sound.frames());
        if range.len() < needed {
            let frames = range.len();
            return Err(CutError::Short { frames, needed });
        }
        // 直流だけのものも、表では無音になる。
        let first = mono(sound, range.start);
        if range.clone().all(|at| mono(sound, at) == first) {
            return Err(CutError::Silent);
        }
        Ok(Self {
            sound,
            range,
            cutting,
            done: 0,
            before: None,
        })
    }

    /// `length` フレームの周期の、`wave` 番めの頭: 最初は範囲の頭、最後は範囲の終わりに届くように、等間隔に置く。
    fn place(&self, wave: usize, length: usize) -> usize {
        let room = self.range.len().saturating_sub(length);
        self.range.start + room * wave / (self.cutting.waves - 1).max(1)
    }

    /// 頭を、`start` から 1 周期より小さく動かして、前の波形にいちばん合うところにする。
    fn moved(&self, start: usize, length: usize) -> usize {
        let Some(before) = &self.before else {
            return start;
        };
        // 見つけた周期は、範囲の半分より長くない ([`period`]) ので、範囲の端でも、動かせるほうへ 1 周期ぶん見られる。
        let last = (self.range.end + 1).saturating_sub(length * 2);
        let first = start
            .saturating_sub(length / 2)
            .min(last)
            .max(self.range.start);
        let near: Vec<f64> = (first..first + length * 2 - 1)
            .map(|at| mono(self.sound, at))
            .collect();
        let wanted = (0..length).filter_map(|at| before.get(at * WAVETABLE_SIZE / length));
        let wanted: Vec<f64> = wanted.map(|value| f64::from(*value)).collect();
        let sums = sums_of_squares(&near);
        // 重ねた大きさを、そこの音の大きさで割って比べる。
        let fits = along(&near, &wanted).into_iter().take(length);
        let fits = fits.zip(sums.iter().zip(sums.iter().skip(length)));
        let fits =
            fits.map(|(along, (from, to))| along / (to - from).max(f64::MIN_POSITIVE).sqrt());
        let best = fits.enumerate().max_by(|(_, a), (_, b)| a.total_cmp(b));
        best.map_or(start, |(at, _)| first + at)
    }

    /// `start` から `length` フレームの 1 周期を、つなぎ目を閉じて取り出す。閉じられたかも返す。
    fn closed(&self, start: usize, length: usize) -> (Vec<f64>, bool) {
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "割合は 0 以上 1 以下なので、0 以上 length 以下に収まる"
        )]
        let faded = (self.cutting.fade * length as f64).round() as usize;
        let at = |frame: usize| mono(self.sound, frame);
        let mut own: Vec<f64> = (start..start + length).map(at).collect();
        let share = |step: usize| (step + 1) as f64 / (faded + 1) as f64;
        let before = start >= faded;
        let after = start + length + faded <= self.sound.frames();
        if before {
            let tail = own.iter_mut().skip(length - faded).enumerate();
            for (step, value) in tail {
                *value += (at(start - faded + step) - *value) * share(step);
            }
        } else if after {
            for (step, value) in own.iter_mut().take(faded).enumerate() {
                let after = at(start + length + step);
                *value = after + (*value - after) * share(step);
            }
        }
        (own, faded > 0 && (before || after))
    }
}

impl Iterator for Cutter<'_> {
    type Item = OwnCycle;

    fn next(&mut self) -> Option<OwnCycle> {
        if self.done == self.cutting.waves {
            return None;
        }
        let (length, clearness) = match self.cutting.length {
            CycleLength::Frames(frames) => (frames, None),
            CycleLength::Pitch => {
                let looked = looked_at(self.sound.rate()).min(self.range.len());
                let from = self.place(self.done, looked);
                let part: Vec<f64> = (from..from + looked)
                    .map(|at| mono(self.sound, at))
                    .collect();
                let found = period(&part, self.sound.rate());
                let clearness = found.map_or(0.0, |(_, clearness)| clearness);
                let clear = found.filter(|_| clearness >= CLEAR);
                let fixed = WAVETABLE_SIZE.min(self.range.len());
                (clear.map_or(fixed, |(length, _)| length), Some(clearness))
            }
        };
        let mut start = self.place(self.done, length);
        if clearness.is_some_and(|clearness| clearness >= CLEAR) {
            start = self.moved(start, length);
        }
        let (own, closed) = self.closed(start, length);
        let wave = stretched(&own);
        self.done += 1;
        self.before = Some(wave.clone());
        Some(OwnCycle {
            start,
            frames: length,
            clearness,
            closed,
            wave,
        })
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        let left = self.cutting.waves - self.done;
        (left, Some(left))
    }
}

impl ExactSizeIterator for Cutter<'_> {}

/// 左右の平均。外は 0。
fn mono(sound: &Pcm, frame: usize) -> f64 {
    let [left, right] = sound.frame(frame).map(f64::from);
    f64::midpoint(left, right)
}

/// 周期を探すときに見るフレーム数。
const fn looked_at(rate: SampleRate) -> usize {
    (rate.hz() / LOWEST) as usize * LOOKED_PERIODS
}

/// ここまでの 2 乗の和。頭は 0。
fn sums_of_squares(part: &[f64]) -> Vec<f64> {
    let sums = part.iter().scan(0.0, |sum, value| {
        *sum += value * value;
        Some(*sum)
    });
    std::iter::once(0.0).chain(sums).collect()
}

/// `other` を、0 から順にずらして `part` に重ね、掛けて足したもの。
fn along(part: &[f64], other: &[f64]) -> Vec<f64> {
    // 0 を足して、端が回り込まないようにする。
    let size = (part.len() + other.len()).next_power_of_two();
    let spectrum = |own: &[f64]| {
        let mut bins = vec![[0.0, 0.0]; size];
        for (bin, value) in bins.iter_mut().zip(own) {
            *bin = [*value, 0.0];
        }
        fft(&mut bins, false);
        bins
    };
    let mut bins = spectrum(part);
    for (bin, [re, im]) in bins.iter_mut().zip(spectrum(other)) {
        let [a, b] = *bin;
        *bin = [a * re + b * im, b * re - a * im];
    }
    fft(&mut bins, true);
    bins.iter().map(|[re, _]| re / size as f64).collect()
}

/// `part` の周期 (フレーム) と、そのはっきりさ: 自分を 1 周期ずらしたものとの、大きさで割った相関。高さが見つからなければ `None`。
///
/// 周期は、`part` の半分より長くない。
fn period(part: &[f64], rate: SampleRate) -> Option<(usize, f64)> {
    let mean = part.iter().sum::<f64>() / part.len().max(1) as f64;
    let part: Vec<f64> = part.iter().map(|value| value - mean).collect();
    let sums = sums_of_squares(&part);
    let whole = sums.last().copied().filter(|sum| *sum > 0.0)?;
    let longest = ((rate.hz() / LOWEST) as usize).min(part.len() / 2);
    // ずらし `lag` で重なるところの、2 つの大きさの平均で割る。
    let own = along(&part, &part)
        .into_iter()
        .zip(sums.iter().zip(sums.iter().rev()))
        .map(|(along, (head, tail))| {
            let power = f64::midpoint(whole - head, *tail);
            if power > whole * 1e-9 {
                along / power
            } else {
                0.0
            }
        });
    let own: Vec<f64> = own.take(longest + 2).collect();
    // ずらしの小さいところは、どんな音でも似ている。1 度、似ていないところを過ぎてから探す。
    let apart = own.iter().position(|value| *value < 0.0)?;
    let shortest = apart.max((rate.hz() / HIGHEST) as usize);
    let tops = own.array_windows().enumerate().filter_map(|(at, near)| {
        let [before, value, after] = *near;
        let top = at + 1 >= shortest && value > before && value >= after && value > 0.0;
        top.then_some((at + 1, value))
    });
    let tops: Vec<(usize, f64)> = tops.collect();
    let best = tops.iter().map(|(_, value)| *value).fold(0.0, f64::max);
    let (length, value) = tops.into_iter().find(|(_, v)| *v >= best * NEARLY)?;
    Some((length, value.min(1.0)))
}
