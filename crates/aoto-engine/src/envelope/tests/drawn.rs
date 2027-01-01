//! 答え合わせの、線の読み方: 書いた点から、定義のとおりに 1 か所ずつ引く。エンジンの区間も、曲がりの式も使わない。

use aoto_core::{Envelope, EnvelopePoint, PointShape, TICKS_PER_BEAT};

use super::{Aim, Place};

pub(super) fn tick(point: &EnvelopePoint) -> f64 {
    (point.beat * TICKS_PER_BEAT as f64).round()
}

/// 線の定義そのもの: 長さ `length` のクリップの、`at` tick での場所。1 フレームは `frame` tick。急すぎる線は、頭での飛び。
/// 鳴る範囲に点がなければ `None`。
fn line(envelope: &Envelope, aim: &Aim, (frame, length): (f64, f64), at: f64) -> Option<f64> {
    let place = |point: &EnvelopePoint| aim.place(f64::from(point.value.number().expect("number")));
    let points = &envelope.points;
    if tick(&points[0]) >= length {
        return None;
    }
    // 長さを変えたすぐあとは、もう鳴らないところを読むことがある。そこには線がないので、最後の点まで。
    let heard = |point: &EnvelopePoint| tick(point) <= at && tick(point) < length;
    let Some(last) = points.iter().rposition(heard) else {
        return Some(place(&points[0]));
    };
    let own = &points[last];
    let (PointShape::Line(bend), Some(next)) = (own.shape, points.get(last + 1)) else {
        return Some(place(own));
    };
    let (a, b) = (place(own), place(next));
    let ticks = tick(next) - tick(own);
    let value = |gone: f64| {
        let part = (gone / ticks).min(1.0);
        let curved = !bend.is_none() && a != b;
        a + (b - a)
            * if curved {
                aoto_cases::bent(bend.get(), b > a, part)
            } else {
                part
            }
    };
    // 終わりより後ろへ向かう線は、終わりまで。
    let (gone, heard) = (at - tick(own), length - tick(own));
    let Some((from, to)) = steep(aim, frame, (own, next)) else {
        return Some(value(gone));
    };
    // 急すぎるところは、その頭での飛び。
    Some(value(if (from..to).contains(&gone) {
        to.min(heard)
    } else {
        gone
    }))
}

/// `own` から `next` への線の、つまみより急なところ (`own` からの tick)。傾きは 1 つの向きにしか変わらないので、端から 1 続き。
fn steep(
    aim: &Aim,
    frame: f64,
    (own, next): (&EnvelopePoint, &EnvelopePoint),
) -> Option<(f64, f64)> {
    let PointShape::Line(bend) = own.shape else {
        return None;
    };
    let place = |point: &EnvelopePoint| aim.place(f64::from(point.value.number().expect("number")));
    let (a, b) = (place(own), place(next));
    let ticks = tick(next) - tick(own);
    let rate = bend.get() * if b > a { -8.0 } else { 8.0 };
    // まっすぐな線の何倍急か。`rate` が小さければ、割り算が崩れる。
    let times = |gone: f64| {
        if rate.abs() < 1e-9 {
            1.0
        } else {
            rate * (rate * gone / ticks).exp() / (rate.exp() - 1.0)
        }
    };
    let is_steep = |gone: f64| (b - a).abs() * f64::from(aim.ramp) * times(gone) > ticks / frame;
    // 傾きの変わる向きに、境の tick を二分探索で探す: 頭と同じ側にいるあいだ、進む。
    let starts = is_steep(0.0);
    let (mut low, mut high) = (0.0, ticks);
    while high - low > 1.0 {
        let middle = f64::midpoint(low, high).floor();
        if is_steep(middle) == starts {
            low = middle;
        } else {
            high = middle;
        }
    }
    if starts {
        Some((0.0, high))
    } else {
        (high < ticks).then_some((high, ticks))
    }
}

/// 点と、曲がった線の急なところの境: 値の飛びうるところ (tick)。
fn corners(envelope: &Envelope, aim: &Aim, frame: f64) -> Vec<f64> {
    let points = &envelope.points;
    let mut all: Vec<f64> = points.iter().map(tick).collect();
    for pair in points.windows(2) {
        if let Some((from, to)) = steep(aim, frame, (&pair[0], &pair[1])) {
            all.extend([tick(&pair[0]) + from, tick(&pair[0]) + to]);
        }
    }
    all
}

/// 飛ぶところの直前 (tick)。線の上なら、ここから動く量は、飛びと見分けられるほど小さい。
const JUST: f64 = 1e-3;
/// 線 1 つを読むのに要るもの: 1 フレームの tick と、いまのクリップの長さ (線はこの長さで終わる)。
type Clock = (f64, f64);

/// `(from, to]` (クリップを起動してからの tick) のどこかで、値が飛ぶか。`length` は、そのときに鳴っていた 1 周の長さ: 長さを
/// 変えたすぐあとは、いまのクリップの長さと違う。
pub(super) fn breaks(
    envelope: &Envelope,
    aim: &Aim,
    clock: Clock,
    length: f64,
    (from, to): (f64, f64),
) -> bool {
    let line = |at: f64| line(envelope, aim, clock, at).expect("points");
    let laps = [(from / length).floor(), (to / length).floor()];
    let mut edges: Vec<(f64, f64)> = Vec::new();
    for lap in laps {
        let points = corners(envelope, aim, clock.0).into_iter();
        let points = points.filter(|at| (1.0..clock.1).contains(at));
        // 1 周に入らなかった点は、折り返すところで越える。
        let points = points.map(|at| (lap * length + at.min(length), line(at) - line(at - JUST)));
        edges.extend(points);
        edges.push((lap * length, line(0.0) - line(clock.1 - JUST)));
    }
    let mut edges = edges.into_iter();
    edges.any(|(at, step)| from < at && at <= to && step.abs() > 1e-6)
}

/// フレーム `place` での値の場所。受け持つ拍のどこかで飛ぶなら、最後に越えた点 (か頭) での値。そうでなければ、頭での値。
pub(super) fn seen(envelope: &Envelope, aim: &Aim, clock: Clock, place: Place) -> Option<f64> {
    let length = place.length as f64;
    let (from, to) = (place.elapsed as f64, place.end as f64);
    let line = |at: f64| line(envelope, aim, clock, at);
    line(0.0)?;
    if !breaks(envelope, aim, clock, length, (from, to)) {
        return line(from % length);
    }
    let points = corners(envelope, aim, clock.0).into_iter();
    let last = points.filter(|at| *at <= to % length && *at < clock.1);
    line(last.fold(0.0, f64::max))
}
