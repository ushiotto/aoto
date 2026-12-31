//! クリップと曲の時間のエンベロープ (オートメーション) を鳴らす: 計画の中の線と、それを読む時計。
//!
//! # 計画には線、エンジンには時計
//!
//! 制御側は、トラックのクリップごとの線 ([`TrackLanes`]) を作って計画に入れる。音声スレッドは読むだけ。線は区間 ([`Segment`]) の
//! 並びで、値を読むのは、いまの区間を覚えている [`Cursor`] : 点がいくつあっても、1 フレームの仕事は変わらない。区間を出たら次を見て、
//! それでもなければ二分探索で引き直す (点の数の log2 回)。
//!
//! # クリップの線と、曲の線
//!
//! 同じ先に両方あれば、クリップの線が動かす ([`Cursor::read_line`])。曲の線 ([`aoto_core::Track::lines`]) は、トラックが曲を鳴らしている
//! あいだ (配置のないところでも、曲が止まっていても) 動かし、起動したクリップを鳴らすか、トラックを止めているあいだは、ないのと同じ。
//! 止まっていれば、止まっている拍の値のまま: 余韻が、つまみの値へ跳ばない。形も読み方も、周のないクリップの線と同じ。
//!
//! # 時計は、遅れて読む
//!
//! トラックの [`Score`] は、フレームごとに「どのクリップの、どこか」を書き、しばらく覚えておく。値を使うところは、**そこまでに音が
//! 遅れたフレーム数だけ前** を読む: 遅れのあるデバイスのあとのパラメータも、遅らせてそろえたあとのフェーダーも、書いた拍の音に効く。
//! まっさらから始めたところ (鳴り始め) では、まだ音が届いていないので、鳴り始めの値で待つ。
//!
//! # つなぎは 1 つ
//!
//! 線の上では、値はそのまま動く (上からなまらせない)。値が飛ぶところ (hold の段、起動、停止、頭出し、つまみの値へ戻る、計画の中身が
//! 替わった) だけ、つまみを動かしたときと同じ時間をかけてつなぐ ([`crate::chain::Smoothed::chase`])。飛んだかどうかは、飛ぶところを
//! いくつ越えたか ([`Segment::breaks`]) で分かる。つなぎの時間で端から端まで動くより急な線は、線の頭での飛びとして扱う
//! ([`is_steep`])。曲がった線は、急なところだけ ([`bent`])。

mod bent;
mod run;

use std::sync::Arc;

use aoto_core::{
    Automated, Automation, Beats, Clip, ClipId, ClipOrigin, Envelope, Host, LineHome, Master,
    MixParam, Override, ParamId, ParamValue, PointShape, Range, SampleFrame, SampleRate, Scaling,
    Smoothing, Track, TrackId,
};

use crate::lfo::{Instant, SongClock, TrackMods};
use crate::names::Names;
use crate::timeline::Timeline;

use bent::{Bent, Piece};
pub(crate) use run::{coast, glide, Course, Page, Trail, RUN, SHORTEST};

/// 目盛り: つまみの端から端までと、対数か。
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Scale {
    min: f64,
    max: f64,
    /// 対数の目盛りなら、端から端までの比の対数。直線の目盛りでは、比に意味がない (パンや dB は端の符号が違い、対数は NaN になって、
    /// 同じ計画どうしが等しくなくなる)。
    log: Option<f64>,
    ramp: u32,
}

impl Scale {
    /// `target` の目盛り。数でないもの (選択肢) は `None`。
    pub(crate) fn of(target: Automated, rate: SampleRate) -> Option<Self> {
        let (min, max, scaling, ramp) = match target {
            Automated::DeviceParam { param, .. } => {
                let own = param.descriptor();
                let Range::Number { min, max, .. } = own.range else {
                    return None;
                };
                let ramp = driven_ramp(param, rate).unwrap_or(0);
                (min, max, own.scaling, ramp)
            }
            Automated::TrackMix { param } => {
                let own = param.descriptor();
                let ramp = ramp_of(own.smoothing, rate);
                (own.min, own.max, own.scaling, ramp)
            }
            Automated::SendLevel { .. } => {
                let own = MixParam::VolumeDb.descriptor();
                let ramp = ramp_of(own.smoothing, rate);
                (own.min, own.max, own.scaling, ramp)
            }
        };
        let log = scaling == Scaling::Logarithmic && min > 0.0;
        Some(Self {
            min: min.into(),
            max: max.into(),
            log: log.then(|| (f64::from(max) / f64::from(min)).ln()),
            ramp,
        })
    }

    /// `base` から、目盛り全体の `share` (負なら下へ) だけ動いて、範囲に収めたところ。範囲の外 (オフ) からは、動かない。
    #[expect(
        clippy::cast_possible_truncation,
        reason = "f32 の 2 つの値のあいだに収めてあるので、あふれない"
    )]
    pub(crate) fn shift(&self, base: f32, share: f64) -> f32 {
        let from = f64::from(base);
        if share == 0.0 || !(self.min..=self.max).contains(&from) {
            return base;
        }
        let to = if let Some(span) = self.log {
            from * (share * span).exp()
        } else {
            from + share * (self.max - self.min)
        };
        to.clamp(self.min, self.max) as f32
    }

    /// つなぐ速さ。
    fn pace(&self) -> Pace {
        let frames = f64::from(self.ramp.max(1));
        let span = (self.max - self.min) / frames;
        Pace {
            ramp: self.ramp,
            span,
            ratio: self.log.map(|span| (span / frames).exp()),
        }
    }

    /// `from` から `to` への線を、`part` (0 から 1) まで進んだところ。
    #[expect(
        clippy::cast_possible_truncation,
        reason = "f32 の 2 つの値のあいだにあるので、あふれない"
    )]
    fn between(&self, from: f64, to: f64, part: f64) -> f32 {
        let value = if part >= 1.0 {
            to
        } else if self.log.is_some() {
            from * (to / from).powf(part)
        } else {
            from + (to - from) * part
        };
        value as f32
    }

    /// `from` から `to` までが、目盛り全体のどれだけか。
    fn share(&self, from: f64, to: f64) -> f64 {
        if let Some(span) = self.log {
            ((to / from).ln() / span).abs()
        } else {
            ((to - from) / (self.max - self.min)).abs()
        }
    }
}

