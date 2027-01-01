//! 手の動き ([`Stroke`]) を、エンベロープの点にする ([`merged`])。
//!
//! 受け取るのは、つまみに触ってから放すまでの動き。返すのは、そのあいだに聞こえたものを鳴らし直す点の並び。だれが、いつ、どの起動で
//! 触ったかは、呼ぶ側が決める (時計も、いまの状態も、ここにはない)。決まりは 2 つ:
//!
//! - **触っていないところは、どの tick でも、前と 1 ビットも違わない値で鳴る。** 点も、書いてあったまま残す。例外は 1 つ: 触ったところが、
//!   点と点を結ぶ線の途中か端を切ったとき、その線の残りの半分ずつ。切ったところに足す点の値は `f32` に丸めるしかないので、その線の
//!   2 つの端の大きいほうの、3 / 2^24 倍 (1 千万分の 2) までは違いうる。隣の線には及ばない。クリップを何周もしたら、触ったのは、
//!   最後に通った 1 周ぶん。
//! - **触ったところは、聞こえたとおり。** つまみは、次に動くまで同じ値なので、動きは段になる。ごく近い動き (呼ぶ側が `joined` と言う)
//!   のあいだだけは、線で書く。線の引けない値 ([`Automation::Hold`]) と、「オフ」の前後は、いつも段。どの点でも、値の違いは、
//!   多くても 1 刻み ([`STEP`])。
//!
//! 1 刻みも違わない動きは、溜めるときに捨てる。最後の 1 周の動きだけで点の上限を超えたら、そこから先は溜めない ([`Stroke::is_crowded`]): 何時間
//! 触っていても、持つ量も、1 つ足す仕事も、増えない。前の線と合わせて上限 ([`MAX_ENVELOPE_POINTS`]) を超えるなら、収まる、
//! いちばん長いところまでを書く ([`Written::Until`])。
//!
//! 曲の時間の線には、鳴らした順が曲の順とは限らない (ループで戻る) ので、動きのどこを曲のどこに置くか ([`Passage`]) を、呼ぶ側が決める
//! ([`along_the_song`])。決まりは同じ。

use crate::curve::Bend;
use crate::envelope::{Envelope, EnvelopePoint, PointShape, MAX_ENVELOPE_POINTS};
use crate::mixer::MixParam;
use crate::parameters::{Automation, ParamValue, Range, Scaling};
use crate::target::LineTarget;
use crate::time::{Beats, MIN_CLIP_LOOP};

/// 捨ててよい違い: つまみの端から端までの、これだけ。画面のつまみを、細かく動かす 1 刻み。
pub const STEP: f64 = 1.0 / 400.0;

/// [`merged`] の結果。
#[derive(Debug, Clone, PartialEq)]
pub enum Written {
    /// すべて書けた。
    Whole(Vec<EnvelopePoint>),
    /// 点が多すぎるので、ここまで。
    Until(Beats, Vec<EnvelopePoint>),
    /// 触っていない。
    Untouched,
    /// 前の線だけで、点がいっぱい。
    Full,
}

/// 時刻と、そこからの値と、次までの動き方。
type Knot = (u64, ParamValue, PointShape);

/// つまみの目盛り。
#[derive(Debug, Clone, Copy, PartialEq)]
struct Scale {
    min: f64,
    max: f64,
    log: bool,
}

