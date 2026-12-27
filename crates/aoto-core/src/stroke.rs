//! 手の動きを、エンベロープの点にする ([`written`])。
//!
//! 受け取るのは、つまみに触って ([`Stroke::moves`] の最初) から放す ([`Stroke::end`]) までの動き。返すのは、そのあいだに聞こえたものを鳴らし直す
//! 点の並び。だれが、いつ、どの起動で触ったかは、呼ぶ側が決める (時計も、いまの状態も、ここにはない)。
//!
//! - 触っていたところだけを替え、ほかは、前の線のまま (音も、点も)。クリップを何周もしたら、残るのは、最後に通った 1 周ぶん。
//! - 近い動き ([`Stroke::joined`] 以内) のあいだは線、離れていれば、次に動くまで前の値のまま。線の引けない値 ([`Automation::Hold`]) と、
//!   「オフ」の前後は、いつも前の値のまま。放すまでは、最後の値のまま。
//! - 線で書けば 1 刻み ([`STEP`]) も違わない動きは、残さない。まとめて間引くので、間引いた線のずれは、足し重ならない。
//! - 点が上限 ([`MAX_ENVELOPE_POINTS`]) に収まらなければ、収まるところまでを書く ([`Written::Until`])。

use crate::envelope::{Automated, Envelope, EnvelopePoint, PointShape, MAX_ENVELOPE_POINTS};
use crate::mixer::MixParam;
use crate::parameters::{Automation, ParamValue, Range, Scaling};
use crate::time::{Beats, MIN_CLIP_LOOP};

/// 間引いてよいずれ: つまみの端から端までの、これだけ。画面のつまみを、細かく動かす 1 刻み。
pub const STEP: f64 = 1.0 / 400.0;

/// 触ってから放すまで。時刻は、クリップが鳴り始めてから進んだ長さ (tick。ループを折り返しても戻らない)。
#[derive(Debug, Clone, Copy)]
pub struct Stroke<'a> {
    pub target: Automated,
    /// 動いたときと、そのときからの値。時刻の順で、同じ時刻なら、あとのもの。
    pub moves: &'a [(Beats, ParamValue)],
    pub end: Beats,
    /// これより離れた動きのあいだは、線にしない。
    pub joined: Beats,
}

/// [`written`] の結果。
#[derive(Debug, Clone, PartialEq)]
pub enum Written {
    /// すべて書けた。
    Whole(Vec<EnvelopePoint>),
    /// 点が多すぎるので、ここまで。
    Until(Beats, Vec<EnvelopePoint>),
    /// 1 つも書けない: 触っていないか、前の線だけで、点がいっぱい。
    Nothing,
}

/// `stroke` を、長さ `length` のクリップの、前の線 `before` に書いたもの。`stored` は、触る前の、つまみの値 (線がなければ、
/// 触っていないところは、これで鳴っていた)。
#[must_use]
pub fn written(
    before: Option<&Envelope>,
    stored: ParamValue,
    length: Beats,
    stroke: Stroke<'_>,
) -> Written {
    let own = Line::before(before, stored);
    let length = length.max(MIN_CLIP_LOOP).ticks();
    let fits = |points: &Vec<EnvelopePoint>| points.len() <= MAX_ENVELOPE_POINTS;
    let Some(whole) = drawn(&own, length, stroke) else {
        return Written::Nothing;
    };
    if fits(&whole) {
        return Written::Whole(whole);
    }
    // 動きの初めの `count` 個だけを、その次が動くところまで。
    let first = |count: usize| {
        let (moves, rest) = stroke.moves.split_at_checked(count)?;
        let end = rest.first()?.0;
        let points = drawn(
            &own,
            length,
            Stroke {
                moves,
                end,
                ..stroke
            },
        )?;
        Some((end, points))
    };
    let (mut low, mut high) = (0, stroke.moves.len());
    let mut best = None;
    while high - low > 1 {
        let middle = low + (high - low) / 2;
        match first(middle).filter(|(_, points)| fits(points)) {
            Some(found) => (low, best) = (middle, Some(found)),
            None => high = middle,
        }
    }
    best.map_or(Written::Nothing, |(end, points)| {
        Written::Until(end, points)
    })
}