/// つまみではすぐに切り替わる値 ([`Smoothing::Step`]) を、エンベロープか LFO が動かすときに、値の飛ぶところをつなぐ時間。
/// つまみなら 1 度の段で済むが、四角の LFO は、1 拍に何度も飛ぶ。
const STEPPED: Smoothing = Smoothing::Ramp { ms: 5 };

/// エンベロープか LFO が動かす `param` の、値の飛ぶところをつなぐフレーム数。あいだの値がないものは `None`。
/// 整数でも、つまみなら少しずつ動くもの (コーラスの声の数) は、同じ時間でつなぐ: 決められる値が整数だけなのと、着くまでの途中は別。
pub(crate) fn driven_ramp(param: ParamId, rate: SampleRate) -> Option<u32> {
    let own = param.descriptor();
    match (own.automation, own.range, own.smoothing) {
        (Automation::Linear, _, Smoothing::Step) => Some(STEPPED.frames(rate)),
        (Automation::Linear, _, smoothing)
        | (_, Range::Number { .. }, smoothing @ Smoothing::Ramp { .. }) => {
            Some(ramp_of(smoothing, rate))
        }
        _ => None,
    }
}

/// 値そのものが動く時間のフレーム数。
fn ramp_of(smoothing: Smoothing, rate: SampleRate) -> u32 {
    match smoothing {
        Smoothing::Ramp { .. } => smoothing.frames(rate),
        Smoothing::Fade { .. } | Smoothing::Step | Smoothing::NextNote => 0,
    }
}

/// 動いている目標を追う速さ: `ramp` フレームで、多くても目盛りの端から端まで。
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Pace {
    /// 値の飛ぶところをつなぐフレーム数。0 なら、つながない。
    pub(crate) ramp: u32,
    /// 1 フレームで動いてよい量。
    span: f64,
    /// 対数の目盛りなら、1 フレームで掛かってよい倍率。
    ratio: Option<f64>,
}

impl Pace {
    /// `target` を動かす速さ。数でないもの (選択肢) は、つながない。
    pub(crate) fn of(target: Automated, rate: SampleRate) -> Self {
        let none = Self {
            ramp: 0,
            span: 0.0,
            ratio: None,
        };
        Scale::of(target, rate).map_or(none, |scale| scale.pace())
    }

    /// `from` から `to` へ、`left` フレームで着く速さで 1 フレーム動いたところ。目盛りの上で、決まった量より速くは動かない。
    /// 着いたら `None`。
    pub(crate) fn toward(&self, from: f64, to: f64, left: u32) -> Option<f64> {
        let left = f64::from(left.max(1));
        if let Some(most) = self.ratio.filter(|_| from > 0.0 && to > 0.0) {
            let whole = to / from;
            if left <= 1.0 && whole <= most && whole * most >= 1.0 {
                return None;
            }
            let part = if left <= 1.0 {
                whole
            } else {
                whole.powf(left.recip())
            };
            return Some(from * part.clamp(most.recip(), most));
        }
        let part = (to - from) / left;
        if left <= 1.0 && part.abs() <= self.span {
            return None;
        }
        Some(from + part.clamp(-self.span, self.span))
    }
}

/// 時計を何フレーム前で読むか。音の遅れが変わるときは、音をつなぐところ ([`crate::route::Tap`]) と同じだけ待って、同じ長さで移る:
/// 値だけが先に新しい位置へ飛ばない。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Reading {
    now: u32,
    target: u32,
    /// 新しい位置の音が溜まるまで待ったフレーム数。
    waited: u32,
    /// いまの位置へ移り終えるまでのフレーム数。
    left: u32,
}

impl Reading {
    pub(crate) const fn at(late: u32) -> Self {
        Self {
            now: late,
            target: late,
            waited: 0,
            left: 0,
        }
    }

    /// 読むところが、移る途中でも、移るのを待っているのでもないか。
    pub(crate) const fn is_settled(&self) -> bool {
        self.now == self.target
    }

    /// これから `late` フレーム前へ移る。何度言っても、1 度と同じ。
    pub(crate) const fn aim(&mut self, late: u32) {
        self.target = late;
        if late == self.now {
            self.waited = 0;
        }
    }

    /// もう `late` フレーム前へ向かっているか、着いているか。
    pub(crate) const fn aims_at(&self, late: u32) -> bool {
        self.target == late
    }

    /// いま読むところ。
    pub(crate) const fn now(&self) -> u32 {
        self.now
    }

    /// 1 フレーム進める。このフレームで移り始めたら真。`frames` は、移る長さ。
    pub(crate) fn step(&mut self, frames: u32) -> bool {
        self.left = self.left.saturating_sub(1);
        if self.left > 0 || self.now == self.target {
            return false;
        }
        if self.waited < self.target.saturating_sub(self.now) {
            self.waited += 1;
            return false;
        }
        (self.now, self.waited, self.left) = (self.target, 0, frames);
        true
    }

    /// 何も読まずに `len` フレーム進める。
    pub(crate) fn skip(&mut self, len: usize, frames: u32) {
        for done in 0..len {
            if self.now == self.target {
                // 移る先がないので、あとは残りを減らすだけ (移ったあとの、残りのフレームのぶん)。
                let rest = u32::try_from(len - done).unwrap_or(u32::MAX);
                self.left = self.left.saturating_sub(rest);
                return;
            }
            self.step(frames);
        }
    }
}

/// つまみのつなぎ (`scale.ramp` フレームで、多くても端から端まで) より急に動く線か。
fn is_steep(scale: &Scale, from: f64, to: f64, frames: f64) -> bool {
    scale.share(from, to) * f64::from(scale.ramp) > frames
}