impl Scale {
    /// `target` の目盛り。数でないもの (選択肢) は `None`。
    fn of(target: LineTarget) -> Option<Self> {
        let (min, max, scaling) = match target {
            LineTarget::DeviceParam { param, .. } => {
                let own = param.descriptor();
                let Range::Number { min, max, .. } = own.range else {
                    return None;
                };
                (min, max, own.scaling)
            }
            LineTarget::TrackMix { param } => {
                let own = param.descriptor();
                (own.min, own.max, own.scaling)
            }
            LineTarget::Macro { .. } => (0.0, 1.0, Scaling::Linear),
            LineTarget::SendLevel { .. } => {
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

    /// `from` から `to` へ `bend` だけ曲がった線の、`part` (0 から 1) のところ。
    #[expect(
        clippy::cast_possible_truncation,
        reason = "f32 の 2 つの値のあいだにあるので、あふれない"
    )]
    fn between(self, from: f64, to: f64, bend: Bend, part: f64) -> f32 {
        let part = bend.height(to > from, part);
        let value = if self.log {
            from * (to / from).powf(part)
        } else {
            from + (to - from) * part
        };
        value.clamp(from.min(to), from.max(to)) as f32
    }
}

/// 線の、`from` から `to` への途中の `tick` での値。
pub(crate) fn between(target: LineTarget, from: Knot, to: Option<Knot>, tick: u64) -> ParamValue {
    let line = || {
        let (scale, to) = (Scale::of(target)?, to?);
        let (a, b) = (from.1.number()?, to.1.number()?);
        let PointShape::Line(bend) = from.2 else {
            return None;
        };
        let part = part_of(from.0, to.0, tick).min(1.0);
        Some(scale.between(a.into(), b.into(), bend, part).into())
    };
    line().unwrap_or(from.1)
}

/// `tick` が、`from` から `to` までのどこか (0 から 1)。
pub(crate) fn part_of(from: u64, to: u64, tick: u64) -> f64 {
    tick.saturating_sub(from) as f64 / to.saturating_sub(from) as f64
}

/// 傾きの範囲の、まだ何も決めていないとき。
const ANY: (f64, f64) = (f64::NEG_INFINITY, f64::INFINITY);

/// 1 つのつまみに触ってからの動き。時刻は、クリップが鳴り始めてから進んだ長さ (ループを折り返しても戻らない)。
#[derive(Debug, Clone)]
pub struct Stroke {
    target: LineTarget,
    scale: Option<Scale>,
    /// 決まった動き。捨ててよいものは、もうない。
    knots: Vec<Knot>,
    /// 最後の `knots` から引ける線の傾きの範囲 (そのあとの、捨てたどの動きからも 1 刻みまで)。
    open: (f64, f64),
    /// 捨てられるかもしれない、最後の線の端。
    skipped: Option<Knot>,
    /// 最後の動き。次が来るまで、線か段かは決まらない。
    last: Option<(u64, ParamValue)>,
}

impl Stroke {
    #[must_use]
    pub fn new(target: LineTarget) -> Self {
        Self {
            target,
            scale: Scale::of(target),
            knots: Vec::new(),
            open: ANY,
            skipped: None,
            last: None,
        }
    }

    /// `at` に、`value` になった。`joined` は、前の動きから線で書いてよいほど近いか。前の動きより前のものは入れず、`false` を返す。
    /// 同じときの動きは、あとのものだけが残る。
    pub fn push(&mut self, at: Beats, value: ParamValue, joined: bool) -> bool {
        let at = at.ticks();
        match self.last {
            Some((last, _)) if at < last => return false,
            Some((last, _)) if at == last => {}
            Some((last, from)) => {
                let lines = self.target.automation() == Automation::Linear;
                let line = joined && lines && !self.is_off(from) && !self.is_off(value);
                let shape = if line {
                    PointShape::LINEAR
                } else {
                    PointShape::Hold
                };
                self.settle((last, from, shape));
            }
            None => {}
        }
        self.last = Some((at, value));
        true
    }

    /// 最後の、長さ `length` ぶんの動きだけで、もう点の上限を超えている: いま放しても、すべては書けない。
    #[must_use]
    pub fn is_crowded(&self, length: Beats) -> bool {
        let newest = self.last.map_or(0, |own| own.0);
        let from = newest.saturating_sub(length.max(MIN_CLIP_LOOP).ticks());
        self.knots.len() - self.knots.partition_point(|own| own.0 < from) > MAX_ENVELOPE_POINTS
    }

