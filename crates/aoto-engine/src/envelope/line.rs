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
//! 値の飛ぶところも、テンポで変わる (急な線は、頭で飛ぶ)。だから、数えておけない。代わりに、線ごとに、飛ばないと
//! 分かっている速さの範囲を計画に置き、飛ぶかもしれない線だけを、木で探して見る ([`Leaps`])。1 フレームで何千の点を越えても、手間は点の数の
//! 対数で決まる。

use aoto_core::{
    Automated, Beats, Bpm, OpenLine, ParamValue, PointShape, SampleRate, MAX_BPM, MIN_BPM,
};

use super::bent::Bent;
use super::Scale;
use crate::course::ticks_at;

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

    /// 1 フレームに `speed` tick 進むテンポで、頭 (`head`) か、途中の境 (`inside`) で、値が飛ぶか。
    fn leaps(&self, scale: Option<&Scale>, speed: f64, (head, inside): (bool, bool)) -> bool {
        let [first, second] = self.parts(scale, speed);
        let Some(first) = first else {
            return false;
        };
        (head && !meets(scale, self.before, first.value))
            || (inside
                && second.is_some_and(|second| {
                    !meets(scale, first.at(second.from), second.at(second.from))
                }))
    }

    /// 値が飛ばないと分かっている速さ。飛びは、速いほど大きい。頭が前の線とつながっていれば、ある速さから飛び始める。つながっていなければ、どの
    /// 速さでも飛ぶか、ある速さから、急な線の行き先が前の線につながる。だから、境は多くても 1 つ。
    #[expect(
        clippy::cast_possible_truncation,
        reason = "f32 に丸めるぶんは、MARGIN で足りる"
    )]
    fn calm(&self, scale: Option<&Scale>, (slowest, fastest): (f64, f64)) -> Calm {
        let leaps = |speed| self.leaps(scale, speed, (true, true));
        let ends = (leaps(slowest), leaps(fastest));
        if ends.0 == ends.1 {
            return if ends.0 { Calm::NEVER } else { Calm::ALWAYS };
        }
        let (mut low, mut high) = (slowest, fastest);
        while high > low * (1.0 + MARGIN / 4.0) {
            let middle = low.midpoint(high);
            if leaps(middle) == ends.0 {
                low = middle;
            } else {
                high = middle;
            }
        }
        if ends.0 {
            Calm {
                above: (high * (1.0 + MARGIN)) as f32,
                ..Calm::ALWAYS
            }
        } else {
            Calm {
                until: (low * (1.0 - MARGIN)) as f32,
                ..Calm::ALWAYS
            }
        }
    }
}

/// 速さの境を、どれだけ内側に取るか (割合)。境のすぐそばでは、線そのものを見る。
const MARGIN: f64 = 1e-6;

/// 値が飛ばないと分かっている速さ: `above` より上、`until` まで。
#[derive(Debug, Clone, Copy, PartialEq)]
struct Calm {
    above: f32,
    until: f32,
}

impl Calm {
    const ALWAYS: Self = Self {
        above: 0.0,
        until: f32::INFINITY,
    };
    const NEVER: Self = Self {
        above: f32::INFINITY,
        until: 0.0,
    };

    fn holds(self, speed: f64) -> bool {
        speed > f64::from(self.above) && speed <= f64::from(self.until)
    }

    /// どちらの線も飛ばない速さ。
    const fn and(self, other: Self) -> Self {
        Self {
            above: self.above.max(other.above),
            until: self.until.min(other.until),
        }
    }
}

/// 値の飛ぶかもしれない線を探す木。`n` 番めの節の下は、`2n` と `2n + 1`。根は 1。葉は、線の順。
#[derive(Debug, PartialEq)]
struct Leaps {
    nodes: Box<[Calm]>,
}