/// 区間の中での動き方。
#[derive(Debug, Clone, Copy, PartialEq)]
enum Shape {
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

/// 線の区間 1 つ。次の区間の頭まで続く。
#[derive(Debug, Clone, Copy, PartialEq)]
struct Segment {
    /// クリップか曲の頭からの tick。
    from: u64,
    /// 線の頭の tick と、そこの値。曲がった線の急なところのうしろでは、区間の頭より前 ([`bent`])。
    head: u64,
    value: ParamValue,
    /// 線の終わりの値。
    end: f32,
    shape: Shape,
    /// 最初の区間からここまでに、値の飛ぶところがいくつあるか (この区間の頭を含む)。
    breaks: u32,
}

impl Segment {
    #[expect(
        clippy::cast_possible_truncation,
        reason = "f32 の 2 つの値のあいだにあるので、あふれない"
    )]
    fn at(&self, tick: u64) -> ParamValue {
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

/// エンベロープ 1 つの線。
#[derive(Debug, PartialEq)]
struct Lane {
    target: Automated,
    segments: Box<[Segment]>,
    /// ループを折り返すところで、値が飛ばないか。
    seamless: bool,
}

impl Lane {
    /// 長さ `length` tick のクリップの線。確保する (制御側で呼ぶ)。
    fn new(envelope: &Envelope, length: u64, frame_ticks: f64, rate: SampleRate) -> Self {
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
        let mut segments: Vec<Segment> = Vec::with_capacity(points.len() + 1);
        // 鳴る範囲に点が 1 つもなければ (クリップを短くして、どれも隠れた)、動かさない。
        let mut heard = points.first().filter(|(tick, ..)| *tick < length);
        if let Some((_, value, _)) = heard.take_if(|(tick, ..)| *tick > 0) {
            segments.push(Segment {
                from: 0,
                head: 0,
                value: *value,
                end: value.number().unwrap_or(0.0),
                shape: Shape::Hold,
                breaks: 0,
            });
        }
        let next = points.iter().skip(1).map(Some).chain([None]);
        for (own, next) in points.iter().zip(next) {
            if own.0 >= length {
                break;
            }
            let made = pieces(own, next, scale, (length, frame_ticks));
            for (gone, value, end, shape) in made.into_iter().flatten() {
                let from = own.0 + gone;
                let mut made = Segment {
                    from,
                    head: own.0,
                    value,
                    end,
                    shape,
                    breaks: 0,
                };
                if let Some(last) = segments.last() {
                    let meets = meets(scale, last.at(from), made.at(from));
                    made.breaks = last.breaks + u32::from(!meets);
                }
                segments.push(made);
            }
        }
        let ends = segments.last().zip(segments.first());
        Self {
            target,
            seamless: ends.is_none_or(|(last, first)| meets(scale, last.at(length), first.at(0))),
            segments: segments.into_boxed_slice(),
        }
    }

    /// `tick` のある区間の番号。`near` は、前に読んだ区間。
    fn seek(&self, near: usize, tick: u64) -> usize {
        for at in [near, near + 1] {
            let own = self.segments.get(at).is_some_and(|own| own.from <= tick);
            let next = self.segments.get(at + 1);
            if own && next.is_none_or(|next| tick < next.from) {
                return at;
            }
        }
        let after = self.segments.partition_point(|own| own.from <= tick);
        after.saturating_sub(1)
    }

    /// 飛ぶところの数。
    fn breaks(&self) -> u32 {
        self.segments.last().map_or(0, |last| last.breaks)
    }
}

/// 点と、次の点までの動き方。
type Point = (u64, ParamValue, PointShape);

/// 点 `own` から次の点までの区間。曲がった線の急なところだけは、2 つに分かれる ([`bent`])。
fn pieces(
    own: &Point,
    next: Option<&Point>,
    scale: Option<Scale>,
    (length, frame_ticks): (u64, f64),
) -> [Option<Piece>; 2] {
    let &(from, value, shape) = own;
    let hold = |end: f32| [Some((0, value, end, Shape::Hold)), None];
    let ends = value.number().zip(next).zip(scale);
    let (Some(((start, &(until, to, _)), scale)), PointShape::Line(bend)) = (ends, shape) else {
        return hold(value.number().unwrap_or(0.0));
    };
    let to = to.number().unwrap_or(start);
    let gone = until.saturating_sub(from);
    let (ticks, heard) = (gone as f64, length.min(until).saturating_sub(from));
    let (a, b) = (f64::from(start), f64::from(to));
    if let Some(rate) = bend.rate(b > a).filter(|_| start.to_bits() != to.to_bits()) {
        let line = Bent {
            from: a,
            to: b,
            bend,
            rate,
            ticks: gone.max(1),
        };
        return line.pieces(&scale, frame_ticks, heard);
    }
    // 終わりより後ろの点は鳴らないが、そこへ向かう線は、終わりまで書いたとおりに引く。
    let shown = scale.between(a, b, heard as f64 / ticks.max(1.0));
    if is_steep(&scale, a, b, ticks / frame_ticks) {
        [
            Some((0, ParamValue::Number(shown), shown, Shape::Hold)),
            None,
        ]
    } else if start.to_bits() == to.to_bits() {
        hold(to)
    } else if scale.log.is_some() {
        [
            Some((0, value, to, Shape::Curve((b / a).ln() / ticks))),
            None,
        ]
    } else {
        [Some((0, value, to, Shape::Line((b - a) / ticks))), None]
    }
}

/// 続けて鳴らして、飛ばない値か (計算の丸めの違いは、飛びではない)。
fn meets(scale: Option<Scale>, before: ParamValue, after: ParamValue) -> bool {
    match (scale, before.number(), after.number()) {
        (Some(scale), Some(a), Some(b)) => {
            a.to_bits() == b.to_bits() || scale.share(a.into(), b.into()) < 1e-6
        }
        _ => before == after,
    }
}

/// クリップ 1 つか、トラック 1 つの曲の時間の線。
#[derive(Debug, PartialEq)]
pub(crate) struct Lanes(Vec<Lane>);

impl Lanes {
    /// `clip` の線。1 フレームは `frame_ticks` tick。確保する (制御側で呼ぶ)。
    pub(crate) fn new(clip: &Clip, frame_ticks: f64, rate: SampleRate) -> Self {
        let length = crate::timeline::Playback::looping(clip).loop_length();
        Self::of(&clip.envelopes, length.ticks(), frame_ticks, rate)
    }

    /// 曲の時間の線 `lines`。曲に終わりはないので、どの点も鳴る。確保する (制御側で呼ぶ)。
    pub(crate) fn along_the_song(lines: &[Envelope], frame_ticks: f64, rate: SampleRate) -> Self {
        Self::of(lines, u64::MAX, frame_ticks, rate)
    }

    fn of(lines: &[Envelope], length: u64, frame_ticks: f64, rate: SampleRate) -> Self {
        let all = lines.iter();
        let all = all.map(|own| Lane::new(own, length, frame_ticks, rate));
        Self(all.filter(|own| !own.segments.is_empty()).collect())
    }

    /// `target` を動かす線の番号。
    fn find(&self, target: Automated) -> Option<usize> {
        self.0.iter().position(|lane| lane.target == target)
    }
}

/// トラック 1 つの、クリップの線と、曲の線。止めたばかりのクリップも、遅れて読まれるので、鳴っていないクリップのものも入っている。
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct TrackLanes {
    /// クリップの ID (分けた配置の線は、もとの名前でも引ける: [`crate::names`]) の順。
    clips: Vec<(ClipId, Arc<Lanes>)>,
    /// 曲の時間の線。1 つもなければ `None`。
    song: Option<Arc<Lanes>>,
    /// どれかのクリップか、曲の線が動かす先。
    targets: Vec<Automated>,
    /// 手で上書きした先と、どの起動のあいだか ([`aoto_core::Runtime::hands`]): そのあいだ、その先の線はないのと同じ。
    by_hand: Vec<(Automated, u64)>,
}

impl TrackLanes {
    /// マスターのもの: 曲の線 `song` だけ。確保する (制御側で呼ぶ)。
    pub(crate) fn of_master<'a>(
        master: &Master,
        hands: impl Iterator<Item = &'a Override>,
        song: Option<Arc<Lanes>>,
    ) -> Self {
        let by_hand = hands.filter(|own| own.track == Host::Master);
        Self {
            clips: Vec::new(),
            song,
            targets: master.lines.iter().map(|own| own.target).collect(),
            by_hand: by_hand.map(|own| (own.target, own.launch)).collect(),
        }
    }

    /// `lanes` は、クリップの線を作る (か、前の計画のものを使い回す)。`song` は、同じように作った、曲の線。確保する (制御側で呼ぶ)。
    pub(crate) fn of<'a>(
        track: &Track,
        names: &Names,
        hands: impl Iterator<Item = &'a Override>,
        song: Option<Arc<Lanes>>,
        mut lanes: impl FnMut(&Clip) -> Arc<Lanes>,
    ) -> Self {
        // 曲の配置のものも: どちらを読むかは、鳴っているクリップの名前で決まる。
        let clips = track.every_clip();
        let by_hand = hands.filter(|own| own.track == Host::Track(track.id));
        let mut clips: Vec<&Clip> = clips.filter(|clip| !clip.envelopes.is_empty()).collect();
        clips.sort_by_key(|clip| clip.id);
        let mut targets: Vec<Automated> = Vec::new();
        let along = clips.iter().flat_map(|clip| &clip.envelopes);
        for envelope in along.chain(&track.lines) {
            if !targets.contains(&envelope.target) {
                targets.push(envelope.target);
            }
        }
        let mut clips: Vec<(ClipId, Arc<Lanes>)> = clips
            .into_iter()
            .map(|clip| (clip.id, lanes(clip)))
            .collect();
        let owned = clips.len();
        for at in 0..owned {
            let Some((id, own)) = clips.get(at) else {
                continue;
            };
            let alias = (names.line(*id), Arc::clone(own));
            if alias.0 != *id {
                clips.push(alias);
            }
        }
        // 株そのものが残っていれば、名前で引いても、株の線 (先にあるほう)。
        clips.sort_by_key(|own| own.0);
        clips.dedup_by_key(|own| own.0);
        Self {
            clips,
            song,
            targets,
            by_hand: by_hand.map(|own| (own.target, own.launch)).collect(),
        }
    }

    pub(crate) const fn is_empty(&self) -> bool {
        self.clips.is_empty() && self.song.is_none()
    }

    pub(crate) fn targets(&self) -> &[Automated] {
        &self.targets
    }

    /// ストリップの音量かパンを動かすか。
    pub(crate) fn moves_strip(&self) -> bool {
        let mut targets = self.targets.iter();
        targets.any(|own| matches!(own, Automated::TrackMix { .. }))
    }

    /// `to` へのセンドの量を動かすか。
    pub(crate) fn moves_send(&self, to: TrackId) -> bool {
        self.targets.contains(&Automated::SendLevel { to })
    }

    /// `clip` に、線が 1 つでもあるか。
    fn moves_in(&self, clip: ClipId) -> bool {
        let at = self.clips.binary_search_by_key(&clip, |own| own.0);
        let own = at.ok().and_then(|at| self.clips.get(at));
        own.is_some_and(|own| !own.1 .0.is_empty())
    }

    /// `target` が手のものなら、どの起動のあいだか。先 1 つに、続いているものと終わったものが、1 つずつまで。
    fn hands_on(&self, target: Automated) -> [Option<u64>; 2] {
        let mut by_hand = self.by_hand.iter().filter(|own| own.0 == target);
        std::array::from_fn(|_| by_hand.next().map(|own| own.1))
    }

    /// `home` の、`target` を動かす線の場所。
    fn find(&self, home: LineHome<ClipId>, target: Automated) -> Option<Spot> {
        let (of, lanes) = match home {
            LineHome::Song => (LineHome::Song, self.song.as_ref()?),
            LineHome::Clip(clip) => {
                let at = self.clips.binary_search_by_key(&clip, |own| own.0).ok()?;
                (LineHome::Clip(at), &self.clips.get(at)?.1)
            }
        };
        Some((of, lanes.find(target)?))
    }

    fn lane(&self, (of, lane): Spot) -> Option<&Lane> {
        let lanes = match of {
            LineHome::Song => self.song.as_ref()?,
            LineHome::Clip(at) => &self.clips.get(at)?.1,
        };
        lanes.0.get(lane)
    }
}