    /// 長さ `length` の 2 周より前の動きを、溜まったら捨てる。もう書かれない。
    pub fn forget(&mut self, length: Beats) {
        if self.knots.len() < 3 * MAX_ENVELOPE_POINTS {
            return;
        }
        let newest = self.last.map_or(0, |own| own.0);
        let from = newest.saturating_sub(2 * length.max(MIN_CLIP_LOOP).ticks());
        let gone = self.knots.partition_point(|own| own.0 <= from);
        // そこでの値は、その手前の動きで決まる。
        self.knots.drain(..gone.saturating_sub(1));
    }

    /// 最後の値。
    #[must_use]
    pub fn value(&self) -> Option<ParamValue> {
        self.last.map(|own| own.1)
    }

    /// `passage` のあいだに、動いたか。
    #[must_use]
    pub fn moves_in(&self, passage: &Passage) -> bool {
        let last = self.last.map(|own| own.0);
        let mut moves = self.knots.iter().map(|own| own.0).chain(last);
        moves.any(|at| (passage.from.ticks()..passage.to.ticks()).contains(&at))
    }

    /// `passages` で鳴らす動きだけを残す。1 つずつの前後は、そこでの値を決めるので残す。返すのは、残した動きが点の上限に収まるか。
    pub fn keep(&mut self, passages: &[Passage]) -> bool {
        let count = self.knots.len();
        let mut wanted = vec![false; count];
        for own in passages {
            let low = self
                .knots
                .partition_point(|knot| knot.0 <= own.from.ticks());
            let high = self.knots.partition_point(|knot| knot.0 < own.to.ticks());
            let around = low.saturating_sub(1)..(high + 1).min(count);
            if let Some(around) = wanted.get_mut(around) {
                around.fill(true);
            }
        }
        // 次の動きは、最後の点からの線で比べる。
        if let Some(last) = wanted.last_mut() {
            *last = true;
        }
        let mut wanted = wanted.into_iter();
        self.knots.retain(|_| wanted.next().unwrap_or(true));
        self.knots.len() <= MAX_ENVELOPE_POINTS
    }

    /// 持っている動きの数。
    #[must_use]
    pub fn len(&self) -> usize {
        self.knots.len() + usize::from(self.skipped.is_some()) + usize::from(self.last.is_some())
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.last.is_none()
    }

    fn is_off(&self, value: ParamValue) -> bool {
        match self.target {
            LineTarget::DeviceParam { param, .. } => param.is_off(value),
            LineTarget::TrackMix { .. }
            | LineTarget::SendLevel { .. }
            | LineTarget::Macro { .. } => false,
        }
    }

    /// つまみの端から端までの中の位置。目盛りのない値は `None`。
    fn place(&self, value: ParamValue) -> Option<f64> {
        let share = self.scale?.share(value.number()?.into());
        share.is_finite().then_some(share)
    }

    /// `from` から、`to` の `by` だけ上へ引いた線の傾き。
    fn slope(&self, from: Knot, to: Knot, by: f64) -> Option<f64> {
        let (value, end) = (self.place(from.1)?, self.place(to.1)?);
        Some((end + by - value) / (to.0 - from.0) as f64)
    }

    /// `knot` が、いまの線から 1 刻みも違わないなら捨て、違うなら残す。
    fn settle(&mut self, knot: Knot) {
        if let (Some(last), Some(own)) = (self.knots.last().copied(), self.skipped.take()) {
            let fits = self
                .slope(last, knot, 0.0)
                .is_some_and(|own| (self.open.0..=self.open.1).contains(&own));
            if !fits {
                self.knots.push(own);
                self.open = ANY;
            }
        }
        let last = self.knots.last().copied();
        let line = last
            .filter(|own| matches!((own.2, knot.2), (PointShape::Line(_), PointShape::Line(_))));
        let range = line.and_then(|last| {
            Some((
                self.slope(last, knot, -STEP)?,
                self.slope(last, knot, STEP)?,
            ))
        });
        if let Some((low, high)) = range {
            self.open = (self.open.0.max(low), self.open.1.min(high));
            self.skipped = Some(knot);
            return;
        }
        // 段のまま、1 刻みも動いていないなら、待ち始めたところだけでよい。比べるのは、いつも残した点なので、違いは足し重ならない。
        let stays = last.is_some_and(|own| {
            let near = || {
                let off = self.is_off(own.1) || self.is_off(knot.1);
                let lines = self.target.automation() == Automation::Linear;
                let (a, b) = (self.place(own.1)?, self.place(knot.1)?);
                Some(lines && !off && (a - b).abs() <= STEP)
            };
            matches!((own.2, knot.2), (PointShape::Hold, PointShape::Hold))
                && (own.1 == knot.1 || near().unwrap_or(false))
        });
        if !stays {
            self.knots.push(knot);
        }
        self.open = ANY;
    }

