//! 候補のテンポで曲線を 1 小節ずつ重ね、16 分 16 個の場所の埋まり方で、どの読みがもっともらしいかを決める。
//!
//! 半分と倍は、くり返しの強さだけでは見分けられない。見るのは、強い音 (低と中の帯) が拍の上にあるか、拍の裏にもあるか。

use super::curve::{usual_hit, whole, Curve, BANDS, PER_SECOND};
use super::period::{tempo, Pulse};
use super::BEAT_TEMPOS;

/// 読み 1 つ。
#[derive(Debug, Clone)]
pub(super) struct Reading {
    /// 1 拍の長さ (点の数)。
    pub(super) beat: f64,
    /// 小節の頭の場所 (見た範囲の頭からの点の数。1 小節より手前)。
    pub(super) bar: f64,
    pub(super) score: f64,
}

/// 曲線を、長さ `length` (点の数。小数) で折り返して重ねたもの。升は、だいたい 1 点の幅。
pub(super) fn fold(curve: &[f32], length: f64) -> Vec<f64> {
    let count = whole(length).max(1);
    let mut bins = vec![0.0; count];
    let wide = count as f64 / length;
    let mut at = 0.0;
    for value in curve {
        if let Some(bin) = bins.get_mut(whole(at * wide).min(count - 1)) {
            *bin += f64::from(*value);
        }
        at += 1.0;
        if at >= length {
            at -= length;
        }
    }
    bins
}

/// 折り返した形の、とがり方。
fn sharpness(bins: &[f64]) -> f64 {
    let ring = bins.iter().zip(bins.iter().cycle().skip(1));
    ring.map(|(a, b)| (a + b) * (a + b)).sum()
}

/// 増え方の 6 割が、拍・2 拍・小節のどれかに重ねたとき、そのどれだけの幅に収まるか。打音なら狭く、ゆっくりふくらむ音や、うなりなら広い。
pub(super) fn spread(curve: &[f32], beat: f64) -> f64 {
    let wide = [1.0, 2.0, 4.0].map(|beats| {
        let mut bins = fold(curve, beat * beats);
        bins.sort_by(|a, b| b.total_cmp(a));
        let most = bins.iter().sum::<f64>() * 0.6;
        let mut sum = 0.0;
        let narrow = bins.iter().take_while(|bin| {
            sum += **bin;
            sum < most
        });
        narrow.count() as f64 / bins.len() as f64
    });
    wide.into_iter().fold(1.0, f64::min)
}

/// `beat` の近くで、`curve` がいちばんそろう長さ。
fn tighten(curve: &[f32], beat: f64) -> f64 {
    let beats = (curve.len() as f64 / beat).max(1.0);
    // いちばん端の拍を、長さの 0.8 % まで動かして試す。
    let reach = whole(curve.len() as f64 * 0.008).max(2);
    let tried = (0..=reach * 2).map(|step| beat + (step as f64 - reach as f64) / beats);
    let scored = tried.map(|beat| (sharpness(&fold(curve, beat)), beat));
    let sharpest = scored.max_by(|a, b| a.0.total_cmp(&b.0));
    sharpest.map_or(beat, |found| found.1)
}

/// 1 小節に重ねた、帯ごとの埋まり方 (0〜1)。
struct Filled {
    bands: [Vec<f64>; BANDS],
    /// 3 つの帯を足した、重ねたままの形。
    sum: Vec<f64>,
    /// 範囲の中の、はじめの打音と、はじめの低い打音の場所 (升)。
    starts: [usize; 2],
}

impl Filled {
    fn new(bands: &[&[f32]; BANDS], starts: [usize; 2], bar: f64) -> Self {
        let folded = bands.map(|band| fold(band, bar));
        let sum =
            (0..folded[0].len()).map(|at| folded.iter().filter_map(|band| band.get(at)).sum());
        let sum = sum.collect();
        let filled = |(bins, band): (Vec<f64>, &[f32])| -> Vec<f64> {
            let count = bins.len();
            let turns = band.len() as f64 / bar;
            let usual = usual_hit(band) * turns;
            let wide = (0..count).map(|at| {
                let near = [count - 1, 0, 1, 2].map(|off| bins.get((at + off) % count));
                near.iter().flatten().copied().sum::<f64>()
            });
            wide.map(|x| (x / usual.max(1e-9) * 1.25).min(1.0))
                .collect()
        };
        let [low, middle, high] = folded;
        let bands = [
            filled((low, bands[0])),
            filled((middle, bands[1])),
            filled((high, bands[2])),
        ];
        let count = bands[0].len();
        let starts = starts.map(|at| whole(at as f64 % bar * count as f64 / bar).min(count - 1));
        Self { bands, sum, starts }
    }