/// [`TrackLanes`] の中の、線の場所: どのクリップか、曲か ([`TrackLanes::clips`] の番号) と、その中の番号。
type Spot = (LineHome<usize>, usize);

/// 1 フレームのあいだ鳴っているクリップ (か、曲) と、その中の位置。フレームは、ノートと同じ半開区間の拍を受け持つ
/// ([`crate::timeline`])。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Tick {
    home: LineHome<ClipId>,
    /// 起動の世代。
    launch: u64,
    /// 続けて鳴っているあいだ、同じ番号。起動・頭出し・停止で変わる (ループの折り返しでは変わらない)。
    run: u32,
    /// 何周めか (曲は、周を数えない: 折り返せば、別の `run`)。
    lap: u64,
    /// フレームの頭の、クリップか曲の頭からの tick。
    at: u64,
    /// フレームの受け持つ最後の tick と、それが何周めか (1 フレームで折り返すのは、多くても 1 度)。
    end: u64,
    end_lap: u64,
}

/// フレームごとの履歴。いちばん遅れて読むところまで届く長さで、計画が置き場を持ってくる。
#[derive(Debug)]
pub(crate) struct Ring<T> {
    places: Box<[T]>,
    /// 次に書くところ。
    head: usize,
    /// まっさらに戻してから書いたフレーム数 (`places` の長さで止まる)。
    written: usize,
}