impl Leaps {
    fn new(lines: impl ExactSizeIterator<Item = Calm>) -> Self {
        let leaves = lines.len().next_power_of_two();
        let mut nodes = vec![Calm::ALWAYS; leaves];
        nodes.extend(lines);
        nodes.resize(2 * leaves, Calm::ALWAYS);
        for at in (1..leaves).rev() {
            let under = nodes.get(2 * at).zip(nodes.get(2 * at + 1));
            let both = under.map(|(one, other)| one.and(*other));
            if let Some((own, both)) = nodes.get_mut(at).zip(both) {
                *own = both;
            }
        }
        Self {
            nodes: nodes.into_boxed_slice(),
        }
    }

    fn is_calm(&self, node: usize, speed: f64) -> bool {
        self.nodes.get(node).is_none_or(|own| own.holds(speed))
    }

    /// `line` 番めか、それより後ろの、飛ぶかもしれない、はじめの線。
    fn next(&self, line: usize, speed: f64) -> Option<usize> {
        let leaves = self.nodes.len() / 2;
        let mut at = leaves + line;
        while at < self.nodes.len() && self.is_calm(at, speed) {
            // 右の端まで上り、その隣へ。
            at >>= at.trailing_ones();
            if at == 0 {
                return None;
            }
            at += 1;
        }
        while at < leaves {
            at *= 2;
            at += usize::from(self.is_calm(at, speed));
        }
        (at < self.nodes.len()).then(|| at - leaves)
    }
}

/// エンベロープ 1 つの線。
#[derive(Debug, PartialEq)]
pub(super) struct Lane {
    pub(super) target: Automated,
    scale: Option<Scale>,
    lines: Box<[Line]>,
    leaps: Leaps,
    /// クリップの長さ。曲の線では `u64::MAX`。
    length: u64,
}