    /// いままでの動き。最後の値は、放すまでそのまま。
    fn drawn(&self) -> Vec<Knot> {
        let mut whole = self.clone();
        if let Some((at, value)) = whole.last {
            whole.settle((at, value, PointShape::Hold));
        }
        whole.knots
    }
}

/// 前の線。
struct Line<'a> {
    /// どの点も、書いてあったまま。
    points: Vec<(u64, &'a EnvelopePoint)>,
    /// 鳴る点: 1 tick より近い点は、あとのものだけ。長さの中に 1 つもなければ、空 (何も動かさない)。
    heard: Vec<Knot>,
    target: LineTarget,
    /// 線が何も動かさないところの値。
    stored: ParamValue,
}

impl<'a> Line<'a> {
    fn new(
        before: Option<&'a Envelope>,
        target: LineTarget,
        stored: ParamValue,
        length: u64,
    ) -> Self {
        let own = before.iter().flat_map(|own| own.points.iter());
        let points: Vec<(u64, &EnvelopePoint)> = own
            .filter_map(|point| Some((Beats::from_f64(point.beat).ok()?.ticks(), point)))
            .collect();
        let mut heard: Vec<Knot> = Vec::new();
        if points.first().is_some_and(|own| own.0 < length) {
            for (tick, point) in &points {
                heard.pop_if(|own| own.0 == *tick);
                heard.push((*tick, point.value, point.shape));
            }
        }
        Self {
            points,
            heard,
            target,
            stored,
        }
    }

    /// `tick` での値と、そこからの動き方 (線の途中なら、残りのぶんの曲がり)。
    fn at(&self, tick: u64) -> (ParamValue, PointShape) {
        let after = self.heard.partition_point(|own| own.0 <= tick);
        let next = self.heard.get(after).copied();
        let from = after.checked_sub(1).and_then(|own| self.heard.get(own));
        match (from, next) {
            (Some(from), Some(next)) => {
                let (_, rest) = from.2.split(part_of(from.0, next.0, tick));
                (between(self.target, *from, Some(next), tick), rest)
            }
            (Some(from), None) => (from.1, PointShape::Hold),
            // 最初の点より前は、最初の点の値。
            (None, next) => (next.map_or(self.stored, |own| own.1), PointShape::Hold),
        }
    }

    /// `from` から `to` の手前までを、そのまま鳴らす点。`cut` なら、あとに別の点が続く: 何が続いても、ここの値は変わらない。
    fn kept(&self, from: u64, to: u64, cut: bool) -> Piece<'_> {
        if self.heard.is_empty() {
            return Piece {
                head: Some((from, self.stored, PointShape::Hold)),
                ..Piece::default()
            };
        }
        let low = self.points.partition_point(|own| own.0 < from);
        let high = self.points.partition_point(|own| own.0 < to);
        let inside = self.points.get(low..high).unwrap_or_default();
        // 頭では、あとの点の値が、そのまま前へ延びている。
        let starts = inside.first().is_some_and(|own| own.0 == from || from == 0);
        let head = (!starts).then(|| {
            let (value, shape) = self.at(from);
            (from, value, shape)
        });
        let last = inside.last().map(|own| (own.0, own.1.value, own.1.shape));
        let (value, shape) = self.at(to - 1);
        let next = (to - 1, value, shape);
        let until = self.heard.partition_point(|own| own.0 < to);
        let until = self.heard.get(until).map_or(to, |own| own.0);
        Piece {
            head,
            points: inside,
            end: last
                .or(head)
                .filter(|_| cut)
                .and_then(|own| ending(own, next, until)),
            ..Piece::default()
        }
    }
}

