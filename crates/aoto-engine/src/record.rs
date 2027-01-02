//! 録音の境: 頼まれた録音が、出力のどのフレームで始まり、折り返し、終わるか。
//!
//! 音は扱わない。起動と同じ仕組み ([`crate::launch`]) に乗る: 次に境が来るフレームを `Engine::frames_to_launch` に答え、エンジンは
//! そこでブロックを切る。だから、境はブロックの切り方によらず、起動・メトロノームと同じフレームになる。
//!
//! - **始まり。** パンチが入っていれば、窓の中のフレームから。なければ、起動と同じ境界 (曲と一緒に始めるなら、曲が動いた
//!   最初のフレーム)。ループの頭は、いつも境界。カウントインのあいだは、曲が動いていないので、始まらない。
//! - **パンチの窓は `[start, end)`。** 入りの拍を含むフレームから、出の拍を含むフレームの手前まで
//!   ([`aoto_core::PunchWindow::contains_frame`] と同じ)。窓は、頼まれたときのもの (録っている途中で動かしても、変わらない)。
//! - **周。** ループを折り返すたび、パンチの窓を抜けるたびに、周が 1 つ閉じる。ループの中では、次の周が続く。
//! - **終わり。** 頼まれたら、次の境界 (ループの頭も)。まだ始まっていなければ、すぐ。曲を止めた・位置を動かした・
//!   別の文書になったら、そのフレーム。
//!
//! 確保しない。頼まれていなければ、エンジンは分岐 1 つのほかに何もしない。

use aoto_core::{
    BeatPosition, BeatRange, Beats, Generation, Grid, RecordEdge, SampleFrame, TakeEnd,
};

use crate::plan::RenderPlan;
use crate::timeline::Timeline;
use crate::transport::Applied;
use crate::Engine;
use aoto_core::Meter;

/// 1 度の `render` で出せる印の数。いちばん短いループ (0.25 拍) を、いちばん速いテンポと低いレートで回しても、
/// 4096 フレームのブロックで足りる。もっと長いブロックで足りなくなったら、最後の 1 つは終わりの印 ([`TakeEnd::Crowded`]) になる:
/// 黙って落とすことはない。
pub(crate) const MAX_EDGES: usize = 128;

/// 録音の頼み。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RecordOrder {
    /// 頼んだときの文書と、開始・頭出し・停止の世代。このどれかが古い計画が鳴っているあいだは、始めない
    /// (頼んだ人が見ていない位置から録ることになる)。
    pub document: Generation,
    pub starts: u64,
    pub seeks: u64,
    pub stops: u64,
    /// 始まりが待つ境界。曲と一緒に始めるなら [`Grid::None`]。
    pub start: Grid,
    /// 終わりが待つ境界。
    pub stop: Grid,
    /// パンチの窓。
    pub punch: Option<BeatRange>,
}

/// 曲の、いまのフレーム。
#[derive(Debug, Clone, Copy)]
pub(crate) struct At<'a> {
    pub(crate) frame: SampleFrame,
    /// フレームの頭の拍と、次のフレームの頭の拍。
    pub(crate) position: Beats,
    pub(crate) next: Beats,
    /// このフレームで折り返したなら、範囲。
    pub(crate) wrapped: Option<BeatRange>,
    /// 入っているループの範囲。
    pub(crate) looped: Option<BeatRange>,
    pub(crate) meter: &'a Meter,
    pub(crate) latency: u32,
}

/// 鳴っている計画と、頼みの前後。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Standing {
    /// 計画が、頼みより古い。待つ。
    Early,
    Now,
    /// 頼んだあとで、曲が止まった・動いた・替わった。
    Past(TakeEnd),
}

/// 頼んだときの文書と、開始・頭出し・停止の世代。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AskedAt {
    pub document: Generation,
    pub starts: u64,
    pub seeks: u64,
    pub stops: u64,
}