    /// 頭を升 `from` としたときの、`beats` 拍めの埋まり方。
    fn at(&self, band: usize, from: usize, beats: f64) -> f64 {
        let Some(band) = self.bands.get(band) else {
            return 0.0;
        };
        let count = band.len().max(1);
        let off = whole(beats * count as f64 / 4.0 + 0.5);
        band.get((from + off) % count).copied().unwrap_or(0.0)
    }

    /// 4 拍ぶんの平均。`off` は、拍からのずれ。
    fn beats(&self, band: usize, from: usize, off: f64) -> f64 {
        let all = [0.0, 1.0, 2.0, 3.0].map(|beat| self.at(band, from, beat + off));
        all.iter().sum::<f64>() / 4.0
    }

    /// 強い音 (低か中) の、4 拍ぶんの平均。
    fn strong(&self, from: usize, off: f64) -> f64 {
        let all = [0.0, 1.0, 2.0, 3.0].map(|beat| {
            let beat = beat + off;
            self.at(0, from, beat).max(self.at(1, from, beat))
        });
        all.iter().sum::<f64>() / 4.0
    }

    /// 頭の場所としての、もっともらしさ。
    fn head(&self, from: usize) -> f64 {
        let at = |band, beats| self.at(band, from, beats);
        let kick = at(0, 0.0) + 0.5 * at(0, 2.0) - 0.4 * (at(0, 1.0) + at(0, 3.0));
        let snare =
            [1, 2].map(|band| at(band, 1.0) + at(band, 3.0) - at(band, 0.0) - at(band, 2.0));
        let on = self.strong(from, 0.0) + 0.5 * self.beats(2, from, 0.0);
        let count = self.bands[0].len();
        // 音は、たいてい小節の頭から始まる。弱起があれば、はじめの低い音が頭。
        let begins = self.starts.map(|start| {
            let away = (from + count - start) % count;
            if away.min(count - away) <= (count / 32).max(3) {
                1.0
            } else {
                0.0
            }
        });
        kick + 0.4 * snare[0] + 0.2 * snare[1] + 1.2 * on + 0.5 * begins[0] + 0.9 * begins[1]
    }

    fn best_head(&self) -> usize {
        let heads = (0..self.bands[0].len()).map(|from| (self.head(from), from));
        heads
            .max_by(|a, b| a.0.total_cmp(&b.0))
            .map_or(0, |best| best.1)
    }

    /// 16 分の場所の近くに、増え方のどれだけが集まっているか。偶然なら 0、すべてなら 1。
    fn cover(&self, from: usize) -> f64 {
        let count = self.sum.len().max(1);
        let all = self.sum.iter().sum::<f64>().max(1e-9);
        let step = count as f64 / 16.0;
        let (mut near, mut wide) = (0.0, 0.0);
        for (at, value) in self.sum.iter().enumerate() {
            let place = ((at + count - from) % count) as f64;
            let off = place - (place / step + 0.5).floor() * step;
            // 増え方は、打音のはじめから 2 点ほど遅れて大きい。
            if (-1.5..=3.5).contains(&off) {
                near += value;
                wide += 1.0;
            }
        }
        let chance = (wide / count as f64).min(0.95);
        ((near / all - chance) / (1.0 - chance)).max(0.0)
    }

    /// 読みを比べる手がかり (並びは [`WEIGHTS`])。
    fn cues(&self, from: usize) -> [f64; 7] {
        let strong = |off| self.strong(from, off);
        let hats = |off| self.beats(2, from, off);
        let middle = |beat| self.at(1, from, beat);
        let late = middle(2.0) - middle(1.0).max(middle(3.0)).max(middle(0.0));
        [
            strong(0.0),
            strong(0.5),
            f64::midpoint(strong(1.0 / 3.0), strong(2.0 / 3.0)),
            // 拍の裏のハットは、そこに強い音がなければ、拍の手がかり。
            (hats(0.5) - strong(0.5)).max(0.0),
            f64::midpoint(hats(0.25), hats(0.75)),
            late.max(0.0),
            self.cover(from),
        ]
    }
}

/// 手がかりの重み。作った素材 (`tests/beat.rs` の、判定に使わない 2 つの組) に合わせて決め、向きは手がかりの意味のとおりに限ってある。
#[rustfmt::skip]
const WEIGHTS: [f64; 13] = [
    // 強い音が、拍の上・裏・3 つ割りの場所にある。
    0.90, -1.42, -5.47,
    // ハットだけが裏にある・16 分にある、スネアが 3 拍めにだけある、16 分の場所に集まっている。
    2.41, -0.85, -0.38, 3.50,
    // くり返しの強さ、ちょうど何小節か、2 小節に足りないぶん (ちょうど何小節かのときと、そうでないとき)。
    8.22, 0.43, 0.77, 0.53,
    // 125 BPM と 180 BPM を超えるぶん。
    -0.40, -1.70,
];