/// `until` への線の途中 `own` で切って、`next` (切る手前の tick) から先を別のものにするとき、そこまでの値を変えない終わり方。段なら、何も要らない。
fn ending(own: Knot, next: Knot, until: u64) -> Option<Ending> {
    matches!(own.2, PointShape::Line(_)).then(|| {
        // 最後の点だけか、線になっていなかった (同じ値か、あとの点に覆われている)。
        if own.0 == next.0 || matches!(next.2, PointShape::Hold) || own.1 == next.1 {
            Ending::Held
        } else {
            let (shape, _) = own.2.split(part_of(own.0, until, next.0));
            Ending::At {
                shape,
                end: (next.0, next.1, PointShape::Hold),
            }
        }
    })
}

/// 切ったところの手前の、終わり方。
#[derive(Debug, Clone, Copy)]
enum Ending {
    /// 最後の点を、段にする。
    Held,
    /// 線を、点 `end` で終える。最後の点は、そこまでのぶんの `shape` で動く。
    At { shape: PointShape, end: Knot },
}

/// できあがる線の、1 続きのところ。作る前に、点の数が分かる。
#[derive(Debug, Default)]
struct Piece<'a> {
    head: Option<Knot>,
    /// 前の線の点か、手の動き (`lap` だけ手前にずらす) の、どちらか。
    points: &'a [(u64, &'a EnvelopePoint)],
    knots: &'a [Knot],
    lap: u64,
    end: Option<Ending>,
}

impl Piece<'_> {
    fn len(&self) -> usize {
        let end = matches!(self.end, Some(Ending::At { .. }));
        usize::from(self.head.is_some()) + self.points.len() + self.knots.len() + usize::from(end)
    }

    fn write(&self, own: &mut Vec<EnvelopePoint>) {
        let moved = |(tick, value, shape): Knot| point((tick - self.lap, value, shape));
        own.extend(self.head.map(moved));
        own.extend(self.points.iter().map(|(_, own)| **own));
        own.extend(self.knots.iter().copied().map(moved));
        match self.end {
            Some(Ending::Held) => {
                if let Some(last) = own.last_mut() {
                    last.shape = PointShape::Hold;
                }
            }
            Some(Ending::At { shape, end }) => {
                if let Some(last) = own.last_mut() {
                    last.shape = shape;
                }
                own.push(moved(end));
            }
            None => {}
        }
    }
}

fn point((tick, value, shape): Knot) -> EnvelopePoint {
    EnvelopePoint {
        beat: Beats::from_ticks(tick).to_f64(),
        value,
        shape,
    }
}

/// `stroke` を、`end` に放したものとして、長さ `length` のクリップの、前の線 `before` に書いたもの。`stored` は、線が何も動かさない
/// ところの値 (触る前の、つまみの値)。
#[must_use]
pub fn merged(
    before: Option<&Envelope>,
    stored: ParamValue,
    length: Beats,
    stroke: &Stroke,
    end: Beats,
) -> Written {
    let length = length.max(MIN_CLIP_LOOP).ticks();
    let knots = stroke.drawn();
    let line = Line::new(before, stroke.target, stored, length);
    let Some(whole) = Passed::new(&knots, length, end.ticks()) else {
        return Written::Untouched;
    };
    let fits = |own: &Passed| own.len(&line, &knots) <= MAX_ENVELOPE_POINTS;
    if fits(&whole) {
        return Written::Whole(whole.over(&line, &knots));
    }
    // うしろから順に、どの動きの手前までなら収まるか。通るほど、前の点が消えることも、増えることもあるので、1 つずつ見る。
    let ends = knots.iter().rev().map(|own| own.0);
    let ends = ends.filter(|own| *own < end.ticks());
    let mut parts = ends.filter_map(|end| Passed::new(&knots, length, end));
    parts.find(fits).map_or(Written::Full, |own| {
        Written::Until(Beats::from_ticks(own.end), own.over(&line, &knots))
    })
}