impl RecordOrder {
    const fn standing(&self, document: Generation, applied: Applied) -> Standing {
        let asked = AskedAt {
            document: self.document,
            starts: self.starts,
            seeks: self.seeks,
            stops: self.stops,
        };
        asked.standing(document, applied)
    }
}

impl From<RecordOrder> for AskedAt {
    fn from(order: RecordOrder) -> Self {
        Self {
            document: order.document,
            starts: order.starts,
            seeks: order.seeks,
            stops: order.stops,
        }
    }
}

impl AskedAt {
    pub(crate) const fn standing(&self, document: Generation, applied: Applied) -> Standing {
        if document.get() < self.document.get() {
            Standing::Early
        } else if document.get() > self.document.get() {
            Standing::Past(TakeEnd::DocumentReplaced)
        } else if applied.stops > self.stops {
            Standing::Past(TakeEnd::TransportStopped)
        } else if applied.seeks > self.seeks {
            Standing::Past(TakeEnd::Moved)
        } else if applied.starts < self.starts
            || applied.seeks < self.seeks
            || applied.stops < self.stops
        {
            Standing::Early
        } else {
            Standing::Now
        }
    }
}

/// パンチの窓に、`at` の次のフレームから先で入ることがあるか。
fn comes_back(window: BeatRange, at: &At) -> bool {
    let ahead = window.start() >= at.next;
    match at.looped.filter(|range| at.position < range.end()) {
        Some(range) => window.start() < range.end() && (ahead || window.end() > range.start()),
        None => ahead,
    }
}

/// 録音の状態。エンジンに 1 つ。
#[derive(Debug)]
pub(crate) struct Recorder {
    order: Option<RecordOrder>,
    /// 録っている周が始まったときの、曲の遅れ。録っていなければ `None`。
    opened: Option<u32>,
    /// 1 度でも録り始めたか。
    started: bool,
    /// 録っている周が、ループかパンチの頭から始まったか。
    whole: bool,
    stopping: bool,
    /// 最後の `render` の印。置き場は、最初に [`MAX_EDGES`] 個を確保する。
    edges: Vec<RecordEdge>,
}

impl Recorder {
    pub(crate) fn new() -> Self {
        Self {
            order: None,
            opened: None,
            started: false,
            whole: false,
            stopping: false,
            edges: Vec::with_capacity(MAX_EDGES),
        }
    }

    pub(crate) const fn begin(&mut self, order: RecordOrder) {
        self.order = Some(order);
        self.opened = None;
        self.started = false;
        self.stopping = false;
    }

    pub(crate) const fn stop(&mut self) {
        self.stopping = true;
    }

    /// 頼みを忘れる。印は出さない: 受け取る側が、もういない。
    pub(crate) const fn cancel(&mut self) {
        self.order = None;
        self.opened = None;
        self.stopping = false;
    }

    /// 頼まれていて、まだ終わっていないか。
    pub(crate) const fn is_active(&self) -> bool {
        self.order.is_some()
    }

    pub(crate) fn forget_edges(&mut self) {
        self.edges.clear();
    }