/// 時刻と、そこからの値と、次までの動き方。
type Knot = (u64, ParamValue, PointShape);

/// つまみの目盛り。
#[derive(Debug, Clone, Copy)]
struct Scale {
    min: f64,
    max: f64,
    log: bool,
}

impl Scale {
    /// `target` の目盛り。数でないもの (選択肢) は `None`。
    fn of(target: Automated) -> Option<Self> {
        let (min, max, scaling) = match target {
            Automated::DeviceParam { param, .. } => {
                let own = param.descriptor();
                let Range::Number { min, max, .. } = own.range else {
                    return None;
                };
                (min, max, own.scaling)
            }
            Automated::TrackMix { param } => {
                let own = param.descriptor();
                (own.min, own.max, own.scaling)
            }
            Automated::SendLevel { .. } => {
                let own = MixParam::VolumeDb.descriptor();
                (own.min, own.max, own.scaling)
            }
        };
        Some(Self {
            min: min.into(),
            max: max.into(),
            log: scaling == Scaling::Logarithmic,
        })
    }

    /// `value` の、端から端までの中の位置。
    fn share(self, value: f64) -> f64 {
        if self.log {
            (value / self.min).ln() / (self.max / self.min).ln()
        } else {
            (value - self.min) / (self.max - self.min)
        }
    }

    /// `from` から `to` への線の、`part` (0 から 1) のところ。
    #[expect(
        clippy::cast_possible_truncation,
        reason = "f32 の 2 つの値のあいだにあるので、あふれない"
    )]
    fn between(self, from: f64, to: f64, part: f64) -> f32 {
        let value = if self.log {
            from * (to / from).powf(part)
        } else {
            from + (to - from) * part
        };
        value.clamp(from.min(to), from.max(to)) as f32
    }
}

/// 線の、`from` から `to` への途中の `tick` での値。
fn between(target: Automated, from: Knot, to: Option<Knot>, tick: u64) -> ParamValue {
    let line = || {
        let (scale, to) = (Scale::of(target)?, to?);
        let (a, b) = (from.1.number()?, to.1.number()?);
        let part = tick.saturating_sub(from.0) as f64 / to.0.saturating_sub(from.0) as f64;
        (from.2 == PointShape::Linear)
            .then(|| scale.between(a.into(), b.into(), part.min(1.0)).into())
    };
    line().unwrap_or(from.1)
}

/// 前の線。
struct Line<'a> {
    /// 1 tick より近い点は、あとのものだけ。どれも、もとの点と一緒に持つ (残す点は、書いてあったまま)。
    points: Vec<(u64, &'a EnvelopePoint)>,
    target: Option<Automated>,
    stored: ParamValue,
}

impl<'a> Line<'a> {
    fn before(envelope: Option<&'a Envelope>, stored: ParamValue) -> Self {
        let mut points: Vec<(u64, &EnvelopePoint)> = Vec::new();
        for point in envelope.iter().flat_map(|own| own.points.iter()) {
            if let Ok(beat) = Beats::from_f64(point.beat) {
                points.pop_if(|(tick, _)| *tick == beat.ticks());
                points.push((beat.ticks(), point));
            }
        }
        Self {
            points,
            target: envelope.map(|own| own.target),
            stored,
        }
    }

    fn knot(&self, index: usize) -> Option<Knot> {
        let (tick, point) = self.points.get(index)?;
        Some((*tick, point.value, point.shape))
    }

    /// `tick` での値と、そこからの動き方。
    fn at(&self, tick: u64) -> (ParamValue, PointShape) {
        let after = self.points.partition_point(|(own, _)| *own <= tick);
        let from = after.checked_sub(1).and_then(|own| self.knot(own));
        match (from, self.target) {
            (Some(from), Some(target)) => {
                let next = self.knot(after);
                let shape = if next.is_some() {
                    from.2
                } else {
                    PointShape::Hold
                };
                (between(target, from, next, tick), shape)
            }
            // 最初の点より前は、最初の点の値。
            _ => {
                let first = self.points.first().map(|(_, point)| point.value);
                (first.unwrap_or(self.stored), PointShape::Hold)
            }
        }
    }

