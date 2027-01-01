//! 線 1 つの形 (制御側が作る) と、あるテンポでの区間 (読むところが求める)。
//!
//! # 計画にあるもの、読むところが求めるもの
//!
//! 急すぎる線 ([`Steep`]) は、頭での飛びとして鳴らす。急かどうかは、1 フレームに進む tick の数で決まるので、テンポで変わる。同じクリップが、
//! 曲のテンポの違うところで鳴るので、計画を作るときには決められない。
//!
//! - **計画にあるもの** ([`Line`]): 点ごとに 1 つ。テンポによらない。急かどうかを決めるのに要る数だけを持つ。テンポのつまみを動かしても、
//!   作り直さない。
//! - **読むところが求めるもの** ([`Parts`]): いまの線の、いまのテンポでの区間。線に入ったときと、テンポが変わったときだけ求める。
//!
//! 値の飛ぶところも、テンポで変わる (急な線は、頭で飛ぶ)。だから、数えておかずに、越えたあいだの線を見る ([`Lane::leaps`])。どのテンポでも
//! 飛ばないと分かっている線は、計画の印 (`next`) で読み飛ばす。

use aoto_core::{Automated, Beats, Envelope, ParamValue, PointShape, SampleRate};

use super::bent::Bent;
use super::Scale;

/// 区間の中での動き方。
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Shape {
    Hold,
    /// 1 tick に動く量。
    Line(f64),
    /// 1 tick に掛かる倍率の対数。
    Curve(f64),
    /// 曲がった線: `g` tick で、`span * (e^(rate g) - 1)` だけ動く ([`bent`])。
    Bent {
        span: f64,
        rate: f64,
    },
    /// 同じく、対数の目盛りのもの: 倍率の対数が、それだけ動く。
    BentCurve {
        span: f64,
        rate: f64,
    },
}

/// あるテンポでの、線の区間 1 つ。次の区間の頭まで続く。
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Segment {
    /// クリップか曲の頭からの tick。
    pub(super) from: u64,
    /// 線の頭の tick と、そこの値。曲がった線の急なところのうしろでは、区間の頭より前 ([`bent`])。
    pub(super) head: u64,
    pub(super) value: ParamValue,
    /// 線の終わりの値。
    pub(super) end: f32,
    pub(super) shape: Shape,
}

impl Segment {
    #[expect(
        clippy::cast_possible_truncation,
        reason = "f32 の 2 つの値のあいだにあるので、あふれない"
    )]
    pub(super) fn at(&self, tick: u64) -> ParamValue {
        let (Some(start), true) = (self.value.number(), self.shape != Shape::Hold) else {
            return self.value;
        };
        let start = f64::from(start);
        let gone = tick.saturating_sub(self.head) as f64;
        let value = match self.shape {
            Shape::Hold => start,
            Shape::Line(slope) => start + slope * gone,
            Shape::Curve(rate) => start * (rate * gone).exp(),
            Shape::Bent { span, rate } => start + span * (rate * gone).exp_m1(),
            Shape::BentCurve { span, rate } => start * (span * (rate * gone).exp_m1()).exp(),
        };
        let end = f64::from(self.end);
        // 計算の丸めで、書いた値の範囲から出ない。
        ParamValue::Number(value.clamp(start.min(end), start.max(end)) as f32)
    }
}

/// 点 1 つから次の点までの線。テンポによらない。
#[derive(Debug, Clone, Copy, PartialEq)]
struct Line {
    /// クリップか曲の頭からの tick。
    from: u64,
    /// すぐ前の線の、終わりの値。はじめの線では、自分の頭の値。
    before: ParamValue,
    value: ParamValue,
    end: f32,
    /// 急でないところの動き方。
    shape: Shape,
    steep: Steep,
    /// これより後ろの、頭か途中で値が飛ぶかもしれない、はじめの線の番号。なければ、線の数。
    next: usize,
}

/// 線が、つまみのつなぎ (`Scale::ramp` フレームで、多くても端から端まで) より急に動くのは、どんなときか。
#[derive(Debug, Clone, Copy, PartialEq)]
enum Steep {
    Never,
    /// まっすぐな線: 長さ `ticks` が `pull` フレームより短いとき、全体が、値 `shown` への飛びになる。
    Whole {
        pull: f64,
        ticks: f64,
        shown: f32,
    },
    /// 曲がった線: 急なところだけ。`heard` tick より後ろは鳴らない。
    Part {
        line: Bent,
        heard: u64,
    },
}

/// 線 1 つの、あるテンポでの区間: ふつうは 1 つ、曲がった線に急なところがあれば 2 つ。
pub(super) type Parts = [Option<Segment>; 2];