    pub(crate) fn edges(&self) -> impl Iterator<Item = RecordEdge> + '_ {
        self.edges.iter().copied()
    }

    /// いちばん新しい境を取り出す。
    pub(crate) fn take_edge(&mut self) -> Option<RecordEdge> {
        self.edges.pop()
    }

    fn push(&mut self, mut edge: RecordEdge) {
        // 決めた数を超えて足すと、確保してしまう。最後の 1 つは、終わりのために空けてある。
        if self.edges.len() + 1 >= MAX_EDGES && edge.end.is_none() {
            edge.opened = None;
            edge.end = Some(TakeEnd::Crowded);
        }
        if edge.opened.is_none() {
            // 閉じるだけの印は、始まったときの遅れで。閉じる理由が、遅れを変えた計画のことがある。
            edge.latency = self.opened.unwrap_or(edge.latency);
        }
        self.edges.push(edge);
        if edge.end.is_some() {
            self.order = None;
            self.opened = None;
        } else if edge.opened.is_some() {
            self.opened = Some(edge.latency);
            self.started = true;
        } else {
            self.opened = None;
        }
    }

    /// `frame` で終わる。録っている途中なら、周はそこ (拍 `position`) で切れる。
    pub(crate) fn end(&mut self, why: TakeEnd, frame: SampleFrame, position: Beats, latency: u32) {
        if self.order.is_some() {
            self.push(RecordEdge {
                frame,
                latency,
                closed: self.opened.map(|_| position),
                complete: false,
                opened: None,
                end: Some(why),
            });
        }
    }

    /// 計画を受け取った。それが、頼まれたあとで曲を止めた・動かした・替えたものなら、そこで終わる。
    pub(crate) fn adopt(
        &mut self,
        (document, applied): (Generation, Applied),
        frame: SampleFrame,
        position: Beats,
        latency: u32,
    ) {
        let Some(order) = &mut self.order else {
            return;
        };
        match order.standing(document, applied) {
            // まだ始めていなければ、動かした先から録る。
            Standing::Past(TakeEnd::Moved) if !self.started => order.seeks = applied.seeks,
            Standing::Past(why) => self.end(why, frame, position, latency),
            Standing::Early | Standing::Now => {}
        }
    }

    /// まだ録っていない録音を、やめるよう頼まれたか (曲が動いていなくても、終わる)。
    pub(crate) const fn is_given_up(&self) -> bool {
        self.order.is_some() && self.stopping && self.opened.is_none()
    }

    /// 曲が動いているフレームの頭で、そこにある境を起こす。
    pub(crate) fn due(&mut self, at: &At, document: Generation, applied: Applied) {
        let Some(order) = self.order else {
            return;
        };
        if order.standing(document, applied) != Standing::Now {
            return;
        }
        // 折り返したフレームの頭は、ちょうど範囲の頭 (`Timeline::wrap`)。
        let position = at.position;
        let mut edge = RecordEdge {
            frame: at.frame,
            latency: at.latency,
            closed: None,
            complete: false,
            opened: None,
            end: None,
        };
        if self.opened.is_some() {
            let boundary = at.meter.at_or_after(order.stop, position);
            let turned = match (at.wrapped, order.punch) {
                (Some(range), _) => Some(range.end()),
                (None, Some(window)) if window.end() < at.next => Some(window.end()),
                (None, _) => None,
            };
            let asked = self.stopping && boundary < at.next;
            edge.closed = turned.or(asked.then_some(boundary));
            if edge.closed.is_none() {
                return;
            }
            edge.complete = turned.is_some() && self.whole;
            edge.end = self.stopping.then_some(TakeEnd::Asked);
        }
        if edge.end.is_none() {
            edge.opened = match order.punch {
                Some(window) => (window.start() < at.next && at.next <= window.end())
                    .then(|| window.start().max(position)),
                None if at.wrapped.is_some() => Some(position),
                None => {
                    let boundary = at.meter.at_or_after(order.start, position);
                    (boundary < at.next).then_some(boundary)
                }
            };
        }
        // もう窓に入れないなら、終わり (1 度も入らなかったのなら、何も録らずに)。
        if edge.opened.is_none()
            && edge.end.is_none()
            && order.punch.is_some_and(|window| !comes_back(window, at))
        {
            edge.end = Some(TakeEnd::PunchedOut);
        }
        if let Some(beat) = edge.opened {
            self.whole = at.wrapped.is_some()
                || order.punch.is_some_and(|window| window.start() == beat)
                || at.looped.is_some_and(|range| range.start() == beat);
        }
        if edge.closed.is_some() || edge.opened.is_some() || edge.end.is_some() {
            self.push(edge);
        }
    }

    /// 次の境が来るフレーム。`frame` の境は、もう起こしてある。
    pub(crate) fn next_frame(
        &self,
        timeline: &Timeline,
        frame: SampleFrame,
        meter: &Meter,
    ) -> Option<SampleFrame> {
        let order = self.order?;
        let from = timeline.beats_at(frame.saturating_add(1));
        let beat = match (self.opened, order.punch) {
            (None, Some(window)) => Some(window.start()),
            (None, None) => Some(meter.at_or_after(order.start, from)),
            (Some(_), window) => {
                let boundary = meter.at_or_after(order.stop, from);
                let boundary = self.stopping.then_some(boundary);
                let end = window.map(BeatRange::end);
                boundary.into_iter().chain(end).min()
            }
        };
        beat.map(|beat| timeline.frame_at(beat))
            .filter(|next| *next > frame)
    }
}