impl<T: Copy + Default> Ring<T> {
    /// 置き場のないもの。何も確保しない。
    pub(crate) fn none() -> Self {
        Self {
            places: Box::default(),
            head: 0,
            written: 0,
        }
    }

    /// 1 度に書く長さのどこからでも、`late` フレーム前まで読めるもの。確保する (制御側で呼ぶ)。
    pub(crate) fn reaching(late: u32) -> Self {
        let late = usize::try_from(late).unwrap_or(0);
        let frames = (late + crate::CHUNK_FRAMES + 1).next_power_of_two();
        Self {
            places: vec![T::default(); frames].into_boxed_slice(),
            head: 0,
            written: 0,
        }
    }

    pub(crate) const fn len(&self) -> usize {
        self.places.len()
    }

    pub(crate) const fn written(&self) -> usize {
        self.written
    }

    pub(crate) const fn clear(&mut self) {
        self.written = 0;
    }

    /// 前の計画の履歴 `old` の続きになる。確保も解放もしない。
    pub(crate) fn follow(&mut self, old: &mut Self) {
        if old.len() >= self.len() {
            std::mem::swap(&mut self.places, &mut old.places);
            (self.head, self.written) = (old.head, old.written);
        } else {
            for back in (1..=old.written).rev() {
                self.push(old.back(back));
            }
        }
    }

    pub(crate) fn push(&mut self, own: T) {
        let len = self.places.len();
        if let Some(place) = self.places.get_mut(self.head) {
            *place = own;
            self.head = (self.head + 1) & (len - 1);
            self.written = (self.written + 1).min(len);
        }
    }

    /// `back` フレーム前に書いたもの (1 が、いちばん新しい)。書いていなければ、空。
    pub(crate) fn back(&self, back: usize) -> T {
        if back == 0 || back > self.written {
            return T::default();
        }
        let at = (self.head + self.places.len() - back) & self.places.len().wrapping_sub(1);
        self.places.get(at).copied().unwrap_or_default()
    }
}

/// トラック 1 つの時計の履歴。計画が、線のあるトラックにだけ、読む長さぶんの置き場を持ってくる。
#[derive(Debug)]
pub(crate) struct Score {
    /// 鳴っているクリップ。
    ring: Ring<Option<Tick>>,
    /// 曲。トラックが曲を鳴らしていないフレームは `None`。曲の線があるときだけ、置き場がある。
    song: Ring<Option<Tick>>,
    /// いま書いている音のかたまりのフレーム数。
    chunk: usize,
    /// 最後に書いたクリップと、頭からの長さと、1 フレームの長さと、クリップの長さ。
    last: Option<(ClipId, u64, u64, u64)>,
    run: u32,
    /// いちばん新しい時計のクリップと、それが何フレーム続いたか。
    sole: Option<ClipId>,
    kept: usize,
    /// 最後に書いた曲の位置と 1 フレームの長さと、続けて鳴っている番号。
    last_beat: Option<(u64, u64)>,
    song_run: u32,
    /// 曲から離れて、何フレーム経ったか。
    away: usize,
    /// 書き始めるより前を読んだら、いちばん古いものを読むか。マスターでは真: 音が着くまでのあいだも、着いた音も、鳴り始めた
    /// ところの値で通す (トラックでは、音が何フレーム前から鳴っているかを、読む側が知っている)。
    reaches: bool,
}

/// トラックが鳴らしている曲: 起動 (曲に戻した依頼) の世代と、進んでいる曲の時計。進んでいなければ、止まっている拍。
pub(crate) type OnSong<'a> = (u64, Result<&'a Timeline, Beats>);

impl Score {
    /// `late` フレーム前まで読める履歴。線がなければ、何も確保しない。確保する (制御側で呼ぶ)。
    pub(crate) fn new(lanes: &TrackLanes, late: u32) -> Self {
        let ring = |read: bool| {
            if read {
                Ring::reaching(late)
            } else {
                Ring::none()
            }
        };
        Self {
            ring: ring(!lanes.clips.is_empty()),
            song: ring(lanes.song.is_some()),
            chunk: 0,
            last: None,
            run: 0,
            sole: None,
            kept: 0,
            last_beat: None,
            song_run: 0,
            away: 0,
            reaches: false,
        }
    }

    /// マスターの履歴 ([`Self::reaches`])。
    pub(crate) fn of_master(lanes: &TrackLanes, late: u32) -> Self {
        Self {
            reaches: true,
            ..Self::new(lanes, late)
        }
    }

