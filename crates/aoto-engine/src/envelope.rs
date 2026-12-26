//! クリップのエンベロープ (オートメーション) を鳴らす: 計画の中の線と、それを読む時計。
//!
//! # 計画には線、エンジンには時計
//!
//! 制御側は、トラックのクリップごとの線 ([`TrackLanes`]) を作って計画に入れる。音声スレッドは読むだけ。線は区間 ([`Segment`]) の
//! 並びで、値を読むのは、いまの区間を覚えている [`Cursor`] : 点がいくつあっても、1 フレームの仕事は変わらない。区間を出たら次を見て、
//! それでもなければ二分探索で引き直す (点の数の log2 回)。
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
//! ([`is_steep`])。

use std::sync::Arc;

use aoto_core::{
    Automated, Beats, Clip, ClipId, ClipOrigin, Envelope, MixParam, ParamValue, PointShape, Range,
    SampleFrame, SampleRate, Scaling, Smoothing, Track, TrackId,
};

use crate::timeline::Timeline;

/// 目盛り: つまみの端から端までと、対数か。
#[derive(Debug, Clone, Copy)]
struct Scale {
    min: f64,
    max: f64,
    log: bool,
    ramp: u32,
}

impl Scale {
    /// `target` の目盛り。数でないもの (選択肢) は `None`。
    fn of(target: Automated, rate: SampleRate) -> Option<Self> {
        let (min, max, scaling, smoothing) = match target {
            Automated::DeviceParam { param, .. } => {
                let own = param.descriptor();
                let Range::Number { min, max, .. } = own.range else {
                    return None;
                };
                (min, max, own.scaling, own.smoothing)
            }
            Automated::TrackMix { param } => {
                let own = param.descriptor();
                (own.min, own.max, own.scaling, own.smoothing)
            }
            Automated::SendLevel { .. } => {
                let own = MixParam::VolumeDb.descriptor();
                (own.min, own.max, own.scaling, own.smoothing)
            }
        };
        Some(Self {
            min: min.into(),
            max: max.into(),
            log: scaling == Scaling::Logarithmic && min > 0.0,
            ramp: ramp_of(smoothing, rate),
        })
    }

    /// `from` から `to` までが、目盛り全体のどれだけか。
    fn share(&self, from: f64, to: f64) -> f64 {
        if self.log {
            ((to / from).ln() / (self.max / self.min).ln()).abs()
        } else {
            ((to - from) / (self.max - self.min)).abs()
        }
    }
}