/// 候補のすべてと、その半分と倍を読み比べる。いちばんよいものが先。
pub(super) fn readings(
    curve: &Curve,
    span: std::ops::Range<usize>,
    pulses: &[Pulse],
) -> Vec<Reading> {
    let part = |of: &'_ [f32]| -> Vec<f32> { of.get(span.clone()).unwrap_or_default().to_vec() };
    let all = part(&curve.whole);
    let bands = curve.bands.each_ref().map(|band| part(band));
    let bands = bands.each_ref().map(Vec::as_slice);
    let starts = [first_hit(&all, 0.15), first_hit(bands[0], 0.4)];
    let most = pulses.first().map_or(1.0, |pulse| pulse.strength).max(1e-9);
    let mut read: Vec<Reading> = Vec::new();
    for pulse in pulses {
        let tight = tighten(&all, pulse.beat);
        for times in [1.0, 0.5, 2.0] {
            let beat = tight * times;
            let bpm = tempo(beat);
            let known = |it: &Reading| (it.beat / beat - 1.0).abs() < 0.01;
            // 1 小節も入っていない読みは、確かめようがない。
            let bars = curve.whole.len() as f64 / (beat * 4.0);
            if bars < 0.98
                || !(BEAT_TEMPOS.0 * 0.99..=BEAT_TEMPOS.1 * 1.01).contains(&bpm)
                || read.iter().any(known)
            {
                continue;
            }
            let filled = Filled::new(&bands, starts, beat * 4.0);
            let head = filled.best_head();
            let count = filled.bands[0].len().max(1);
            let whole_bars = if fits(curve.whole.len() as f64, beat) {
                1.0
            } else {
                0.0
            };
            let cues = filled.cues(head).into_iter();
            let lacks = (2.0 - bars).max(0.0);
            let fit = [whole_bars, lacks * whole_bars, lacks * (1.0 - whole_bars)];
            let cues = cues.chain([pulse.strength / most]).chain(fit);
            let cues = cues.chain([125.0, 180.0].map(|edge| (bpm / edge - 1.0).max(0.0)));
            let cues: Vec<f64> = cues.collect();
            let score = cues
                .iter()
                .zip(WEIGHTS)
                .map(|(cue, weight)| cue * weight)
                .sum();
            read.push(Reading {
                beat,
                bar: head as f64 * beat * 4.0 / count as f64,
                score,
            });
        }
    }
    read.sort_by(|a, b| b.score.total_cmp(&a.score));
    read
}

/// テンポがゆれる音の、`span` の中だけで合わせ直した読み。
pub(super) fn nearby(curve: &Curve, span: std::ops::Range<usize>, beat: f64) -> Reading {
    let part = |of: &[f32]| of.get(span.clone()).unwrap_or_default().to_vec();
    let all = part(&curve.whole);
    let bands = curve.bands.each_ref().map(|band| part(band));
    let bands = bands.each_ref().map(Vec::as_slice);
    let steps = (0..=12).map(|step| beat * (0.97 + 0.005 * f64::from(step)));
    let scored = steps.map(|beat| (sharpness(&fold(&all, beat)), beat));
    let sharpest = scored.max_by(|a, b| a.0.total_cmp(&b.0));
    let beat = sharpest.map_or(beat, |found| found.1);
    let starts = [first_hit(&all, 0.15), first_hit(bands[0], 0.4)];
    let filled = Filled::new(&bands, starts, beat * 4.0);
    let count = filled.bands[0].len().max(1);
    Reading {
        beat,
        bar: filled.best_head() as f64 * beat * 4.0 / count as f64,
        score: 0.0,
    }
}

/// 長さ `length` が、1 拍 `beat` の 1・2・4・8・16 小節ちょうどとみなせるか (点の数)。
fn fits(length: f64, beat: f64) -> bool {
    let bars = [1.0, 2.0, 4.0, 8.0, 16.0];
    bars.iter().any(|bars| {
        let beats = bars * 4.0;
        let off = (length - beat * beats).abs();
        off <= 3.0 && off <= length * 0.005
    })
}

/// いちばん大きい増え方の `share` を、はじめて超えたところ。
pub(super) fn first_hit(curve: &[f32], share: f32) -> usize {
    let most = curve.iter().take(PER_SECOND * 20).copied();
    let most = most.fold(0.0_f32, f32::max);
    curve.iter().position(|x| *x > most * share).unwrap_or(0)
}
