//! 曲の次の境界が、どのフレームに来るかを知らせる。
//!
//! 頼む人 ([`Engine::listen_for`]) が格子を言うと、次にその境界が来たフレームで、1 度だけ答える ([`Engine::reached`])。
//! 曲の外で鳴るものを、曲の拍で始めるため。だれが何に使うかは、エンジンは知らない。
//!
//! - **境界は、起動と同じ。** 同じ格子を待つ起動を、同じフレームで頼んだときに、それが起きるフレーム ([`crate::launch`])。境界の前に曲の
//!   ループが折り返したら、そこで起きる。頭出しやテンポの変化で境界が動いても、そのとき数え直す: 覚えておくのは、格子だけ。
//! - 曲が止まっているあいだと、カウントインを数えているあいだは、来ない。頼みは残る。
//! - **音は変わらない。** 境界のフレームで、書く区間を切るだけ。エンジンの出力は、区間の切り方によらない。録音・演奏の印・弾いた鍵の印にも
//!   出ない。
//!
//! 確保しない。頼まれていなければ、分岐のほかに何もしない。

use aoto_core::{BeatRange, Beats, Grid, Meter, SampleFrame};

use crate::plan::RenderPlan;
use crate::timeline::Timeline;
use crate::Engine;

/// 頼まれた境界が来たところ。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Reached {
    /// 最後の `render` が書いたブロックの、頭から何フレームめか (0 始まり)。
    pub offset: usize,
    /// 境界の、曲の拍。
    pub beat: Beats,
}

/// 頼みと、その答え。
#[derive(Debug, Default)]
pub(crate) struct Listener {
    grid: Option<Grid>,
    reached: Option<Reached>,
}

impl Listener {
    pub(crate) const fn new() -> Self {
        Self {
            grid: None,
            reached: None,
        }
    }

    pub(crate) const fn is_listening(&self) -> bool {
        self.grid.is_some()
    }

    pub(crate) const fn forget(&mut self) {
        self.reached = None;
    }

    /// 曲が動いているフレーム `frame` の頭で、そこに境界があれば答える。
    fn hear(
        &mut self,
        (timeline, meter): (&Timeline, &Meter),
        (frame, offset): (SampleFrame, usize),
        wrapped: bool,
    ) {
        let Some(grid) = self.grid else {
            return;
        };
        let position = timeline.beats_at(frame);
        let beat = if wrapped {
            position
        } else {
            meter.at_or_after(grid, position)
        };
        if beat < timeline.beats_at(frame.saturating_add(1)) {
            *self = Self {
                grid: None,
                reached: Some(Reached { offset, beat }),
            };
        }
    }

    /// 次の境界が来るフレーム。`frame` の境界は、もう答えてある。
    pub(crate) fn next_frame(
        &self,
        timeline: &Timeline,
        frame: SampleFrame,
        meter: &Meter,
    ) -> Option<SampleFrame> {
        let from = timeline.beats_at(frame.saturating_add(1));
        let beat = meter.at_or_after(self.grid?, from);
        Some(timeline.frame_at(beat)).filter(|next| *next > frame)
    }
}

impl Engine {
    /// 格子 `grid` の次の境界を、次の `render` から待つ。`None` なら、待つのをやめる。待っているあいだに何度頼んでも、同じ。
    pub const fn listen_for(&mut self, grid: Option<Grid>) {
        self.listener.grid = grid;
    }

    /// 頼まれた境界が、最後の `render` のあいだに来ていれば、そこ。来たら、頼みはなくなる。
    #[must_use]
    pub const fn reached(&self) -> Option<Reached> {
        self.listener.reached
    }

    /// いま頼めば、どの拍で起きるか。次に書くフレームがちょうど境界なら、そこ。境界より前で曲のループが終わるなら、ループの頭。
    /// カウントインを数えていれば、曲が動き出すところから数える。曲が止まっていれば `None`。
    #[must_use]
    pub fn boundary_ahead(&self, plan: &RenderPlan, grid: Grid) -> Option<Beats> {
        let position = match self.transport.timeline() {
            Some(timeline) => timeline.beats_at(self.frame),
            None if self.transport.is_counting_in() => self.beat_position()?.beats(),
            None => return None,
        };
        let beat = plan.time().meter().at_or_after(grid, position);
        let range = plan.transport().loop_range;
        let wraps = range.filter(|range| position < range.end() && range.end() <= beat);
        Some(wraps.map_or(beat, BeatRange::start))
    }

    /// 次に書くフレームで起きることが、すべて済んだ。ブロックの頭から `offset` フレームめ。
    pub(crate) fn listen(&mut self, plan: &RenderPlan, offset: usize, wrapped: bool) {
        if let Some(timeline) = self.transport.timeline() {
            let song = (timeline, plan.time().meter());
            self.listener.hear(song, (self.frame, offset), wrapped);
        }
    }

    /// 次に起動・停止・フォローアクション・録音の境・頼まれた境界が起きるまでのフレーム数。曲が止まっているか、待っているものがなければ `None`。
    pub(crate) fn frames_to_launch(&self, plan: &RenderPlan) -> Option<u64> {
        let timeline = self.transport.timeline()?;
        let waiting = self.slots.lanes.iter();
        let waiting = waiting.filter_map(|lane| lane.next_frame(timeline));
        let waiting = waiting.chain(self.slots.row.next_frame(timeline));
        let edge = self
            .recorder
            .next_frame(timeline, self.frame, plan.time().meter());
        let jotting = self
            .jotter
            .boundaries()
            .and_then(|own| own.next_frame(timeline, self.frame, plan.time().meter()));
        let listened = self
            .listener
            .next_frame(timeline, self.frame, plan.time().meter());
        let next = waiting.chain(edge).chain(jotting).chain(listened).min()?;
        Some(next.frames_since(self.frame).unwrap_or(0).max(1))
    }
}