    /// 前の計画の、同じトラックの履歴 `old` の続きになる。確保も解放もしない。
    pub(crate) fn follow(&mut self, old: &mut Self) {
        if self.ring.len() > 0 {
            (self.last, self.run) = (old.last, old.run);
            (self.sole, self.kept) = (old.sole, old.kept);
            self.ring.follow(&mut old.ring);
        }
        if self.song.len() > 0 {
            (self.last_beat, self.song_run) = (old.last_beat, old.song_run);
            self.away = old.away;
            self.song.follow(&mut old.song);
        }
    }

    /// まっさらに戻す。確保も解放もしない。
    pub(crate) const fn clear(&mut self) {
        self.ring.clear();
        self.last = None;
        self.sole = None;
        self.kept = 0;
        self.song.clear();
        self.last_beat = None;
        self.away = 0;
    }

    /// 読める長さのどこにも、`lanes` の線のあるクリップも、線のある曲もないか: どの値も、つまみのまま。
    pub(crate) fn is_still(&self, lanes: &TrackLanes) -> bool {
        let clips = self.kept >= self.ring.len();
        let clips = clips && !self.sole.is_some_and(|clip| lanes.moves_in(clip));
        clips && self.away >= self.song.len()
    }

    /// `start` から `len` フレームの、曲の時計を書く。`on` は、トラックが曲を鳴らしていれば、その曲。[`Self::record`] のあとに呼ぶ。
    pub(crate) fn record_song(&mut self, on: Option<OnSong<'_>>, start: SampleFrame, len: usize) {
        if self.song.len() == 0 {
            return;
        }
        let Some((launch, clock)) = on else {
            self.away = self.away.saturating_add(len);
            self.last_beat = None;
            (0..len).for_each(|_| self.song.push(None));
            return;
        };
        self.away = 0;
        match clock {
            Ok(timeline) => {
                let step = timeline.whole_ticks_per_frame() + 1;
                let nexts = timeline.beats_from(start).skip(1);
                for (beat, next) in timeline.beats_from(start).zip(nexts).take(len) {
                    let end = next.ticks().saturating_sub(1).max(beat.ticks());
                    self.push_beat(launch, (beat.ticks(), end), step);
                }
            }
            Err(held) => (0..len).for_each(|_| {
                self.push_beat(launch, (held.ticks(), held.ticks()), 0);
            }),
        }
    }

    /// 曲の、`at` から `end` までの tick を受け持つフレームを書く。
    fn push_beat(&mut self, launch: u64, (at, end): (u64, u64), step: u64) {
        // 続いているかの見分け方は、クリップ ([`Self::record`]) と同じ。
        let goes_on = self
            .last_beat
            .is_some_and(|(before, own)| at >= before && at - before <= 2 * step.max(own));
        if !goes_on {
            self.song_run = self.song_run.wrapping_add(1);
        }
        self.last_beat = Some((at, step));
        self.song.push(Some(Tick {
            home: LineHome::Song,
            launch,
            run: self.song_run,
            lap: 0,
            at,
            end,
            end_lap: 0,
        }));
    }

    /// `start` から `len` フレームの時計を書く。`sounding` は、そのあいだ鳴っている起動の世代とクリップと、その長さと頭。
    pub(crate) fn record(
        &mut self,
        sounding: Option<(u64, ClipId, Beats, ClipOrigin, &Timeline)>,
        start: SampleFrame,
        len: usize,
    ) {
        self.chunk = len;
        if self.ring.len() == 0 {
            return;
        }
        let clip = sounding.map(|(_, clip, ..)| clip);
        if self.sole != clip {
            (self.sole, self.kept) = (clip, 0);
        }
        self.kept = self.kept.saturating_add(len);
        let Some((launch, clip, length, origin, timeline)) = sounding else {
            self.last = None;
            (0..len).for_each(|_| self.ring.push(None));
            return;
        };
        let length = length.ticks().max(1);
        // 1 フレームに進むのは、多くてもこれだけ。ループを折り返すフレームは、2 フレームぶん近く進むことがある
        // ([`Timeline::wrap`])。それより近い頭出しは、続きと同じに見えてよい。
        let step = timeline.whole_ticks_per_frame() + 1;
        let nexts = timeline.beats_from(start).skip(1);
        for (song, next) in timeline.beats_from(start).zip(nexts).take(len) {
            let elapsed = origin.elapsed(song).ticks();
            let end = Beats::from_ticks(next.ticks().saturating_sub(1));
            let end = origin.elapsed(end).ticks().max(elapsed);
            let goes_on = self.last.is_some_and(|(before, at, own, looped)| {
                // クリップの長さが変わると、2 周めからは、同じ拍がクリップの別のところになる。
                let same = length == looped || elapsed < length.min(looped);
                before == clip && same && elapsed >= at && elapsed - at <= 2 * step.max(own)
            });
            if !goes_on {
                self.run = self.run.wrapping_add(1);
            }
            self.last = Some((clip, elapsed, step, length));
            self.ring.push(Some(Tick {
                home: LineHome::Clip(clip),
                launch,
                run: self.run,
                lap: elapsed / length,
                at: elapsed % length,
                end: end % length,
                end_lap: end / length,
            }));
        }
    }

    /// いま書いている音の `at` フレームめから、`late` フレーム前に鳴っていたクリップ。
    fn at(&self, at: usize, late: u32) -> Option<Tick> {
        self.ring.back(self.ago(at, late))
    }

    /// 同じフレームの、曲。
    fn song_at(&self, at: usize, late: u32) -> Option<Tick> {
        let back = self.ago(at, late);
        self.song.back(if self.reaches {
            back.min(self.song.written())
        } else {
            back
        })
    }

    fn ago(&self, at: usize, late: u32) -> usize {
        let late = usize::try_from(late).unwrap_or(usize::MAX);
        self.chunk.saturating_sub(at).saturating_add(late)
    }
}

/// 値を使うところが見るもの: トラックの時計と、いまの計画の線と、曲の時計と、いまの計画の LFO。
#[derive(Debug, Clone, Copy)]
pub(crate) struct Drive<'a> {
    pub(crate) score: &'a Score,
    pub(crate) lanes: &'a TrackLanes,
    pub(crate) clock: &'a SongClock,
    pub(crate) mods: &'a TrackMods,
    /// 計画の印。
    pub(crate) stamp: u64,
}