    /// `from` から `to` の手前までを、そのまま鳴らす点。`cut` なら、`to` の手前で終わる: そのあとに何を足しても、ここの音は変わらない。
    fn kept(&self, from: u64, to: u64, cut: bool) -> Vec<EnvelopePoint> {
        let inside = self.points.iter();
        let inside = inside.filter(|(tick, _)| (from..to).contains(tick));
        let mut kept: Vec<(u64, EnvelopePoint)> =
            inside.map(|(tick, own)| (*tick, **own)).collect();
        // 頭では、あとの点の値が、そのまま前へ延びている。
        let starts = kept
            .first()
            .is_some_and(|(tick, _)| *tick == from || from == 0);
        if from < to && !starts {
            let (value, shape) = self.at(from);
            kept.insert(0, (from, point((from, value, shape))));
        }
        let last = to.saturating_sub(1);
        if let Some((tick, own)) = kept.last_mut().filter(|_| cut) {
            if own.shape == PointShape::Linear {
                let (value, shape) = self.at(last);
                if *tick == last || shape == PointShape::Hold {
                    own.shape = PointShape::Hold;
                } else {
                    kept.push((last, point((last, value, PointShape::Hold))));
                }
            }
        }
        kept.into_iter().map(|(_, own)| own).collect()
    }
}

fn point((tick, value, shape): Knot) -> EnvelopePoint {
    EnvelopePoint {
        beat: Beats::from_ticks(tick).to_f64(),
        value,
        shape,
    }
}

/// `stroke` を `before` に書いたもの。点の数は見ない。動きがなければ `None`。
fn drawn(before: &Line<'_>, length: u64, stroke: Stroke<'_>) -> Option<Vec<EnvelopePoint>> {
    let knots = heard(stroke);
    let start = knots.first()?.0;
    // 放したところで、前の線に戻る。触ってすぐ放しても、1 tick は書く。
    let end = stroke.end.ticks().max(knots.last()?.0 + 1);
    let from = start.max(end.saturating_sub(length));
    let knots = thinned(stroke.target, &clipped(stroke.target, &knots, from));
    let (first, last) = (from % length, end % length);
    // 折り返すところ。頭ちょうどから、まる 1 周なら、折り返しは終わりにある。
    let turn = (from / length + 1) * length;
    let before_turn = clipped_to(stroke.target, &knots, turn);
    let mut own: Vec<EnvelopePoint> = Vec::new();
    if end <= turn {
        own.extend(before.kept(0, first, true));
        own.extend(
            before_turn
                .into_iter()
                .map(|knot| point(within(knot, length))),
        );
        if end < turn {
            own.extend(before.kept(last, length, false));
        }
    } else {
        let after_turn = clipped(stroke.target, &knots, turn);
        own.extend(
            after_turn
                .into_iter()
                .map(|knot| point(within(knot, length))),
        );
        own.extend(before.kept(last, first, true));
        own.extend(
            before_turn
                .into_iter()
                .map(|knot| point(within(knot, length))),
        );
    }
    // 終わりより後ろの点は、鳴らないまま残す。そこへ線が引かれるのは、終わりに触らなかったときだけ。
    let hidden = before.points.iter().filter(|(tick, _)| *tick >= length);
    own.extend(hidden.map(|(_, own)| **own));
    Some(own)
}

const fn within((tick, value, shape): Knot, length: u64) -> Knot {
    (tick % length, value, shape)
}

