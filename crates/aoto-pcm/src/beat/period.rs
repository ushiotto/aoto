//! テンポの候補を、くり返しの強さで集める。どれを選ぶかは [`super::bar`]。

use super::curve::{narrow, whole, PER_SECOND};
use super::BEAT_TEMPOS;

/// 隣の候補との比。
const STEP: f64 = 1.004;
/// 残す山の数と、いちばん強い山に対する強さ。
const PEAKS: usize = 8;
const FAINT: f64 = 0.5;

/// 1 拍の長さ (点の数) が `beat` のときの BPM。逆も同じ式。
pub(super) fn tempo(beat: f64) -> f64 {
    60.0 * PER_SECOND as f64 / beat
}

/// 前後 0.5 秒の平均を引いて、25 ms の幅になめらかにした曲線。
fn flat(curve: &[f32]) -> Vec<f32> {
    let reach = PER_SECOND / 2;
    let value = |at: usize| curve.get(at).copied().map_or(0.0, f64::from);
    let mut sum: f64 = (0..reach).map(value).sum();
    let mut out = Vec::with_capacity(curve.len());
    for at in 0..curve.len() {
        sum += value(at + reach);
        if at > reach {
            sum -= value(at - reach - 1);
        }
        let inside = (at + reach).min(curve.len() - 1) - at.saturating_sub(reach) + 1;
        let near = |off: usize| value(at + off) + at.checked_sub(off).map_or(0.0, value);
        let smooth = (1.5 * near(0) + 2.0 * near(1) + near(2)) / 9.0;
        out.push(narrow(smooth - sum / inside as f64));
    }
    out
}

/// ずらした自分との積の平均を、ずらさないときの値で割ったもの。
struct Echo(Vec<f64>);

impl Echo {
    fn new(curve: &[f32], most: usize) -> Self {
        let at = |lag: usize| {
            let later = curve.get(lag..).unwrap_or_default();
            let sum: f64 = curve.iter().zip(later).map(|(a, b)| f64::from(a * b)).sum();
            sum / later.len().max(1) as f64
        };
        let unit = at(0).max(1e-12);
        Self((0..=most).map(|lag| at(lag) / unit).collect())
    }

    /// `lag` (点の数。小数) のまわりでいちばん強いところ。
    fn near(&self, lag: f64) -> Option<f64> {
        let middle = whole(lag + 0.5);
        let reach = 1 + middle / 200;
        let around = self.0.get(middle.saturating_sub(reach)..=middle + reach)?;
        around.iter().copied().reduce(f64::max)
    }
}

/// 候補 1 つ: 1 拍の長さ (点の数) と、くり返しの強さ。
#[derive(Debug, Clone, Copy)]
pub(super) struct Pulse {
    pub(super) beat: f64,
    pub(super) strength: f64,
}

/// くり返しの強い、1 拍の長さの候補。短すぎれば、空。
///
/// `length` は音の全体の長さ: ちょうど何小節かに切ったループなら、そこから出る長さも候補に入れる。
pub(super) fn pulses(curve: &[f32], length: usize) -> Vec<Pulse> {
    let flat = flat(curve);
    let longest = tempo(BEAT_TEMPOS.0);
    let most = whole(longest * 8.5).min(curve.len() * 3 / 4);
    let echo = Echo::new(&flat, most);
    let mut all = Vec::new();
    let mut bpm = BEAT_TEMPOS.0;
    let pulse = |beat: f64| {
        let parts = [(1.0, 1.0), (2.0, 1.0), (4.0, 1.5), (8.0, 0.7), (3.0, 0.3)];
        let heard = parts.iter().filter_map(|(beats, share)| {
            let strength = echo.near(beat * beats)?;
            Some((share * strength, *share))
        });
        let (sum, share) = heard.fold((0.0, 0.0), |sum, part| (sum.0 + part.0, sum.1 + part.1));
        let strength = sum / share.max(1.0);
        (share >= 2.0).then_some(Pulse { beat, strength })
    };
    while bpm <= BEAT_TEMPOS.1 {
        all.extend(pulse(tempo(bpm)));
        bpm *= STEP;
    }
    let mut tops = peaks(&all);
    let most = tops.first().map_or(0.0, |top| top.strength);
    for bars in [1.0, 2.0, 4.0, 8.0, 16.0] {
        let beat = length as f64 / (bars * 4.0);
        let known = tops.iter().any(|top| (top.beat / beat - 1.0).abs() < 0.01);
        if !known && (BEAT_TEMPOS.0..=BEAT_TEMPOS.1).contains(&tempo(beat)) {
            tops.extend(pulse(beat).filter(|it| it.strength >= most * FAINT || bars <= 2.0));
        }
    }
    tops
}

/// 山 (前後 2 つずつより強いところ) を、強い順に。
fn peaks(all: &[Pulse]) -> Vec<Pulse> {
    let at = |at: Option<usize>| at.and_then(|at| all.get(at)).map_or(-1.0, |it| it.strength);
    let is_peak = |(n, pulse): &(usize, &Pulse)| {
        let before = [1, 2].map(|off| at(n.checked_sub(off)));
        let after = [1, 2].map(|off| at(Some(n + off)));
        before.iter().all(|it| *it < pulse.strength) && after.iter().all(|it| *it <= pulse.strength)
    };
    let tops = all.iter().enumerate().filter(is_peak);
    let mut tops: Vec<Pulse> = tops.map(|(_, pulse)| *pulse).collect();
    tops.sort_by(|a, b| b.strength.total_cmp(&a.strength));
    let most = tops.first().map_or(0.0, |top| top.strength);
    tops.retain(|top| top.strength >= most * FAINT);
    tops.truncate(PEAKS);
    tops
}