impl Drive<'_> {
    /// ストリップの音量かパンを動かすか。
    pub(crate) fn moves_strip(&self) -> bool {
        let strip = |own| matches!(own, Automated::TrackMix { .. });
        self.lanes.moves_strip() || self.mods.targets().any(strip)
    }

    /// `to` へのセンドの量を動かすか。
    pub(crate) fn moves_send(&self, to: TrackId) -> bool {
        let own = Automated::SendLevel { to };
        self.lanes.moves_send(to) || self.mods.find(own).is_some()
    }
}

/// 1 フレームでの、値の動き。
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Motion {
    /// エンベロープも LFO も動かしていない。
    Still,
    /// このフレームで、離した: つまみの値へ戻る。
    Free,
    /// 動かしている値。`jumps` なら、前のフレームから飛んでいる。
    At { value: ParamValue, jumps: bool },
}

/// 線 1 つを読むところ。値を使うところが 1 つずつ持つ。
#[derive(Debug, Clone, Copy)]
pub(crate) struct Cursor {
    target: Automated,
    /// 最後に読んだ計画の印。
    stamp: u64,
    /// 最後に読んだ時計と、その値。エンベロープが動かしていなければ `None`。
    seen: Option<(Tick, ParamValue)>,
    /// いまの計画で、この線のないことが分かっているクリップ (同じクリップを、毎フレーム探さない)。
    lacks: Option<ClipId>,
    /// いまの計画の、曲の線の場所。
    song: Option<Spot>,
    /// いまの計画で、手のものになっている起動 (計画が替わったときに 1 度だけ引く: 上書きの数は、フレームの仕事に入らない)。
    by_hand: [Option<u64>; 2],
    /// `seen` の線の場所と、区間と、そこまでに飛んだ数。
    lane: Spot,
    segment: usize,
    breaks: u32,
    /// いまの計画の、この値を揺らす LFO の場所と、最後に揺らしたときのこと。
    knob: Option<usize>,
    swung: Option<Swung>,
}

/// LFO が値を揺らしたときのこと。
#[derive(Debug, Clone, Copy)]
struct Swung {
    now: Instant,
    base: f32,
    value: f32,
    /// 時計が、前のフレームから動いたか。
    turning: bool,
}

impl Cursor {
    pub(crate) const fn new(target: Automated) -> Self {
        Self {
            target,
            stamp: 0,
            seen: None,
            lacks: None,
            song: None,
            by_hand: [None; 2],
            lane: (LineHome::Song, 0),
            segment: 0,
            breaks: 0,
            knob: None,
            swung: None,
        }
    }

    /// 前に読んだ計画のことも忘れる。
    pub(crate) const fn forget(&mut self) {
        *self = Self::new(self.target);
    }

    /// `lanes` と `mods` に替わり、つまみの値が `stored` になっても、前のフレームで読んだ値が同じか (読んでいなければ、曲の線と
    /// LFO の有無と、手のものかが同じか)。
    pub(crate) fn keeps(&self, lanes: &TrackLanes, mods: &TrackMods, stored: f32) -> bool {
        self.keeps_line(lanes) && self.keeps_sway(mods, stored)
    }

    fn keeps_sway(&self, mods: &TrackMods, stored: f32) -> bool {
        let knob = mods.find(self.target).and_then(|at| mods.knob(at));
        let (Some(knob), Some(own)) = (knob, self.swung) else {
            return knob.is_some() == self.knob.is_some();
        };
        let base = if self.seen.is_some() {
            own.base
        } else {
            stored
        };
        knob.swing(base, own.now).to_bits() == own.value.to_bits()
    }

    fn keeps_line(&self, lanes: &TrackLanes) -> bool {
        let song = lanes.find(LineHome::Song, self.target);
        if self.by_hand != lanes.hands_on(self.target) || self.song.is_some() != song.is_some() {
            return false;
        }
        let Some((seen, value)) = self.seen else {
            return true;
        };
        lanes.find(seen.home, self.target).is_some_and(|lane| {
            let mut reader = *self;
            reader.lane = lane;
            reader.value(lanes, seen) == Some(value)
        })
    }

    /// エンベロープか LFO が、いま動かしているか。
    pub(crate) const fn is_driven(&self) -> bool {
        self.seen.is_some() || self.swung.is_some()
    }

    /// 動かしている値が、これからも動くか。曲が止まっていれば、LFO は止まっている。
    pub(crate) fn is_moving(&self) -> bool {
        self.seen.is_some() || self.swung.is_some_and(|own| own.turning)
    }

    /// まだ何も読んでいないことにする。
    pub(crate) const fn reset(&mut self) {
        self.seen = None;
        self.swung = None;
    }

    /// いま書いている音の `at` フレームめの値を、`late` フレーム前の時計で読む。1 フレームに 1 度、順に呼ぶ。`stored` は、つまみの値を引く
    /// (LFO があるときだけ引く: 表を引くのは、毎フレームでは軽くない)。
    ///
    /// もとの値 (エンベロープが動かしていればその値、いなければ `stored`) に、LFO の揺れを足す。
    pub(crate) fn read(
        &mut self,
        drive: Option<Drive<'_>>,
        at: usize,
        late: u32,
        stored: impl FnOnce() -> f32,
    ) -> Motion {
        let replaced = drive.is_some_and(|drive| drive.stamp != self.stamp);
        let line = self.read_line(drive, at, late, replaced);
        if self.knob.is_none() && self.swung.is_none() {
            return line;
        }
        self.sway(drive, (at, late), stored(), (line, replaced))
    }

