//! 曲の次の境界が、どのフレームに来るかを知らせる。
//!
//! 頼む人 ([`Engine::listen_for`]) が格子を言うと、次にその境界が来たフレームで、1 度だけ答える ([`Engine::reached`])。
//! 曲の外で鳴るものを、曲の拍で始めるため。だれが何に使うかは、エンジンは知らない。
//!
//! - **境界は、起動と同じ。** 同じ格子を待つ起動を、同じフレームで頼んだときに、それが起きるフレーム ([`crate::launch`])。境界の前に曲の
//!   ループが折り返したら、そこで起きる。頭出しやテンポの変化で境界が動いても、そのとき数え直す: 覚えておくのは、格子だけ。
//! - **早めに知らせることもできる** ([`Call::ahead`])。拍より前から鳴り始めるもののため。時計の写しを、曲と同じ道で、その長さだけ先へ進めて、そこで
//!   境界を探す ([`Scout`])。だから、途中のテンポの変化もループの折り返しもカウントインの終わりも、曲が実際に通るとおりになる。境界がそれより近ければ、次の境界。
//! - 曲が止まっているあいだと、カウントインを数えているあいだは、来ない。頼みは残る。
//! - **音は変わらない。** 境界のフレームで、書く区間を切るだけ。エンジンの出力は、区間の切り方によらない。録音・演奏の印・弾いた鍵の印にも
//!   出ない。
//!
//! 確保しない。頼まれていなければ、分岐のほかに何もしない。

use aoto_core::{BeatRange, Beats, Grid, SampleFrame};

use crate::plan::RenderPlan;
use crate::transport::{Jump, Transport};
use crate::Engine;

/// 何を待つか。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Call {
    pub grid: Grid,
    /// 境界の何フレーム前に答えるか。0 なら、境界のフレーム。
    pub ahead: u64,
}

impl From<Grid> for Call {
    fn from(grid: Grid) -> Self {
        Self { grid, ahead: 0 }
    }
}

/// 頼まれた境界が来たところ。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Reached {
    /// 最後の `render` が書いたブロックの、頭から何フレームめか (0 始まり)。境界は、ここから [`Call::ahead`] フレーム先。
    pub offset: usize,
    /// 境界の、曲の拍。
    pub beat: Beats,
}

/// 頼みと、その答え。
#[derive(Debug, Default)]
pub(crate) struct Listener {
    call: Option<Call>,
    reached: Option<Reached>,
}

impl Listener {
    pub(crate) const fn new() -> Self {
        Self {
            call: None,
            reached: None,
        }
    }

    pub(crate) const fn is_listening(&self) -> bool {
        self.call.is_some()
    }

    pub(crate) const fn forget(&mut self) {
        self.reached = None;
    }
}

/// 曲の時計の写しを、先へ進めたもの。元の時計には触らない。確保しない。
struct Scout {
    transport: Transport,
    frame: SampleFrame,
    /// `frame` でループを折り返した。
    wrapped: bool,
}

impl Scout {
    /// 次に書くフレームが `frame` の時計 `transport` から、`ahead` フレーム先。手間は、そのあいだに起きることの数ぶん。
    fn ahead(plan: &RenderPlan, transport: &Transport, frame: SampleFrame, ahead: u64) -> Self {
        let mut scout = Self {
            transport: transport.clone(),
            frame,
            wrapped: false,
        };
        scout.arrive(plan);
        let mut left = ahead;
        while left > 0 {
            let run = scout.run(plan, left).max(1);
            scout.frame = scout.frame.saturating_add(run);
            left = left.saturating_sub(run);
            scout.arrive(plan);
        }
        scout
    }

    /// いまのフレームの頭で起きることを、エンジンと同じ順で済ませる。
    fn arrive(&mut self, plan: &RenderPlan) {
        let (time, frame) = (plan.time(), self.frame);
        self.transport.cross(time, frame);
        self.wrapped = false;
        for _ in 0..2 {
            match self.transport.due(plan.transport(), time, frame) {
                Some(Jump::Wrapped { .. }) => self.wrapped = true,
                Some(Jump::Rolled | Jump::Aligned { .. }) => {}
                None => break,
            }
        }
    }