/// 聞こえた線: 動きと、そのあいだの動き方。最後の値は、放すまでそのまま。
fn heard(stroke: Stroke<'_>) -> Vec<Knot> {
    let mut moves: Vec<(u64, ParamValue)> = Vec::with_capacity(stroke.moves.len());
    for (beat, value) in stroke.moves {
        moves.pop_if(|(tick, _)| *tick == beat.ticks());
        moves.push((beat.ticks(), *value));
    }
    let off = |value: ParamValue| match stroke.target {
        Automated::DeviceParam { param, .. } => param.is_off(value),
        Automated::TrackMix { .. } | Automated::SendLevel { .. } => false,
    };
    let lines = stroke.target.automation() == Automation::Linear;
    let nexts = moves.iter().skip(1).map(Some).chain([None]);
    let knots = moves.iter().zip(nexts).map(|((tick, value), next)| {
        let joined = next.is_some_and(|(after, to)| {
            lines && after - tick <= stroke.joined.ticks() && !off(*value) && !off(*to)
        });
        let shape = if joined {
            PointShape::Linear
        } else {
            PointShape::Hold
        };
        (*tick, *value, shape)
    });
    knots.collect()
}

/// `knots` の、`from` から先。`from` は、最初のものより前ではない。
fn clipped(target: Automated, knots: &[Knot], from: u64) -> Vec<Knot> {
    let after = knots.partition_point(|(tick, ..)| *tick <= from);
    let (gone, rest) = knots.split_at(after);
    let head = gone.last().map(|own| {
        let value = between(target, *own, rest.first().copied(), from);
        (from, value, own.2)
    });
    head.into_iter().chain(rest.iter().copied()).collect()
}

/// `knots` の、`to` の手前まで。
fn clipped_to(target: Automated, knots: &[Knot], to: u64) -> Vec<Knot> {
    let inside = knots.partition_point(|(tick, ..)| *tick < to);
    let (own, rest) = knots.split_at(inside);
    let mut own = own.to_vec();
    let (Some(last), Some(next)) = (own.last_mut(), rest.first()) else {
        return own;
    };
    if last.2 == PointShape::Linear {
        let end = to - 1;
        let value = between(target, *last, Some(*next), end);
        if last.0 == end {
            last.2 = PointShape::Hold;
        } else {
            own.push((end, value, PointShape::Hold));
        }
    }
    own
}

/// 線で書けば 1 刻みも違わないところを抜いたもの。残るのは、どれも、もとの動き。
fn thinned(target: Automated, knots: &[Knot]) -> Vec<Knot> {
    let scale = Scale::of(target);
    let place = |knot: &Knot| {
        let value = knot.1.number()?;
        Some((knot.0 as f64, scale?.share(value.into())))
    };
    let mut kept: Vec<Knot> = Vec::with_capacity(knots.len());
    // 最後に残した点から引ける線の傾きの範囲 (あいだのどの動きからも、1 刻みまで)。
    let mut open = (f64::NEG_INFINITY, f64::INFINITY);
    let mut skipped: Option<Knot> = None;
    for knot in knots {
        let slope = |from: &Knot, by: f64| {
            let ((at, value), (own, to)) = (place(from)?, place(knot)?);
            Some((to + by - value) / (own - at))
        };
        if let (Some(last), Some(own)) = (kept.last(), skipped) {
            let fits = slope(last, 0.0).is_some_and(|slope| (open.0..=open.1).contains(&slope));
            if !fits {
                kept.push(own);
                open = (f64::NEG_INFINITY, f64::INFINITY);
            }
            skipped = None;
        }
        let last = kept.last().filter(|own| own.2 == PointShape::Linear);
        let range = last.and_then(|last| Some((slope(last, -STEP)?, slope(last, STEP)?)));
        match (range, knot.2) {
            (Some((low, high)), PointShape::Linear) => {
                open = (open.0.max(low), open.1.min(high));
                skipped = Some(*knot);
            }
            _ => {
                // 同じ値のまま待っていたのなら、待ち始めたところだけでよい。
                let same =
                    |own: &Knot| own.2 == PointShape::Hold && *own == (own.0, knot.1, knot.2);
                if !kept.last().is_some_and(same) {
                    kept.push(*knot);
                }
                open = (f64::NEG_INFINITY, f64::INFINITY);
            }
        }
    }
    kept
}
