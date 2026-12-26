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

use aoto_core::{BeatRange, Beats, Grid, RecordEdge, SampleFrame, TakeEnd, TimeSignature};

use crate::timeline::Timeline;
use crate::transport::Applied;

/// 1 度の `render` で出せる印の数。いちばん短いループ (0.25 拍) を、いちばん速いテンポと低いレートで回しても、
/// 4096 フレームのブロックで足りる。
pub const MAX_EDGES: usize = 128;

/// 録音の頼み。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RecordOrder {
    /// 頼んだときの、開始・頭出し・停止の世代。これより古い計画を見て、「止まった」と取り違えないため。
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
pub(crate) struct At {
    pub(crate) frame: SampleFrame,
    /// フレームの頭の拍と、次のフレームの頭の拍。
    pub(crate) position: Beats,
    pub(crate) next: Beats,
    /// このフレームで折り返したなら、範囲。
    pub(crate) wrapped: Option<BeatRange>,
    /// 入っているループの範囲。
    pub(crate) looped: Option<BeatRange>,
    pub(crate) signature: TimeSignature,
    pub(crate) latency: u32,
}

/// 録音の状態。エンジンに 1 つ。
#[derive(Debug)]
pub(crate) struct Recorder {
    order: Option<RecordOrder>,
    /// 録っている周が始まったフレーム。録っていなければ `None`。
    opened: Option<SampleFrame>,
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

    fn push(&mut self, edge: RecordEdge) {
        // 決めた数を超えて足すと、確保してしまう。
        if self.edges.len() < MAX_EDGES {
            self.edges.push(edge);
        }
        if edge.end.is_some() {
            self.order = None;
            self.opened = None;
        } else if edge.opened.is_some() {
            self.opened = Some(edge.frame);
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

    /// 計画を受け取った。それが、頼まれたあとで曲を止めた・動かしたものなら、そこで終わる。
    pub(crate) fn adopt(
        &mut self,
        applied: Applied,
        frame: SampleFrame,
        position: Beats,
        latency: u32,
    ) {
        let Some(order) = &mut self.order else {
            return;
        };
        if applied.stops > order.stops {
            self.end(TakeEnd::TransportStopped, frame, position, latency);
        } else if applied.seeks > order.seeks {
            order.seeks = applied.seeks;
            if self.started {
                self.end(TakeEnd::Moved, frame, position, latency);
            }
        }
    }

    /// まだ録っていない録音を、やめるよう頼まれたか (曲が動いていなくても、終わる)。
    pub(crate) const fn is_given_up(&self) -> bool {
        self.order.is_some() && self.stopping && self.opened.is_none()
    }

    /// 曲が動いているフレームの頭で、そこにある境を起こす。
    pub(crate) fn due(&mut self, at: &At, applied: Applied) {
        let Some(order) = self.order else {
            return;
        };
        if applied.starts < order.starts {
            return;
        }
        // 折り返したフレームの頭の拍は範囲の頭より前にありうるので、範囲の頭として扱う。
        let position = at.wrapped.map_or(at.position, BeatRange::start);
        let mut edge = RecordEdge {
            frame: at.frame,
            latency: at.latency,
            closed: None,
            complete: false,
            opened: None,
            end: None,
        };
        if let Some(opened) = self.opened {
            let boundary = order.stop.at_or_after(position, at.signature);
            let turned = match (at.wrapped, order.punch) {
                (Some(range), _) => Some(range.end()),
                (None, Some(window)) if window.end() < at.next => Some(window.end()),
                (None, _) => None,
            };
            let asked = self.stopping && opened != at.frame && boundary < at.next;
            edge.closed = turned.or(asked.then_some(boundary));
            if edge.closed.is_none() {
                return;
            }
            edge.complete = turned.is_some() && self.whole;
            let comes_back =
                at.wrapped.is_some() || at.looped.is_some_and(|range| at.position < range.end());
            edge.end = if self.stopping {
                Some(TakeEnd::Asked)
            } else {
                (!comes_back).then_some(TakeEnd::PunchedOut)
            };
        }
        if edge.end.is_none() {
            edge.opened = match order.punch {
                Some(window) => (window.start() < at.next && at.next <= window.end())
                    .then(|| window.start().max(position)),
                None if at.wrapped.is_some() => Some(position),
                None => {
                    let boundary = order.start.at_or_after(position, at.signature);
                    (boundary < at.next).then_some(boundary)
                }
            };
        }
        if let Some(beat) = edge.opened {
            self.whole = at.wrapped.is_some()
                || order.punch.is_some_and(|window| window.start() == beat)
                || at.looped.is_some_and(|range| range.start() == beat);
        }
        if edge.closed.is_some() || edge.opened.is_some() {
            self.push(edge);
        }
    }

    /// 次の境が来るフレーム。`frame` の境は、もう起こしてある。
    pub(crate) fn next_frame(
        &self,
        timeline: &Timeline,
        frame: SampleFrame,
        signature: TimeSignature,
    ) -> Option<SampleFrame> {
        let order = self.order?;
        let from = timeline.beats_at(frame.saturating_add(1));
        let beat = match (self.opened, order.punch) {
            (None, Some(window)) => Some(window.start()),
            (None, None) => Some(order.start.at_or_after(from, signature)),
            (Some(_), window) => {
                let boundary = order.stop.at_or_after(from, signature);
                let boundary = self.stopping.then_some(boundary);
                let end = window.map(BeatRange::end);
                boundary.into_iter().chain(end).min()
            }
        };
        beat.map(|beat| timeline.frame_at(beat))
            .filter(|next| *next > frame)
    }
}