/// 線の中の場所: 何番めの線の、何番めの区間か。
pub(super) type Place = (usize, usize);

impl Line {
    fn hold(from: u64, value: ParamValue) -> Self {
        Self {
            from,
            before: value,
            value,
            end: value.number().unwrap_or(0.0),
            shape: Shape::Hold,
            steep: Steep::Never,
            next: 0,
        }
    }

    /// 点 `own` から次の点までの線。クリップの長さは `length` tick。
    fn new(own: &Point, next: Option<&Point>, scale: Option<&Scale>, length: u64) -> Self {
        let &(from, value, shape) = own;
        let held = Self::hold(from, value);
        let ends = value.number().zip(next).zip(scale);
        let (Some(((start, &(until, to, _)), scale)), PointShape::Line(bend)) = (ends, shape)
        else {
            return held;
        };
        let to = to.number().unwrap_or(start);
        let gone = until.saturating_sub(from);
        let (ticks, heard) = (gone as f64, length.min(until).saturating_sub(from));
        let (a, b) = (f64::from(start), f64::from(to));
        if start.to_bits() == to.to_bits() {
            return held;
        }
        let moving = Self { end: to, ..held };
        if let Some(rate) = bend.rate(b > a) {
            let line = Bent {
                from: a,
                to: b,
                bend,
                rate,
                ticks: gone.max(1),
            };
            return Self {
                shape: line.shape(scale),
                steep: Steep::Part { line, heard },
                ..moving
            };
        }
        Self {
            shape: if scale.log.is_some() {
                Shape::Curve((b / a).ln() / ticks)
            } else {
                Shape::Line((b - a) / ticks)
            },
            steep: Steep::Whole {
                pull: scale.share(a, b) * f64::from(scale.ramp),
                ticks,
                // 終わりより後ろの点は鳴らないが、そこへ向かう線は、終わりまで書いたとおりに引く。
                shown: scale.between(a, b, heard as f64 / ticks.max(1.0)),
            },
            ..moving
        }
    }

    /// 1 フレームに `speed` tick 進むテンポでの区間。
    fn parts(&self, scale: Option<&Scale>, speed: f64) -> Parts {
        let whole = Segment {
            from: self.from,
            head: self.from,
            value: self.value,
            end: self.end,
            shape: self.shape,
        };
        match (&self.steep, scale) {
            (Steep::Whole { pull, ticks, shown }, _) if *pull > ticks / speed => {
                let held = Segment {
                    value: ParamValue::Number(*shown),
                    end: *shown,
                    shape: Shape::Hold,
                    ..whole
                };
                [Some(held), None]
            }
            (Steep::Part { line, heard }, Some(scale)) => {
                let pieces = line.pieces((scale, self.shape), speed, *heard);
                pieces.map(|piece| {
                    piece.map(|(gone, value, end, shape)| Segment {
                        from: self.from + gone,
                        head: self.from,
                        value,
                        end,
                        shape,
                    })
                })
            }
            _ => [Some(whole), None],
        }
    }

    /// どのテンポでも、頭でも途中でも、値が飛ばないか。
    fn is_smooth(&self, scale: Option<&Scale>) -> bool {
        let meets = |value| meets(scale, self.before, value);
        match self.steep {
            Steep::Never => meets(self.value),
            Steep::Whole { shown, .. } => meets(self.value) && meets(ParamValue::Number(shown)),
            Steep::Part { .. } => false,
        }
    }
}

/// エンベロープ 1 つの線。
#[derive(Debug, PartialEq)]
pub(super) struct Lane {
    pub(super) target: Automated,
    scale: Option<Scale>,
    lines: Box<[Line]>,
    /// クリップの長さ。曲の線では `u64::MAX`。
    length: u64,
}

impl Lane {
    /// 長さ `length` tick のクリップの線。確保する (制御側で呼ぶ)。
    pub(super) fn new(envelope: &Envelope, length: u64, rate: SampleRate) -> Self {
        let target = envelope.target;
        let scale = Scale::of(target, rate);
        let mut points: Vec<Point> = Vec::new();
        for point in envelope.points.iter() {
            let Ok(beat) = Beats::from_f64(point.beat) else {
                continue;
            };
            // 1 tick より近い点は、あとのものだけが残る。
            points.pop_if(|(tick, ..)| *tick == beat.ticks());
            points.push((beat.ticks(), point.value, point.shape));
        }
        let mut lines: Vec<Line> = Vec::with_capacity(points.len() + 1);
        // 鳴る範囲に点が 1 つもなければ (クリップを短くして、どれも隠れた)、動かさない。
        let mut heard = points.first().filter(|(tick, ..)| *tick < length);
        if let Some((_, value, _)) = heard.take_if(|(tick, ..)| *tick > 0) {
            lines.push(Line::hold(0, *value));
        }
        let next = points.iter().skip(1).map(Some).chain([None]);
        for (own, next) in points.iter().zip(next) {
            if own.0 >= length {
                break;
            }
            let mut made = Line::new(own, next, scale.as_ref(), length);
            if let Some(last) = lines.last() {
                made.before = match last.value {
                    ParamValue::Number(_) => ParamValue::Number(last.end),
                    chosen => chosen,
                };
            }
            lines.push(made);
        }
        let mut next = lines.len();
        for (at, line) in lines.iter_mut().enumerate().rev() {
            line.next = next;
            if !line.is_smooth(scale.as_ref()) {
                next = at;
            }
        }
        Self {
            target,
            scale,
            lines: lines.into_boxed_slice(),
            length,
        }
    }