/// 動きの `[from, to)` を、曲の `at` から先に置く。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Passage {
    pub from: Beats,
    pub to: Beats,
    pub at: Beats,
}

/// `stroke` の `passages` を、曲の時間の線 `before` に置いたもの。`passages` は曲の順で、重ならず、動きの時刻は、置く拍より前にならない。
///
/// 前の線があれば、`passages` の外は、前の線のまま。なければ、`around` の値: 触る前のつまみの値と、最後の値 (うしろのあいたところ)。
/// 点が多すぎれば、鳴らした順に、入るところまで ([`Written::Until`])。そこから先と、`end` から先の動きは書かず、前の線か、最後の値。
#[must_use]
pub fn along_the_song(
    before: Option<&Envelope>,
    around: (ParamValue, ParamValue),
    stroke: &Stroke,
    passages: &[Passage],
    end: Beats,
) -> Written {
    let knots = stroke.drawn();
    let Some(first) = knots.first() else {
        return Written::Untouched;
    };
    if passages.iter().all(|own| own.from >= own.to) {
        return Written::Untouched;
    }
    let line = Line::new(before, stroke.target, around.0, u64::MAX);
    let own = Along {
        line,
        after: before.is_none().then_some(around.1),
        knots: &knots,
        passages,
    };
    let whole = own.points(end.ticks());
    if whole.len() <= MAX_ENVELOPE_POINTS {
        return Written::Whole(whole);
    }
    let fits = |end: u64| own.points(end).len() <= MAX_ENVELOPE_POINTS;
    if !fits(first.0) {
        return Written::Full;
    }
    // 長く書くほど点は増える (切り口の 2 つぶんは前後する)。`low` までは、いつも入る。
    let (mut low, mut high) = (0, knots.len());
    while high - low > 1 {
        let middle = low.midpoint(high);
        if knots.get(middle).is_some_and(|own| fits(own.0)) {
            low = middle;
        } else {
            high = middle;
        }
    }
    let end = knots.get(low).filter(|_| low > 0);
    end.map_or(Written::Full, |end| {
        Written::Until(Beats::from_ticks(end.0), own.points(end.0))
    })
}

/// [`Passage`] を tick で。
#[derive(Debug, Clone, Copy)]
struct Song {
    from: u64,
    to: u64,
    at: u64,
}

impl Song {
    const fn of(own: &Passage) -> Self {
        Self {
            from: own.from.ticks(),
            to: own.to.ticks(),
            at: own.at.ticks(),
        }
    }
}

struct Along<'a> {
    line: Line<'a>,
    /// 前の線がないとき、うしろのあいたところの値。
    after: Option<ParamValue>,
    knots: &'a [Knot],
    passages: &'a [Passage],
}

impl Along<'_> {
    /// 動きの時刻 `end` の手前までを置いた線。
    fn points(&self, end: u64) -> Vec<EnvelopePoint> {
        let mut own = Vec::new();
        let mut done = 0;
        for passage in self.passages.iter().map(Song::of) {
            let Song { from, to, at } = passage;
            if from >= to {
                continue;
            }
            if done < at {
                add(self.line.kept(done, at, true), &mut own);
            }
            let lap = from.saturating_sub(at);
            let cut = to.min(end).max(from);
            if from < cut {
                add(
                    heard(self.line.target, self.knots, lap, (from, cut)),
                    &mut own,
                );
            }
            done = to - lap;
            if cut < to {
                add(self.rest(cut - lap, done, true), &mut own);
            }
        }
        add(self.rest(done, u64::MAX, false), &mut own);
        own
    }

    /// 動きより後ろの、`from` から `to` の手前まで。
    fn rest(&self, from: u64, to: u64, cut: bool) -> Piece<'_> {
        self.after.map_or_else(
            || self.line.kept(from, to, cut),
            |value| Piece {
                head: Some((from, value, PointShape::Hold)),
                ..Piece::default()
            },
        )
    }
}

