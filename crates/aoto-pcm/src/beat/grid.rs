//! 選んだ読みから始めて、小節を 1 つずつ前後へたどり、音の全体でのテンポと 1 拍めを決める。

use aoto_core::SampleRate;

use super::bar::{first_hit, fold, nearby, Reading};
use super::curve::{narrow, whole, Curve, PER_SECOND};
use super::{Beat, NoBeat};

/// 1 小節たどるあいだに、ずれてよい大きさ (拍)。
const SLIP: f64 = 0.10;
/// まっすぐとみなす、小節の頭のずれ (点の数)。
const STRAIGHT: f64 = 3.0;
/// 平均のテンポから、これより離れる小節があれば、1 つの数では言えない。
const WANDER: f64 = 0.08;
/// 打音が、拍からこれより近ければ、その拍の音とみなす (秒)。
const NEAR: f64 = 0.025;

/// たどった小節の頭 1 つ。
#[derive(Debug, Clone, Copy)]
struct Bar {
    number: f64,
    at: f64,
    /// 音があって、場所を確かめられた。
    sure: bool,
}

/// 点 `x` と値 `y` の組にいちばん合う直線 (`y = a + b x`)。
fn line(points: impl Iterator<Item = (f64, f64)> + Clone) -> Option<(f64, f64)> {
    let count = points.clone().count() as f64;
    if count < 2.0 {
        return None;
    }
    let (x, y) = points
        .clone()
        .fold((0.0, 0.0), |sum, it| (sum.0 + it.0, sum.1 + it.1));
    let (x, y) = (x / count, y / count);
    let sums = points.fold((0.0, 0.0), |sum, it| {
        (
            sum.0 + (it.0 - x) * (it.1 - y),
            sum.1 + (it.0 - x) * (it.0 - x),
        )
    });
    let slope = (sums.1 > 0.0).then_some(sums.0 / sums.1)?;
    Some((y - slope * x, slope))
}

/// 小節の頭から並べた、くり返しの形。
struct Shape {
    points: Vec<f32>,
    /// ふつうの小節 1 つとの、積の和。
    usual: f64,
}

impl Shape {
    fn of(points: Vec<f32>, bars: f64) -> Self {
        let squares = points.iter().map(|x| f64::from(*x) * f64::from(*x));
        let usual = squares.sum::<f64>() / bars.max(1.0);
        Self { points, usual }
    }

    /// `curve` の `at` からの小節が、どれだけ似ているか。
    fn size(&self, curve: &[f32], at: f64) -> f64 {
        let part = curve.get(whole(at + 0.5)..).unwrap_or_default();
        let pairs = part.iter().zip(&self.points);
        pairs.map(|(a, b)| f64::from(a * b)).sum()
    }

    /// `curve` を長さ `bar` で重ね、`head` から並べる。
    fn folded(curve: &[f32], bar: f64, head: f64) -> Self {
        let bins = fold(curve, bar);
        let count = bins.len();
        let head = whole(head * count as f64 / bar);
        let at = |at: usize| bins.get((at + head) % count).copied().map_or(0.0, narrow);
        Self::of((0..count).map(at).collect(), curve.len() as f64 / bar)
    }

    /// たどった小節を、頭でそろえて重ねる。テンポがゆれていても、にじまない。
    fn along(curve: &[f32], bars: &[Bar], bar: f64) -> Self {
        let mut points = vec![0.0; whole(bar)];
        let sure = bars.iter().filter(|bar| bar.sure);
        for bar in sure.clone() {
            let part = curve.get(whole(bar.at + 0.5)..).unwrap_or_default();
            for (sum, value) in points.iter_mut().zip(part) {
                *sum += value;
            }
        }
        Self::of(points, sure.count() as f64)
    }
}

/// 小節 `start` から、前後へたどる。1 小節の長さは、はじめ `bar`。
fn walk(curve: &[f32], shape: &Shape, start: f64, bar: f64) -> Vec<Bar> {
    let reach = whole(bar / 4.0 * SLIP).max(2);
    // `at` の近くで、いちばん似ているところ。
    let settle = |at: f64| {
        let tried = (0..=reach * 2).map(|step| step as f64 - reach as f64);
        let tried = tried.filter(|off| at + off >= -0.5);
        let scored = tried.map(|off| {
            let near = off / reach as f64;
            (
                shape.size(curve, (at + off).max(0.0)) * (1.0 - 0.15 * near * near),
                off,
            )
        });
        let best = scored.max_by(|a, b| a.0.total_cmp(&b.0));
        best.filter(|best| best.0 > shape.usual * 0.25)
            .map(|best| best.1)
    };
    let start = start + settle(start).unwrap_or(0.0);
    let walk = |ahead: f64| {
        let mut bars = Vec::new();
        let (mut at, mut length, mut number) = (start, bar, 0.0);
        loop {
            at += ahead * length;
            number += ahead;
            // はじめの小節が、計算の端数だけ音の手前に出るのは、よい。
            if at < -bar * 0.02 || at + bar * 0.25 > curve.len() as f64 {
                return bars;
            }
            let off = settle(at);
            if let Some(off) = off {
                at += off;
                length = (length + ahead * off * 0.5).clamp(bar * 0.9, bar * 1.1);
            }
            let sure = off.is_some();
            bars.push(Bar { number, at, sure });
        }
    };
    let mut bars = walk(-1.0);
    bars.reverse();
    bars.push(Bar {
        number: 0.0,
        at: start,
        sure: true,
    });
    bars.extend(walk(1.0));
    bars
}