    pub(super) const fn is_empty(&self) -> bool {
        self.lines.is_empty()
    }

    /// `tick` のある線の番号。`near` は、前に読んだ線。
    pub(super) fn seek(&self, near: usize, tick: u64) -> usize {
        for at in [near, near + 1] {
            let own = self.lines.get(at).is_some_and(|own| own.from <= tick);
            if own && self.until(at).is_none_or(|until| tick < until) {
                return at;
            }
        }
        let after = self.lines.partition_point(|own| own.from <= tick);
        after.saturating_sub(1)
    }

    /// `line` 番めの線の次の線の、頭の tick。
    pub(super) fn until(&self, line: usize) -> Option<u64> {
        self.lines.get(line + 1).map(|next| next.from)
    }

    /// `line` 番めの線の、1 フレームに `speed` tick 進むテンポでの区間。
    pub(super) fn parts(&self, line: usize, speed: f64) -> Parts {
        let own = self.lines.get(line);
        own.map_or([None; 2], |own| own.parts(self.scale.as_ref(), speed))
    }

    /// 場所 `from` から `to` までに、値の飛ぶところを越えるか (`from` の頭は含まず、`to` の頭は含む)。
    pub(super) fn leaps(&self, from: Place, to: Place, speed: f64) -> bool {
        let (from, to) = (from.min(to), from.max(to));
        if from == to {
            return false;
        }
        if from.0 == to.0 {
            return self.leaps_in(from.0, speed, false, true);
        }
        if from.1 == 0 && self.leaps_in(from.0, speed, false, true) {
            return true;
        }
        let after = |line: usize| self.lines.get(line).map_or(to.0, |own| own.next);
        let mut line = after(from.0);
        while line < to.0 {
            if self.leaps_in(line, speed, true, true) {
                return true;
            }
            line = after(line);
        }
        line == to.0 && self.leaps_in(to.0, speed, true, to.1 > 0)
    }

    /// `line` 番めの線の、頭 (`head`) か、途中の境 (`inside`) で、値が飛ぶか。
    fn leaps_in(&self, line: usize, speed: f64, head: bool, inside: bool) -> bool {
        let Some(own) = self.lines.get(line) else {
            return false;
        };
        let scale = self.scale.as_ref();
        let [first, second] = own.parts(scale, speed);
        let Some(first) = first else {
            return false;
        };
        (head && !meets(scale, own.before, first.value))
            || (inside
                && second.is_some_and(|second| {
                    !meets(scale, first.at(second.from), second.at(second.from))
                }))
    }

    /// ループの終わりの場所。
    pub(super) fn last(&self, speed: f64) -> Place {
        let line = self.lines.len().saturating_sub(1);
        let [_, second] = self.parts(line, speed);
        (line, usize::from(second.is_some()))
    }

    /// ループを折り返すところで、値が飛ばないか。
    pub(super) fn is_seamless(&self, speed: f64) -> bool {
        let [first, _] = self.parts(0, speed);
        let [own, second] = self.parts(self.lines.len().saturating_sub(1), speed);
        let last = second.or(own);
        last.zip(first).is_none_or(|(last, first)| {
            meets(self.scale.as_ref(), last.at(self.length), first.at(0))
        })
    }
}

/// 点と、次の点までの動き方。
type Point = (u64, ParamValue, PointShape);

/// 続けて鳴らして、飛ばない値か (計算の丸めの違いは、飛びではない)。
fn meets(scale: Option<&Scale>, before: ParamValue, after: ParamValue) -> bool {
    match (scale, before.number(), after.number()) {
        (Some(scale), Some(a), Some(b)) => {
            a.to_bits() == b.to_bits() || scale.share(a.into(), b.into()) < 1e-6
        }
        _ => before == after,
    }
}