impl Engine {
    /// 録音を頼む ([`crate::record`])。次の `render` から効く。前の録音が終わっていなければ、それは印なしで忘れられる
    /// (呼ぶ側が、1 度に 1 本にする)。
    pub const fn record(&mut self, order: RecordOrder) {
        self.recorder.begin(order);
    }

    /// 頼んだ録音を終える: 次の境界で。まだ始まっていなければ、すぐ。
    pub const fn stop_recording(&mut self) {
        self.recorder.stop();
    }

    /// 頼まれた録音を、印を出さずにやめる: 書く側が、もう終わっている。
    pub const fn cancel_recording(&mut self) {
        self.recorder.cancel();
    }

    /// 頼まれた録音が、まだ終わっていないか。
    #[must_use]
    pub const fn is_recording(&self) -> bool {
        self.recorder.is_active()
    }

    /// 最後の `render` のあいだに起きた、録音の境 (起きた順)。
    pub fn record_edges(&self) -> impl Iterator<Item = RecordEdge> + '_ {
        self.recorder.edges()
    }

    /// 計画を当てる前に: それが、録っている曲を止める・動かす・別の文書にするものなら、録音はここで終わる。
    pub(crate) fn record_adopting(&mut self, plan: &RenderPlan) {
        let position = self.transport.position_at(self.frame);
        let position = position.map_or(Beats::ZERO, BeatPosition::beats);
        let latency = plan.latency_frames();
        if plan.sample_rate() == self.rate {
            let next = (plan.generation(), Applied::of(plan.transport()));
            self.recorder.adopt(next, self.frame, position, latency);
        } else {
            self.recorder
                .end(TakeEnd::OutputLost, self.frame, position, latency);
        }
    }

    /// 次に書くフレームにある、録音の境を起こす。
    pub(crate) fn record_due(&mut self, plan: &RenderPlan, wrapped: Option<(Beats, Beats)>) {
        let latency = plan.latency_frames();
        if self.recorder.is_given_up() {
            let position = self.transport.position_at(self.frame);
            let position = position.map_or(Beats::ZERO, BeatPosition::beats);
            self.recorder
                .end(TakeEnd::Asked, self.frame, position, latency);
        }
        let Some(timeline) = self.transport.timeline() else {
            return;
        };
        let at = self.record_at(plan, timeline, wrapped);
        self.recorder
            .due(&at, plan.generation(), self.transport.applied());
    }

    /// 次に書くフレームの、録音の境を決めるもの。
    pub(crate) fn record_at<'a>(
        &self,
        plan: &'a RenderPlan,
        timeline: &Timeline,
        wrapped: Option<(Beats, Beats)>,
    ) -> At<'a> {
        At {
            frame: self.frame,
            position: timeline.beats_at(self.frame),
            next: timeline.beats_at(self.frame.saturating_add(1)),
            wrapped: wrapped.and_then(|(start, by)| {
                BeatRange::new(start, Beats::from_ticks(start.ticks() + by.ticks())).ok()
            }),
            looped: plan.transport().loop_range,
            meter: plan.time().meter(),
            latency: plan.latency_frames(),
        }
    }
}