impl Lane {
    /// 長さ `length` tick のクリップの線。確保する (制御側で呼ぶ)。
    pub(super) fn new(envelope: &OpenLine, length: u64, rate: SampleRate) -> Self {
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
        let speeds = [MIN_BPM, MAX_BPM].map(|bpm| ticks_at(Bpm::clamped(bpm), rate));
        let calm = lines.iter();
        let calm = calm.map(|own| own.calm(scale.as_ref(), speeds.into()));
        Self {
            target,
            scale,
            leaps: Leaps::new(calm),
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
        let mut after = from.0 + 1;
        while let Some(line) = self.leaps.next(after, speed).filter(|line| *line < to.0) {
            if self.leaps_in(line, speed, true, true) {
                return true;
            }
            after = line + 1;
        }
        self.leaps_in(to.0, speed, true, to.1 > 0)
    }

    /// `line` 番めの線の、頭 (`head`) か、途中の境 (`inside`) で、値が飛ぶか。
    fn leaps_in(&self, line: usize, speed: f64, head: bool, inside: bool) -> bool {
        let leaves = self.leaps.nodes.len() / 2;
        !self.leaps.is_calm(leaves + line, speed)
            && self
                .lines
                .get(line)
                .is_some_and(|own| own.leaps(self.scale.as_ref(), speed, (head, inside)))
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

#[cfg(test)]
mod tests {
    use aoto_core::{value_on, Bend, EnvelopePoint, MixParam, ParamId, TICKS_PER_BEAT};
    use proptest::prelude::*;

    use super::*;

    const RATE: u32 = 48_000;

    /// 点: 前の点からの tick、値の動き、曲がり (なければ段)。1 フレームより短いものも、つなぎの前後の長さのものも、ほとんど動かないものも。
    fn point() -> impl Strategy<Value = (u64, f32, Option<f64>)> {
        let gap = prop_oneof![3 => 1u64..400, 2 => 1u64..200_000];
        let value = prop_oneof![
            2 => (0u8..3).prop_map(|own| f32::from(own) / 2.0),
            2 => -1.0f32..1.0,
            2 => 0.0f32..1e-5,
            1 => Just(0.0f32),
        ];
        let bend =
            prop_oneof![3 => (-1.0..=1.0f64).prop_map(Some), 2 => Just(Some(0.0)), 1 => Just(None)];
        (gap, value, bend)
    }

    proptest! {
        #![proptest_config(aoto_cases::usual(256))]

        /// 木で探しても、線を 1 つずつ見ても、飛ぶところは同じ。境のすぐそばの速さでも。
        #[test]
        fn the_tree_finds_the_leaps_that_every_line_says(
            points in prop::collection::vec(point(), 1..40),
            volume in any::<bool>(),
            spans in prop::collection::vec((0usize..41, 0usize..41, 0usize..2, 0usize..2), 1..12),
            tempos in prop::collection::vec(MIN_BPM..=MAX_BPM, 1..6),
            (near, off) in (0usize..40, -3e-6..3e-6f64),
        ) {
            let param = if volume { MixParam::VolumeDb } else { MixParam::Pan };
            let mut at = 0;
            let points = points.iter().map(|(gap, value, bend)| {
                at += gap;
                EnvelopePoint {
                    beat: at as f64 / TICKS_PER_BEAT as f64,
                    value: if volume { value * 30.0 - 30.0 } else { *value }.into(),
                    shape: bend.map_or(PointShape::Hold, |own| {
                        PointShape::Line(Bend::new(own).expect("a bend"))
                    }),
                }
            });
            let envelope = OpenLine {
                target: Automated::TrackMix { param },
                points: points.collect::<Vec<_>>().into(),
                r#macro: None,
            };
            let rate = SampleRate::new(RATE).expect("rate");
            let lane = Lane::new(&envelope, u64::MAX, rate);
            let scale = lane.scale.as_ref();
            let edge = [MIN_BPM, MAX_BPM].map(|bpm| ticks_at(Bpm::clamped(bpm), rate));
            let mut speeds: Vec<f64> = tempos
                .iter()
                .map(|bpm| ticks_at(Bpm::clamped(*bpm), rate))
                .collect();
            speeds.extend(edge);
            // 線のどれかの、境のすぐそば。
            let calm = lane.lines[near % lane.lines.len()].calm(scale, edge.into());
            let close = [calm.above, calm.until].map(|own| f64::from(own) * (1.0 + off));
            speeds.extend(close.iter().filter(|own| (edge[0]..=edge[1]).contains(own)));
            let near = near % lane.lines.len();
            let alone = (near.saturating_sub(1), near, 1, 1);
            let asked = speeds.iter().flat_map(|speed| spans.iter().map(|span| (*speed, *span)));
            // その線だけを越えるところは、境のそばと、速さの端から端まで: 境が 2 つあれば、飛ばないはずの範囲の中で飛ぶ。
            let sweep = (0..=64).map(|step| edge[0] * (edge[1] / edge[0]).powf(f64::from(step) / 64.0));
            let swept = speeds.iter().copied().chain(sweep).map(|speed| (speed, alone));
            for (speed, (from, to, first, second)) in asked.chain(swept) {
                    let places = [(from, first), (to, second)];
                    let places = places.map(|(line, part)| {
                        let line = line % lane.lines.len();
                        let [_, second] = lane.parts(line, speed);
                        (line, part.min(usize::from(second.is_some())))
                    });
                    let (from, to) = (places[0].min(places[1]), places[0].max(places[1]));
                    // 越えるのは、`from` より後ろの、`to` までの、どの区間の頭も。
                    let want = lane.lines.iter().enumerate().any(|(line, own)| {
                        let passed = |place: Place| from < place && place <= to;
                        own.leaps(scale, speed, (passed((line, 0)), passed((line, 1))))
                    });
                    prop_assert_eq!(lane.leaps(from, to, speed), want, "{:?} {:?} {}", from, to, speed);
            }
        }

        /// 文書の側で数えた線の値 (`aoto_core::value_on`) は、エンジンが鳴らす値と同じ。線に急なところがあれば、エンジンはつなぎの長さだけ
        /// 動かすので、そのあいだに線が通る値のどれか。
        #[test]
        fn the_value_the_document_counts_is_the_one_that_is_played(
            drawn in prop::collection::vec(point(), 1..12),
            kind in 0usize..3,
            asked in prop::collection::vec((0usize..14, 0.0..=1.0f64), 1..40),
            bpm in MIN_BPM..=MAX_BPM,
        ) {
            let volume = Automated::TrackMix { param: MixParam::VolumeDb };
            let pan = Automated::TrackMix { param: MixParam::Pan };
            let device = serde_json::from_str("7").expect("a device");
            let cutoff = Automated::DeviceParam { device, param: ParamId::CutoffHz };
            let target = [volume, pan, cutoff][kind];
            let rate = SampleRate::new(RATE).expect("rate");
            let scale = Scale::of(target, rate).expect("a scale");
            let place = |value: f64| scale.log.map_or_else(
                || (value - scale.min) / (scale.max - scale.min),
                |log| (value / scale.min).ln() / log,
            );
            let mut at = 0;
            let points = drawn.iter().enumerate().map(|(nth, (gap, value, bend))| {
                // ときどき、前の点から 1 tick より近い点。
                at += if gap % 4 == 0 { 0 } else { *gap };
                let share = f64::midpoint(f64::from(*value), 1.0);
                let value = scale.log.map_or_else(
                    || scale.min + (scale.max - scale.min) * share,
                    |log| scale.min * (log * share).exp(),
                );
                EnvelopePoint {
                    beat: at as f64 / TICKS_PER_BEAT as f64 + nth as f64 * 1e-9,
                    value: ParamValue::Number((value as f32).clamp(scale.min as f32, scale.max as f32)),
                    shape: bend.map_or(PointShape::Hold, |own| {
                        PointShape::Line(Bend::new(own).expect("a bend"))
                    }),
                }
            });
            let points: Vec<EnvelopePoint> = points.collect();
            let ticks: Vec<u64> = points
                .iter()
                .map(|own| Beats::from_f64(own.beat).expect("a beat").ticks())
                .collect();
            let count = |tick: u64| {
                let value = value_on(target.into(), &points, Beats::from_ticks(tick));
                place(f64::from(value.and_then(ParamValue::number).expect("a number")))
            };
            let line = OpenLine { target, points: points.clone().into(), r#macro: None };
            let lane = Lane::new(&line, u64::MAX, rate);
            let played = |tick: u64, speed: f64| {
                let [first, second] = lane.parts(lane.seek(0, tick), speed);
                let own = second.filter(|own| own.from <= tick).or(first).expect("a part");
                place(f64::from(own.at(tick).number().expect("a number")))
            };
            let speed = ticks_at(Bpm::clamped(bpm), rate);
            let wide = (f64::from(scale.ramp) * speed).ceil() as u64 + 1;
            for (near, share) in asked {
                // 点の上、点のすぐ前、点のあいだ、はじめの点より前、終わりの点よりうしろ。
                let from = near.checked_sub(1).map_or(0, |own| ticks[own.min(ticks.len() - 1)]);
                let to = ticks.iter().copied().find(|own| *own > from).unwrap_or(from + 1_000);
                let inside = from + ((to - from) as f64 * share) as u64;
                for tick in [from, to - 1, inside] {
                    // 止まりそうに遅ければ、急な線はない。
                    let (want, found) = (count(tick), played(tick, 1e-9));
                    prop_assert!((want - found).abs() < 1e-5, "{target:?} {tick}: {want} {found}");
                    let (low, high) = (tick.saturating_sub(wide), tick + wide);
                    let passed = ticks.iter().filter(|own| (low..=high).contains(*own));
                    let passed = passed.flat_map(|own| [own.saturating_sub(1).max(low), *own]);
                    let all: Vec<f64> = passed.chain([low, high]).map(count).collect();
                    let least = all.iter().copied().fold(f64::INFINITY, f64::min);
                    let most = all.iter().copied().fold(f64::NEG_INFINITY, f64::max);
                    let found = played(tick, speed);
                    prop_assert!(
                        (least - 1e-5..=most + 1e-5).contains(&found),
                        "{target:?} {tick} {bpm}: {least} {most} {found}"
                    );
                }
            }
        }
    }
}