/// 値そのものが動く時間のフレーム数。
fn ramp_of(smoothing: Smoothing, rate: SampleRate) -> u32 {
    match smoothing {
        Smoothing::Ramp { .. } => smoothing.frames(rate),
        Smoothing::Fade { .. } | Smoothing::Step | Smoothing::NextNote => 0,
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
}

/// 線の区間 1 つ。次の区間の頭まで続く。
#[derive(Debug, Clone, Copy, PartialEq)]
struct Segment {
    /// クリップの頭からの tick。
    from: u64,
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
        let gone = tick.saturating_sub(self.from) as f64;
        let value = match self.shape {
            Shape::Hold => start,
            Shape::Line(slope) => start + slope * gone,
            Shape::Curve(rate) => start * (rate * gone).exp(),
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
        let mut points: Vec<(u64, ParamValue, PointShape)> = Vec::new();
        for point in envelope.points.iter() {
            let Ok(beat) = Beats::from_f64(point.beat) else {
                continue;
            };
            // 1 tick より近い点は、あとのものだけが残る。
            points.pop_if(|(tick, ..)| *tick == beat.ticks());
            points.push((beat.ticks(), point.value, point.shape));
        }
        let mut segments: Vec<Segment> = Vec::with_capacity(points.len() + 1);
        if let Some((tick, value, _)) = points.first().filter(|(tick, ..)| *tick > 0) {
            debug_assert!(*tick > 0);
            segments.push(Segment {
                from: 0,
                value: *value,
                end: value.number().unwrap_or(0.0),
                shape: Shape::Hold,
                breaks: 0,
            });
        }
        let next = points.iter().skip(1).map(Some).chain([None]);
        for ((from, value, shape), next) in points.iter().zip(next) {
            if *from >= length {
                break;
            }
            let hold = (*value, Shape::Hold);
            let ((value, shape), end) = match (value.number(), next, shape, scale) {
                (Some(start), Some((until, to, _)), PointShape::Linear, Some(scale)) => {
                    let to = to.number().unwrap_or(start);
                    let ticks = until.saturating_sub(*from) as f64;
                    let (a, b) = (f64::from(start), f64::from(to));
                    if is_steep(&scale, a, b, ticks / frame_ticks) {
                        ((ParamValue::Number(to), Shape::Hold), to)
                    } else if start.to_bits() == to.to_bits() {
                        (hold, to)
                    } else if scale.log {
                        ((*value, Shape::Curve((b / a).ln() / ticks)), to)
                    } else {
                        ((*value, Shape::Line((b - a) / ticks)), to)
                    }
                }
                (number, ..) => (hold, number.unwrap_or(0.0)),
            };
            let (breaks, meets) = segments.last().map_or((0, true), |last: &Segment| {
                (last.breaks, meets(scale, last.at(*from), value))
            });
            segments.push(Segment {
                from: *from,
                value,
                end,
                shape,
                breaks: breaks + u32::from(!meets),
            });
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

/// 続けて鳴らして、飛ばない値か (計算の丸めの違いは、飛びではない)。
fn meets(scale: Option<Scale>, before: ParamValue, after: ParamValue) -> bool {
    match (scale, before.number(), after.number()) {
        (Some(scale), Some(a), Some(b)) => {
            a.to_bits() == b.to_bits() || scale.share(a.into(), b.into()) < 1e-6
        }
        _ => before == after,
    }
}

/// クリップ 1 つの線。
#[derive(Debug, PartialEq)]
pub(crate) struct ClipLanes {
    clip: ClipId,
    lanes: Vec<Lane>,
}

impl ClipLanes {
    /// `clip` の線。1 フレームは `frame_ticks` tick。確保する (制御側で呼ぶ)。
    pub(crate) fn new(clip: &Clip, frame_ticks: f64, rate: SampleRate) -> Self {
        let length = crate::timeline::Playback::looping(clip).loop_length();
        let lanes = clip.envelopes.iter();
        let lanes = lanes.map(|own| Lane::new(own, length.ticks(), frame_ticks, rate));
        Self {
            clip: clip.id,
            lanes: lanes.collect(),
        }
    }
}

/// トラック 1 つの、クリップの線。止めたばかりのクリップも、遅れて読まれるので、鳴っていないクリップのものも入っている。
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct TrackLanes {
    /// クリップの ID の順。
    clips: Vec<Arc<ClipLanes>>,
    /// どれかのクリップが動かす先。
    targets: Vec<Automated>,
}

impl TrackLanes {
    /// `lanes` は、クリップの線を作る (か、前の計画のものを使い回す)。確保する (制御側で呼ぶ)。
    pub(crate) fn of(track: &Track, lanes: impl FnMut(&Clip) -> Arc<ClipLanes>) -> Self {
        let clips = track.clips.iter().flatten();
        let mut clips: Vec<&Clip> = clips.filter(|clip| !clip.envelopes.is_empty()).collect();
        clips.sort_by_key(|clip| clip.id);
        let mut targets: Vec<Automated> = Vec::new();
        for envelope in clips.iter().flat_map(|clip| &clip.envelopes) {
            if !targets.contains(&envelope.target) {
                targets.push(envelope.target);
            }
        }
        Self {
            clips: clips.into_iter().map(lanes).collect(),
            targets,
        }
    }

    pub(crate) const fn is_empty(&self) -> bool {
        self.clips.is_empty()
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

    /// `clip` の、`target` を動かす線の場所。
    fn find(&self, clip: ClipId, target: Automated) -> Option<(usize, usize)> {
        let at = self
            .clips
            .binary_search_by_key(&clip, |own| own.clip)
            .ok()?;
        let mut lanes = self.clips.get(at)?.lanes.iter();
        Some((at, lanes.position(|lane| lane.target == target)?))
    }

    fn lane(&self, (clip, lane): (usize, usize)) -> Option<&Lane> {
        self.clips.get(clip)?.lanes.get(lane)
    }
}

/// 1 フレームの頭で、鳴っているクリップと、その中の位置。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Tick {
    clip: ClipId,
    /// 続けて鳴っているあいだ、同じ番号。起動・頭出し・停止で変わる (ループの折り返しでは変わらない)。
    run: u32,
    /// 何周めか。
    lap: u64,
    /// クリップの頭からの tick。
    at: u64,
}

/// トラック 1 つの時計の履歴。計画が、線のあるトラックにだけ、読む長さぶんの置き場を持ってくる。
#[derive(Debug)]
pub(crate) struct Score {
    ring: Box<[Option<Tick>]>,
    /// 次に書くところ。
    head: usize,
    /// まっさらに戻してから書いたフレーム数 (`ring` の長さで止まる)。
    written: usize,
    /// いま書いている音のかたまりのフレーム数。
    chunk: usize,
    /// 最後に書いたクリップと、頭からの長さと、1 フレームの長さ。
    last: Option<(ClipId, u64, u64)>,
    run: u32,
}

impl Score {
    /// `late` フレーム前まで読める履歴。線がなければ、何も確保しない。確保する (制御側で呼ぶ)。
    pub(crate) fn new(lanes: &TrackLanes, late: u32) -> Self {
        let frames = if lanes.is_empty() {
            0
        } else {
            let late = usize::try_from(late).unwrap_or(0);
            (late + crate::CHUNK_FRAMES + 1).next_power_of_two()
        };
        Self {
            ring: vec![None; frames].into_boxed_slice(),
            head: 0,
            written: 0,
            chunk: 0,
            last: None,
            run: 0,
        }
    }

    /// 前の計画の、同じトラックの履歴 `old` の続きになる。確保も解放もしない。
    pub(crate) fn follow(&mut self, old: &mut Self) {
        if self.ring.is_empty() {
            return;
        }
        (self.last, self.run) = (old.last, old.run);
        if old.ring.len() >= self.ring.len() {
            std::mem::swap(&mut self.ring, &mut old.ring);
            (self.head, self.written) = (old.head, old.written);
        } else {
            for back in (1..=old.written).rev() {
                self.push(old.back(back));
            }
        }
    }

    /// まっさらに戻す。確保も解放もしない。
    pub(crate) const fn clear(&mut self) {
        self.written = 0;
        self.last = None;
    }

    /// `start` から `len` フレームの時計を書く。`sounding` は、そのあいだ鳴っているクリップと、その長さと頭。
    pub(crate) fn record(
        &mut self,
        sounding: Option<(ClipId, Beats, ClipOrigin, &Timeline)>,
        start: SampleFrame,
        len: usize,
    ) {
        self.chunk = len;
        if self.ring.is_empty() {
            return;
        }
        let Some((clip, length, origin, timeline)) = sounding else {
            self.last = None;
            (0..len).for_each(|_| self.push(None));
            return;
        };
        let length = length.ticks().max(1);
        // 1 フレームに進むのは、多くてもこれだけ。ループを折り返すフレームは、2 フレームぶん近く進むことがある
        // ([`Timeline::wrap`])。それより近い頭出しは、続きと同じに見えてよい。
        let step = timeline.whole_ticks_per_frame() + 1;
        for song in timeline.beats_from(start).take(len) {
            let elapsed = origin.elapsed(song).ticks();
            let goes_on = self.last.is_some_and(|(before, at, own)| {
                before == clip && elapsed >= at && elapsed - at <= 2 * step.max(own)
            });
            if !goes_on {
                self.run = self.run.wrapping_add(1);
            }
            self.last = Some((clip, elapsed, step));
            self.push(Some(Tick {
                clip,
                run: self.run,
                lap: elapsed / length,
                at: elapsed % length,
            }));
        }
    }

    fn push(&mut self, tick: Option<Tick>) {
        let len = self.ring.len();
        if let Some(place) = self.ring.get_mut(self.head) {
            *place = tick;
            self.head = (self.head + 1) & (len - 1);
            self.written = (self.written + 1).min(len);
        }
    }

    /// `back` フレーム前に書いたもの (1 が、いちばん新しい)。
    fn back(&self, back: usize) -> Option<Tick> {
        if back > self.written {
            return None;
        }
        let at = (self.head + self.ring.len() - back) & self.ring.len().wrapping_sub(1);
        self.ring.get(at).copied().flatten()
    }

    /// いま書いている音の `at` フレームめから、`late` フレーム前の時計。
    fn at(&self, at: usize, late: u32) -> Option<Tick> {
        let late = usize::try_from(late).unwrap_or(usize::MAX);
        self.back(self.chunk.saturating_sub(at).saturating_add(late))
    }
}

/// 値を使うところが見るもの: トラックの時計と、いまの計画の線。
#[derive(Debug, Clone, Copy)]
pub(crate) struct Drive<'a> {
    pub(crate) score: &'a Score,
    pub(crate) lanes: &'a TrackLanes,
    /// 計画の印。
    pub(crate) stamp: u64,
}

/// 1 フレームでの、値の動き。
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Motion {
    /// エンベロープは動かしていない。
    Still,
    /// このフレームで、エンベロープが離した: つまみの値へ戻る。
    Free,
    /// エンベロープの値。`jumps` なら、前のフレームから飛んでいる。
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
    /// `seen` のクリップの線の場所と、区間と、そこまでに飛んだ数。
    lane: (usize, usize),
    segment: usize,
    breaks: u32,
}

impl Cursor {
    pub(crate) const fn new(target: Automated) -> Self {
        Self {
            target,
            stamp: 0,
            seen: None,
            lane: (0, 0),
            segment: 0,
            breaks: 0,
        }
    }

    /// エンベロープが、いま動かしているか。
    pub(crate) const fn is_driven(&self) -> bool {
        self.seen.is_some()
    }

    /// まだ何も読んでいないことにする。
    pub(crate) const fn reset(&mut self) {
        self.seen = None;
    }

    /// いま書いている音の `at` フレームめの値を、`late` フレーム前の時計で読む。1 フレームに 1 度、順に呼ぶ。
    pub(crate) fn read(&mut self, drive: Option<Drive<'_>>, at: usize, late: u32) -> Motion {
        let tick = drive.and_then(|drive| Some((drive.score.at(at, late)?, drive)));
        let mut jumps = false;
        if let (Some(drive), Some((seen, value))) = (drive, self.seen) {
            if self.stamp != drive.stamp {
                // 計画が替わった: 前のフレームの値を、新しい線で引き直して、違っていれば、つなぐ。
                let same = drive
                    .lanes
                    .find(seen.clip, self.target)
                    .is_some_and(|lane| {
                        self.lane = lane;
                        self.value(drive.lanes, seen.at) == Some(value)
                    });
                jumps = !same;
            }
        }
        let read = tick.and_then(|(tick, drive)| {
            let kept = self.stamp == drive.stamp || !jumps;
            let same = self.seen.is_some_and(|(seen, _)| seen.clip == tick.clip);
            if !(same && kept) {
                self.lane = drive.lanes.find(tick.clip, self.target)?;
            }
            let before = self.breaks;
            let value = self.value(drive.lanes, tick.at)?;
            jumps = jumps
                || self.seen.is_none_or(|(seen, _)| {
                    seen.run != tick.run || self.crosses(drive.lanes, (seen, before), tick)
                });
            Some((tick, value))
        });
        if let Some(drive) = drive {
            self.stamp = drive.stamp;
        }
        let was = std::mem::replace(&mut self.seen, read);
        match (read, was) {
            (Some((_, value)), _) => Motion::At { value, jumps },
            (None, Some(_)) => Motion::Free,
            (None, None) => Motion::Still,
        }
    }

    /// `self.lane` の、クリップの頭から `tick` での値。
    fn value(&mut self, lanes: &TrackLanes, tick: u64) -> Option<ParamValue> {
        let lane = lanes.lane(self.lane)?;
        self.segment = lane.seek(self.segment, tick);
        let segment = lane.segments.get(self.segment)?;
        self.breaks = segment.breaks;
        Some(segment.at(tick))
    }

    /// `seen` (そこまでに `before` 回飛んだ) から、いま読んだ `tick` までに、値の飛ぶところを越えたか。
    fn crosses(&self, lanes: &TrackLanes, (seen, before): (Tick, u32), tick: Tick) -> bool {
        if seen.lap == tick.lap {
            return before != self.breaks;
        }
        let lane = lanes.lane(self.lane);
        lane.is_none_or(|lane| {
            tick.lap != seen.lap + 1
                || !lane.seamless
                || self.breaks != 0
                || before != lane.breaks()
        })
    }
}

#[cfg(test)]
mod tests;