    /// エンベロープを読んだ結果 `line` に、LFO の揺れを足す。
    fn sway(
        &mut self,
        drive: Option<Drive<'_>>,
        (at, late): (usize, u32),
        stored: f32,
        (line, replaced): (Motion, bool),
    ) -> Motion {
        let before = self.swung.take();
        let knob = drive.and_then(|drive| {
            let knob = drive.mods.knob(self.knob?)?;
            Some((knob, drive.clock.at(at, late)?))
        });
        let Some((knob, now)) = knob else {
            return match (line, before) {
                (line, None) => line,
                (Motion::At { value, .. }, Some(_)) => Motion::At { value, jumps: true },
                (Motion::Still | Motion::Free, Some(_)) => Motion::Free,
            };
        };
        let (base, mut jumps) = match line {
            Motion::At { value, jumps } => (value.number().unwrap_or(stored), jumps),
            Motion::Still => (stored, false),
            Motion::Free => (stored, true),
        };
        let same = before.filter(|own| own.base.to_bits() == base.to_bits() && own.now == now);
        let value = match same {
            Some(own) if !replaced => own.value,
            _ => knob.swing(base, now),
        };
        jumps = jumps
            || before.is_none_or(|own| {
                // つまみの値か、LFO が変わった: 前のフレームの値が、いまの計画では違う。
                let was = if line == Motion::Still {
                    stored
                } else {
                    own.base
                };
                (replaced && knob.swing(was, own.now).to_bits() != own.value.to_bits())
                    || (own.now != now && knob.jumps(own.now, now))
            });
        self.swung = Some(Swung {
            now,
            base,
            value,
            turning: before.is_none_or(|own| own.now != now),
        });
        Motion::At {
            value: ParamValue::Number(value),
            jumps,
        }
    }

    /// エンベロープだけを読む: 鳴っているクリップの線か、なければ、鳴らしている曲の線。`replaced` なら、前のフレームから計画が替わっている。
    #[inline]
    fn read_line(
        &mut self,
        drive: Option<Drive<'_>>,
        at: usize,
        late: u32,
        replaced: bool,
    ) -> Motion {
        let replaced = drive.is_some_and(|drive| replaced && self.take_plan(drive));
        let found = drive.and_then(|drive| {
            let clip = drive.score.at(at, late);
            clip.and_then(|tick| self.follow(drive.lanes, tick, replaced))
                .or_else(|| {
                    // 曲の線のない値は、曲の時計を引かない。
                    self.song?;
                    self.follow(drive.lanes, drive.score.song_at(at, late)?, replaced)
                })
        });
        let (read, jumps) = found.map_or((None, false), |(read, jumps)| (Some(read), jumps));
        let was = std::mem::replace(&mut self.seen, read);
        match (read, was) {
            (Some((_, value)), _) => Motion::At { value, jumps },
            (None, Some(_)) => Motion::Free,
            (None, None) => Motion::Still,
        }
    }

    /// 時計が `tick` のときの、そのクリップか曲の線の値と、前のフレームから飛んだか。線がないか、手のものなら `None`。`changed` なら、
    /// 前のフレームの値が、いまの計画では違う。
    #[inline]
    fn follow(
        &mut self,
        lanes: &TrackLanes,
        tick: Tick,
        changed: bool,
    ) -> Option<((Tick, ParamValue), bool)> {
        if self.by_hand.contains(&Some(tick.launch)) {
            return None;
        }
        let seen = self.seen.map(|(seen, _)| seen);
        let seen = seen.filter(|seen| !changed && seen.home == tick.home);
        if seen.is_none() {
            self.lane = match tick.home {
                LineHome::Song => self.song?,
                LineHome::Clip(clip) => {
                    if self.lacks == Some(clip) {
                        return None;
                    }
                    let found = lanes.find(tick.home, self.target);
                    self.lacks = found.is_none().then_some(clip);
                    found?
                }
            };
        }
        let before = self.breaks;
        let value = self.value(lanes, tick)?;
        let jumps = seen
            .is_none_or(|seen| seen.run != tick.run || self.crosses(lanes, (seen, before), tick));
        Some(((tick, value), jumps))
    }

    /// 計画が替わった: 計画から 1 度だけ引くものを引き直す。返すのは、前のフレームの値が、新しい線では違うか (違えば、つなぐ)。
    #[cold]
    fn take_plan(&mut self, drive: Drive<'_>) -> bool {
        self.stamp = drive.stamp;
        self.lacks = None;
        self.song = drive.lanes.find(LineHome::Song, self.target);
        self.by_hand = drive.lanes.hands_on(self.target);
        self.knob = drive.mods.find(self.target);
        let Some((seen, value)) = self.seen else {
            return false;
        };
        let lane = drive.lanes.find(seen.home, self.target);
        !lane.is_some_and(|lane| {
            self.lane = lane;
            self.value(drive.lanes, seen) == Some(value)
        })
    }

    /// `self.lane` の、フレーム `tick` での値。線の上では、フレームの頭での値。フレームの受け持つ拍のどこかで値が飛ぶなら、
    /// 最後に越えた点から先の値: その拍のノートも、同じフレームで鳴る。
    fn value(&mut self, lanes: &TrackLanes, tick: Tick) -> Option<ParamValue> {
        let lane = lanes.lane(self.lane)?;
        self.segment = lane.seek(self.segment, tick.end);
        let last = lane.segments.get(self.segment)?;
        self.breaks = last.breaks;
        let turns = tick.end_lap != tick.lap;
        if !turns && last.from <= tick.at {
            return Some(last.at(tick.at));
        }
        let first = lane.segments.get(lane.seek(self.segment, tick.at))?;
        let breaks = if turns {
            !lane.seamless || last.breaks != 0 || first.breaks != lane.breaks()
        } else {
            first.breaks != last.breaks
        };
        Some(if breaks {
            last.at(last.from)
        } else {
            first.at(tick.at)
        })
    }

    /// `seen` の終わり (そこまでに `before` 回飛んだ) から、いま読んだ `tick` の終わりまでに、値の飛ぶところを越えたか。
    fn crosses(&self, lanes: &TrackLanes, (seen, before): (Tick, u32), tick: Tick) -> bool {
        if seen.end_lap == tick.end_lap {
            return before != self.breaks;
        }
        let lane = lanes.lane(self.lane);
        lane.is_none_or(|lane| {
            tick.end_lap != seen.end_lap + 1
                || !lane.seamless
                || self.breaks != 0
                || before != lane.breaks()
        })
    }
}

#[cfg(test)]
mod tests;