    /// 何も起きずに進めるフレーム数 (`limit` まで)。
    fn run(&self, plan: &RenderPlan, limit: u64) -> u64 {
        let (transport, time) = (plan.transport(), plan.time());
        self.transport.run(transport, time, self.frame, limit)
    }

    /// いまのフレームに、格子 `grid` の境界があれば、その拍。曲が動いていなければ、ない。
    fn boundary(&self, plan: &RenderPlan, grid: Grid, wrapped: bool) -> Option<Beats> {
        let timeline = self.transport.timeline()?;
        let position = timeline.beats_at(self.frame);
        let beat = if wrapped {
            position
        } else {
            plan.time().meter().at_or_after(grid, position)
        };
        (beat < timeline.beats_at(self.frame.saturating_add(1))).then_some(beat)
    }
}

impl Engine {
    /// `call` の次の境界を、次の `render` から待つ。`None` なら、待つのをやめる。待っているあいだに何度頼んでも、同じ。
    pub const fn listen_for(&mut self, call: Option<Call>) {
        self.listener.call = call;
    }

    /// 頼まれた境界が、最後の `render` のあいだに来ていれば、そこ。来たら、頼みはなくなる。
    #[must_use]
    pub const fn reached(&self) -> Option<Reached> {
        self.listener.reached
    }

    /// いま頼めば、どの拍の境界になるか。境界より前で曲のループが終わるなら、ループの頭。
    /// カウントインを数えていれば、曲が動き出すところから数える。曲が止まっていれば `None`。
    #[must_use]
    pub fn boundary_ahead(&self, plan: &RenderPlan, call: Call) -> Option<Beats> {
        if !self.transport.is_rolling() && !self.transport.is_counting_in() {
            return None;
        }
        let scout = Scout::ahead(plan, &self.transport, self.frame, call.ahead);
        let position = scout.transport.position_at(scout.frame)?.beats();
        if scout.wrapped {
            return Some(position);
        }
        let beat = plan.time().meter().at_or_after(call.grid, position);
        let range = plan.transport().loop_range;
        let wraps = range.filter(|range| position < range.end() && range.end() <= beat);
        Some(wraps.map_or(beat, BeatRange::start))
    }

    /// 次に書くフレームで起きることが、すべて済んだ。ブロックの頭から `offset` フレームめ。`wrapped` は、そこで折り返したか。
    pub(crate) fn listen(&mut self, plan: &RenderPlan, offset: usize, wrapped: bool) {
        let Some(Call { grid, ahead }) = self.listener.call else {
            return;
        };
        let scout = Scout::ahead(plan, &self.transport, self.frame, ahead);
        let wrapped = scout.wrapped || (ahead == 0 && wrapped);
        if let Some(beat) = scout.boundary(plan, grid, wrapped) {
            self.listener = Listener {
                call: None,
                reached: Some(Reached { offset, beat }),
            };
        }
    }

    /// 頼まれた境界を、次に見るまでのフレーム数 (1 以上)。時計の写しに何か起きるところでも見る。`self.frame` は、もう見てある。
    fn frames_to_look(&self, plan: &RenderPlan) -> Option<u64> {
        let Call { grid, ahead } = self.listener.call?;
        let scout = Scout::ahead(plan, &self.transport, self.frame, ahead);
        let boundary = scout.transport.timeline().and_then(|timeline| {
            let from = timeline.beats_at(scout.frame.saturating_add(1));
            let beat = plan.time().meter().at_or_after(grid, from);
            timeline.frame_at(beat).frames_since(scout.frame)
        });
        let run = scout.run(plan, u64::MAX);
        Some(boundary.map_or(run, |boundary| run.min(boundary)).max(1))
    }

    /// 次に起動・停止・フォローアクション・録音の境・頼まれた境界が起きるまでのフレーム数。曲が止まっているか、待っているものがなければ `None`。
    pub(crate) fn frames_to_launch(&self, plan: &RenderPlan) -> Option<u64> {
        let listened = self.frames_to_look(plan);
        let Some(timeline) = self.transport.timeline() else {
            return listened;
        };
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
        let next = waiting.chain(edge).chain(jotting).min();
        let next = next.map(|next| next.frames_since(self.frame).unwrap_or(0).max(1));
        next.into_iter().chain(listened).min()
    }
}