/// `reading` (範囲 `from` から数えたもの) を、前後へたどる。
fn follow(curve: &[f32], from: usize, reading: &Reading) -> Vec<Bar> {
    let bar = reading.beat * 4.0;
    let part = from..(from + PER_SECOND * 20).min(curve.len());
    let shape = Shape::folded(curve.get(part).unwrap_or_default(), bar, reading.bar);
    let start = from as f64 + reading.bar;
    let rough = walk(curve, &shape, start, bar);
    let shape = Shape::along(curve, &rough, bar);
    walk(curve, &shape, start, bar)
}

/// 打音の頭に合わせ直した、1 拍の長さと 1 拍め (フレーム)。拍の上の打音が足りなければ `None`。
fn on_hits(hits: &[u32], beat: f64, first: f64, near: f64) -> Option<(f64, f64)> {
    let near_beats = hits.iter().filter_map(|hit| {
        let hit = f64::from(*hit);
        let number = ((hit - first) / beat).round();
        let off = hit - first - number * beat;
        (off.abs() <= near).then_some((number, off))
    });
    let pairs: Vec<(f64, f64)> = near_beats.collect();
    let mut offs: Vec<f64> = pairs.iter().map(|pair| pair.1).collect();
    offs.sort_by(f64::total_cmp);
    let middle = offs.get(offs.len() / 2).copied()?;
    let kept = pairs.iter().copied();
    let kept = kept.filter(|pair| (pair.1 - middle).abs() <= near * 0.5);
    if kept.clone().count() < 4 {
        return None;
    }
    let (start, slope) = line(kept)?;
    Some((beat + slope, first + start))
}

/// 小節の頭の半分より多くに、打音の頭がある。曲線とは別に見つけたものなので、読みの裏づけになる。
fn confirmed(hits: &[u32], bars: &[Bar], per_point: f64, near: f64) -> bool {
    let sure = bars.iter().filter(|bar| bar.sure);
    let heard = sure.clone().filter(|bar| {
        let at = bar.at * per_point;
        let next = hits.partition_point(|hit| f64::from(*hit) < at - near);
        hits.get(next)
            .is_some_and(|hit| f64::from(*hit) <= at + near)
    });
    heard.count() * 2 > sure.count()
}

/// 拍のまわりを重ねた形の、増え始めるところまでの点の数 (負なら手前) と、そこから増え終わるまでの点の数。
fn rise(curve: &[f32], start: f64, beat: f64) -> (f64, usize) {
    let reach = whole(beat * 0.3);
    let mut sums = vec![0.0; reach * 2 + 1];
    let mut at = start - reach as f64;
    while at < curve.len() as f64 {
        for (off, sum) in sums.iter_mut().enumerate() {
            let place = at + off as f64 + 0.5;
            if place >= 0.0 {
                *sum += curve.get(whole(place)).copied().map_or(0.0, f64::from);
            }
        }
        at += beat;
    }
    // 低い音のさざ波で切れ切れにならないように、25 ms にならす。
    let sums: Vec<f64> = (0..sums.len())
        .map(|at| {
            let near = sums.iter().skip(at.saturating_sub(2)).take(5);
            near.sum()
        })
        .collect();
    let near = sums.iter().enumerate().skip(reach / 2).take(reach + 1);
    let Some((peak, most)) = near.max_by(|a, b| a.1.total_cmp(b.1)) else {
        return (0.0, 0);
    };
    let least = sums.iter().copied().fold(f64::INFINITY, f64::min);
    let edge = least + (most - least) * 0.25;
    let before = sums.iter().take(peak).rposition(|sum| *sum < edge);
    let begins = before.map_or(0, |before| before + 1);
    let after = sums.iter().skip(peak).position(|sum| *sum < edge);
    let ends = after.map_or(sums.len(), |after| peak + after);
    (begins as f64 - reach as f64, ends - begins)
}

/// 音の全体に合わせた読み。
pub(super) struct Fit {
    pub(super) beat: Beat,
    /// 打音の頭の裏づけ ([`confirmed`]) があるか。
    pub(super) confirmed: bool,
    /// 拍のところで増え終わるまでの、点の数 ([`rise`])。テンポのゆれる音では測らない (0)。
    pub(super) width: usize,
}