/// `piece` を足す。頭に足す点が、いまの値のままなら、要らない。
fn add(mut piece: Piece<'_>, own: &mut Vec<EnvelopePoint>) {
    let stays = own.last().zip(piece.head).is_some_and(|(last, head)| {
        matches!((last.shape, head.2), (PointShape::Hold, PointShape::Hold)) && last.value == head.1
    });
    if stays {
        piece.head = None;
    }
    piece.write(own);
}

/// 最後に通った 1 周のうち、触っていたところ。
#[derive(Debug, Clone, Copy)]
struct Passed {
    from: u64,
    end: u64,
    length: u64,
}

impl Passed {
    /// 触っていないなら `None`。
    fn new(knots: &[Knot], length: u64, end: u64) -> Option<Self> {
        let start = knots.first()?.0;
        (start < end).then(|| Self {
            from: start.max(end.saturating_sub(length)),
            end,
            length,
        })
    }

    /// クリップの中の、触っていたところと、触っていないところを、頭から順に: (始まり、終わり、触っていたなら、その周の頭)。
    fn pieces(self) -> [(u64, u64, Option<u64>); 3] {
        let Self { from, end, length } = self;
        let lap = |tick: u64| tick / length * length;
        // 終わりは、触っていた最後の tick の周で数える: ちょうど折り返しで放したなら、クリップの終わり。
        let (first, last) = (from - lap(from), end - lap(end - 1));
        if lap(from) == lap(end - 1) {
            let own = Some(lap(from));
            [(0, first, None), (first, last, own), (last, length, None)]
        } else {
            let (old, new) = (Some(lap(from)), Some(lap(end - 1)));
            [(0, last, new), (last, first, None), (first, length, old)]
        }
    }

    /// `line` の、触っていたところを `knots` に替えたもの。
    fn parts<'a>(self, line: &'a Line<'_>, knots: &'a [Knot]) -> [Piece<'a>; 4] {
        let [a, b, c] = self.pieces().map(|(from, to, lap)| match lap {
            _ if from >= to => Piece::default(),
            None => line.kept(from, to, to < self.length),
            Some(lap) => heard(line.target, knots, lap, (lap + from, lap + to)),
        });
        // 終わりより後ろの点は、鳴らないまま残す。そこへ線が引かれるのは、終わりに触らなかったときだけ。
        let hidden = line.points.partition_point(|own| own.0 < self.length);
        let hidden = Piece {
            points: line.points.get(hidden..).unwrap_or_default(),
            ..Piece::default()
        };
        [a, b, c, hidden]
    }

    fn len(self, line: &Line<'_>, knots: &[Knot]) -> usize {
        self.parts(line, knots).iter().map(Piece::len).sum()
    }

    fn over(self, line: &Line<'_>, knots: &[Knot]) -> Vec<EnvelopePoint> {
        let mut own = Vec::new();
        for part in self.parts(line, knots) {
            part.write(&mut own);
        }
        own
    }
}

/// `knots` の、`from` から `to` の手前まで。`lap` は、その周の頭。
fn heard(target: LineTarget, knots: &[Knot], lap: u64, (from, to): (u64, u64)) -> Piece<'_> {
    let low = knots.partition_point(|own| own.0 <= from);
    let high = knots.partition_point(|own| own.0 < to).max(low);
    let next = knots.get(high).copied();
    // `from` での値は、その手前の動きで決まる。
    let head = low.checked_sub(1).and_then(|own| knots.get(own));
    let head = head.map(|own| {
        let value = between(target, *own, knots.get(low).copied(), from);
        (from, value, own.2)
    });
    let inside = knots.get(low..high).unwrap_or_default();
    let last = inside.last().copied().or(head);
    let end = last.zip(next).and_then(|(own, next)| {
        let value = between(target, own, Some(next), to - 1);
        ending(own, (to - 1, value, PointShape::LINEAR), next.0)
    });
    Piece {
        head,
        knots: inside,
        lap,
        end,
        ..Piece::default()
    }
}
