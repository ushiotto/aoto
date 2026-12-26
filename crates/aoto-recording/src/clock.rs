//! 流れの時計: フレームの番号と、ホストの時刻の対応。
//!
//! コールバックごとに 1 つ届く (フレーム, 時刻) の点に、直線を当てる。1 点だけを読むと、その点の時刻のゆらぎが、そのまま
//! 位置のずれになる。レートを決め打ちにすると、2 つのデバイスの時計の差が、窓の長さのぶんだけずれになる。だから、
//! 知りたいフレームの前後 [`WINDOW_NANOS`] の点から、傾きも一緒に求める。点が少なければ、傾きは公称のレートとする。

use std::collections::VecDeque;

/// ホストの時計の時刻と、それがデバイスの言ったものか (偽なら、コールバックが呼ばれた時刻からの見積もり)。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Instant {
    pub nanos: u64,
    pub timed: bool,
}

/// 直線を当てる点の範囲: 知りたいところの前後 1 秒。
pub const WINDOW_NANOS: u64 = 1_000_000_000;

/// 傾きを求めるのに要る点の数と、その端から端までの長さ。
const POINTS_FOR_SLOPE: usize = 8;
const SPAN_FOR_SLOPE: f64 = 0.2e9;

/// 公称のレートからの、傾きのずれの上限 (1000 ppm)。水晶のずれは、その 1 割もない。
const MAX_SKEW: f64 = 1e-3;

/// 覚えておく点の数の上限。
const KEPT: usize = 32_768;

/// 流れ 1 つの時計。
#[derive(Debug)]
pub struct Clock {
    rate: f64,
    points: VecDeque<(u64, u64)>,
}

/// 点に当てた直線。`frame` のところで `nanos` を通り、1 フレームに `period` ナノ秒進む。
#[derive(Debug, Clone, Copy)]
struct Line {
    frame: u64,
    nanos: u64,
    /// `(frame, nanos)` からの、当てた直線のずれ (ナノ秒)。
    lift: f64,
    period: f64,
}

/// `a - b` を、桁を落とさずに。
fn difference(a: u64, b: u64) -> f64 {
    if a >= b {
        (a - b) as f64
    } else {
        -((b - a) as f64)
    }
}

impl Clock {
    #[must_use]
    pub fn new(rate: u32) -> Self {
        Self {
            rate: f64::from(rate.max(1)),
            points: VecDeque::new(),
        }
    }

    /// フレーム `frame` の時刻は `nanos`。
    pub fn push(&mut self, frame: u64, nanos: u64) {
        if self.points.len() >= KEPT {
            self.points.pop_front();
        }
        self.points.push_back((frame, nanos));
    }

    /// 最後に届いた点。
    #[must_use]
    pub fn last(&self) -> Option<(u64, u64)> {
        self.points.back().copied()
    }

    /// `near` (点に対する距離、ナノ秒) が窓に入る点に、直線を当てる。
    fn fit(&self, near: impl Fn(u64, u64) -> f64) -> Option<Line> {
        let window = WINDOW_NANOS as f64;
        let nearest = self
            .points
            .iter()
            .min_by(|a, b| near(a.0, a.1).total_cmp(&near(b.0, b.1)))?;
        let nominal = 1e9 / self.rate;
        let mut points = 0usize;
        let (mut sum_x, mut sum_y) = (0.0, 0.0);
        let within = || {
            self.points
                .iter()
                .filter(|(frame, at)| near(*frame, *at) <= window)
        };
        // 時刻から公称の傾きを引いた残りに当てる。残りは小さいので、桁が落ちない。
        let place = |frame: u64, nanos: u64| {
            let x = difference(frame, nearest.0) * nominal;
            (x, difference(nanos, nearest.1) - x)
        };
        let (mut low, mut high) = (f64::INFINITY, f64::NEG_INFINITY);
        for (frame, nanos) in within() {
            let (x, y) = place(*frame, *nanos);
            (sum_x, sum_y) = (sum_x + x, sum_y + y);
            (low, high) = (low.min(x), high.max(x));
            points += 1;
        }
        if points == 0 {
            return Some(Line {
                frame: nearest.0,
                nanos: nearest.1,
                lift: 0.0,
                period: nominal,
            });
        }
        let count = points as f64;
        let (mean_x, mean_y) = (sum_x / count, sum_y / count);
        let mut skew = 0.0;
        if points >= POINTS_FOR_SLOPE && high - low >= SPAN_FOR_SLOPE {
            let (mut top, mut bottom) = (0.0, 0.0);
            for (frame, nanos) in within() {
                let (x, y) = place(*frame, *nanos);
                top += (x - mean_x) * (y - mean_y);
                bottom += (x - mean_x) * (x - mean_x);
            }
            skew = (top / bottom).clamp(-MAX_SKEW, MAX_SKEW);
        }
        Some(Line {
            frame: nearest.0,
            nanos: nearest.1,
            lift: mean_y - skew * mean_x,
            period: nominal * (1.0 + skew),
        })
    }

    /// フレーム `frame` の時刻 (ナノ秒)。点が 1 つもなければ `None`。
    #[must_use]
    pub fn nanos_of(&self, frame: u64) -> Option<i64> {
        let nominal = 1e9 / self.rate;
        let line = self.fit(|at, _| (difference(at, frame) * nominal).abs())?;
        let after = line.lift + difference(frame, line.frame) * line.period;
        Some(signed(line.nanos).saturating_add(rounded(after)))
    }

    /// 時刻 `nanos` のフレーム (いちばん近いもの。最初の点より前なら、負にもなる)。
    #[must_use]
    pub fn frame_at(&self, nanos: i64) -> Option<i64> {
        let distance = |at: u64| nanos.saturating_sub(signed(at)) as f64;
        let line = self.fit(|_, at| distance(at).abs())?;
        let frames = (distance(line.nanos) - line.lift) / line.period;
        Some(signed(line.frame).saturating_add(rounded(frames)))
    }
}

pub(crate) fn signed(value: u64) -> i64 {
    i64::try_from(value).unwrap_or(i64::MAX)
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "範囲の外は端に飽和する。使うのは、数日ぶんのナノ秒とフレームまで"
)]
pub(crate) fn rounded(value: f64) -> i64 {
    value.round() as i64
}