/// 読みを音の全体に合わせる。
pub(super) fn fit(
    curve: &Curve,
    (from, reading): (usize, &Reading),
    hits: &[u32],
    (frames, rate): (u64, SampleRate),
) -> Result<Fit, NoBeat> {
    let straight = |bars: &[Bar]| {
        let sure = bars.iter().filter(|bar| bar.sure);
        let sure = sure.map(|bar| (bar.number, bar.at));
        // 1 小節しかなければ、読みの長さのまま。
        let only = (reading.bar + from as f64, reading.beat * 4.0);
        let (start, slope) = line(sure.clone()).unwrap_or(only);
        let off = sure.map(|(number, at)| (at - start - number * slope).abs());
        (off.fold(0.0, f64::max) <= STRAIGHT).then_some((start, slope))
    };
    let begins = first_hit(&curve.whole, 0.15) as f64 - 4.0;
    let mut bars = follow(&curve.whole, from, reading);
    let mut found = straight(&bars);
    if found.is_none() {
        // ゆれる音は、長く重ねると頭がにじむ。音の始まるところの、短いあいだで読み直す。
        let from = whole(begins.max(0.0));
        let short = whole(reading.beat * 16.0).max(PER_SECOND * 6);
        let local = nearby(
            curve,
            from..(from + short).min(curve.whole.len()),
            reading.beat,
        );
        bars = follow(&curve.whole, from, &local);
        found = straight(&bars);
    }
    let steady = found.is_some();
    let sure = bars.iter().filter(|bar| bar.sure);
    let sure = sure.map(|bar| (bar.number, bar.at));
    let ends = sure.clone().next().zip(sure.clone().next_back());
    let (start, slope) = found.unwrap_or_default();
    let per_point = f64::from(rate.hz()) / PER_SECOND as f64;
    let near = NEAR * f64::from(rate.hz());
    let confirmed = confirmed(hits, &bars, per_point, near);
    if !steady {
        // 確かめられた小節が 1 つだけなら、長さは求まらない。
        let ends = ends.filter(|(a, b)| b.0 > a.0);
        let (a, b) = ends.ok_or(NoBeat::NoPulse)?;
        let mean = (b.1 - a.1) / (b.0 - a.0);
        let pairs = bars.iter().zip(bars.iter().skip(1));
        let wild = pairs
            .clone()
            .any(|(a, b)| ((b.at - a.at) / mean - 1.0).abs() > WANDER);
        if wild {
            return Err(NoBeat::Wandering);
        }
        let first = bars.iter().find(|bar| bar.at >= begins);
        let first = first.map_or(a.1, |bar| bar.at) * per_point;
        // すぐ近くに打音の頭があれば、そこ。
        let away = |hit: &f64| (hit - first).abs();
        let closest = hits.iter().map(|hit| f64::from(*hit));
        let closest = closest.min_by(|a, b| away(a).total_cmp(&away(b)));
        let closest = closest.filter(|hit| away(hit) <= 2.0 * near);
        let first = closest.unwrap_or(first);
        let beat = Beat {
            bpm: 240.0 * PER_SECOND as f64 / mean,
            first: Some(whole(first.max(0.0)) as u64),
            steady,
        };
        return Ok(Fit {
            beat,
            confirmed,
            width: 0,
        });
    }
    let (mut beat, mut first) = (slope / 4.0 * per_point, start * per_point);
    if on_hits(hits, beat, first, near).is_none() {
        first += rise(&curve.whole, start, slope / 4.0).0 * per_point;
    }
    for _ in 0..2 {
        if let Some(better) = on_hits(hits, beat, first, near) {
            (beat, first) = better;
        }
    }
    // 長さが、ちょうど 1・2・4・8・16 小節なら、そこからテンポが決まる。
    for bars in [1.0, 2.0, 4.0, 8.0, 16.0] {
        let exact = frames as f64 / (bars * 4.0);
        let off = (beat - exact).abs() * bars * 4.0;
        if off <= 0.012 * f64::from(rate.hz()) && (beat / exact - 1.0).abs() <= 0.003 {
            beat = exact;
        }
    }
    let begins = begins * per_point;
    let bar = beat * 4.0;
    let ahead = ((begins - first) / bar).ceil();
    let mut first = first + ahead * bar;
    // とても短い音で、終わりの先に出たら、前の小節へ戻す。
    let over = first + 1.0 - frames as f64;
    if over > 0.0 {
        first -= (over / bar).ceil() * bar;
    }
    // 頭から始まる音で、計算の端数だけ手前になったもの。
    first = first.max(0.0);
    let beat = Beat {
        bpm: 60.0 * f64::from(rate.hz()) / beat,
        first: Some(whole(first + 0.5) as u64),
        steady,
    };
    let (_, width) = rise(&curve.whole, first / per_point, slope / 4.0);
    Ok(Fit {
        beat,
        confirmed,
        width,
    })
}
