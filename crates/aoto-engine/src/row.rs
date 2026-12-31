//! 起動した行 (シーン) の時計と、行のフォローアクション ([`aoto_core::SceneFollow`])。
//!
//! # 契約
//!
//! - **行の時計は、エンジンに 1 つ。** `scene-launch` で始まり、頭は曲の起動の境界 (クリップごとの境界ではない: 最初に鳴ったクリップの頭とも
//!   限らない)。ループの折り返し、頭出し、止まっているときの起動は、クリップの頭 ([`crate::launch`]) と同じに動く。
//! - **行が移ると、クリップを置けるすべてのトラックが、同じフレームで、移った先のクリップを頭から鳴らす。** 手で替えたトラックも、
//!   止めたトラックも、曲を鳴らしているトラックも。空のスロットは、曲の設定に従う (止めるか、そのまま)。
//! - **同じフレームでは、利用者の依頼 > 行 > クリップ。** 依頼が起きるトラックは、行が移っても、その依頼のものを鳴らす。
//!   行の起動の一部で、まだ境界を待っている依頼だけは別: 行が先に移れば、もう起きない。
//! - **起動したクリップが 1 つも鳴っていなくなったら (止まるか、曲に戻ったら)、行も終わる。** 行の起動の一部がまだ待っていれば、終わらない。
//! - **くじは、種・起動の世代・その起動で何度めかだけで決まる** ([`aoto_core::follow::draw_row`])。クリップのくじは、行が移るごとに、
//!   違うところから引く ([`steps_of`])。

use aoto_core::follow::{draw_row, follow, Followed};
use aoto_core::{Beats, ClipOrigin, LaunchQuantize, SampleFrame, SceneId};

use crate::launch::{Mark, Now};
use crate::plan::{counted_after_turn, counted_from, PlannedRow, Rows};
use crate::timeline::Timeline;
use aoto_core::Meter;

/// 進んでいる行。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Row {
    /// 起動の世代 ([`aoto_core::RowRequest::launch`])。
    pub launch: u64,
    /// いまのシーン。
    pub scene: SceneId,
    pub origin: ClipOrigin,
    /// 小節を数える拍子のある、曲の拍 ([`crate::launch::Active::counted`] と同じ)。
    pub counted: Beats,
    /// この起動で起きた、行のフォローアクションの数。
    pub step: u64,
    /// 行の頭から、ここまでのフォローアクションは、もう済んでいる。
    pub done: Beats,
}

/// 行が移った。すべてのトラックが、同じフレームで従う。
#[derive(Debug, Clone, Copy)]
pub(crate) struct RowMove {
    pub(crate) launch: u64,
    /// 移った先のシーンの位置 (0 始まり)。止まるなら `None`。
    pub(crate) place: Option<usize>,
    pub(crate) origin: ClipOrigin,
    pub(crate) step: u64,
}

/// 行の状態。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct RowClock {
    pub active: Option<Row>,
    /// 待っている行の依頼と、始まる拍。
    pub queued: Option<Mark>,
    /// 次のフォローアクションが起きるところ (行の頭から)。
    pub next: Option<Beats>,
}

/// 行の `step` 度めのあとに始まったクリップの、フォローアクションの数えはじめ。行に戻るたびに同じくじを引かないように、離しておく。
pub(crate) const fn steps_of(step: u64) -> u64 {
    step << 32
}

impl RowClock {
    pub(crate) const fn is_waiting(&self) -> bool {
        self.queued.is_some() || self.next.is_some()
    }

    fn plan_ahead(&mut self, rows: &Rows, position: Beats) {
        self.next = self.active.and_then(|own| {
            let follow = rows.find(own.scene)?.1.follow.as_ref()?;
            let every = follow.every(own.counted).ticks();
            let elapsed = own.origin.elapsed(position).ticks();
            let from = own.done.ticks().saturating_add(1).max(elapsed);
            Some(Beats::from_ticks(
                from.div_ceil(every).saturating_mul(every),
            ))
        });
    }

    fn fire(&mut self, entry: &PlannedRow, beat: Beats, position: Beats) {
        let origin = ClipOrigin::at(beat);
        self.queued = None;
        self.active = entry.scene.map(|scene| Row {
            launch: entry.launch,
            scene,
            origin,
            counted: beat,
            step: 0,
            done: origin.elapsed(position),
        });
    }

    fn aim(&mut self, rows: &Rows, position: Beats, meter: &Meter) {
        if let Some(queued) = &mut self.queued {
            let mut requests = rows.requests.iter();
            let grid = requests.find(|entry| entry.launch == queued.launch);
            let grid = grid.map(|entry| entry.quantize.grid());
            queued.beat = grid.map_or(position, |grid| meter.at_or_after(grid, position));
        }
    }

    /// まだ当てていない依頼を順に当てる ([`crate::launch::Lane::adopt`] と同じ決まり)。`going` は、前の計画で起動したものを、
    /// この計画の依頼をすべて当てても、そのまま鳴らし続けているトラックがあるか。
    pub(crate) fn adopt(&mut self, rows: &Rows, applied: u64, now: &Now<'_>, going: bool) {
        if let Some(own) = self.active.as_mut().filter(|_| now.sought) {
            own.origin = ClipOrigin::SONG_START;
            own.counted = Beats::ZERO;
            own.done = own.origin.elapsed(now.position);
        }
        // いまのシーンが消えたら (消えて、戻っていても)、終わる。
        self.active = self.active.filter(|own| {
            let scene = rows.find(own.scene);
            scene.is_some_and(|(_, scene)| scene.returned <= applied)
        });
        self.queued = self.queued.filter(|queued| {
            let mut requests = rows.requests.iter();
            requests.any(|entry| entry.launch == queued.launch && entry.scene.is_some())
        });
        for entry in rows.requests.iter().filter(|own| own.launch > applied) {
            if entry.ends {
                self.active = self.active.filter(|_| going);
                continue;
            }
            let late = now.missed((entry.quantize, entry.pressed));
            if entry.quantize == LaunchQuantize::None {
                let origin = if entry.seeks < now.seeks {
                    Beats::ZERO
                } else {
                    now.launch_beat
                };
                self.fire(entry, origin, now.position);
            } else if let Some(beat) = late.filter(|_| entry.scene.is_some()) {
                self.fire(entry, beat, now.position);
            } else {
                self.queued = entry.scene.map(|_| Mark {
                    launch: entry.launch,
                    beat: now.position,
                });
            }
        }
        self.aim(rows, now.position, now.meter);
        self.plan_ahead(rows, now.position);
    }

    /// [`crate::launch::Lane::due`] と同じフレームで起きるもの。待っている行が始まるか、フォローアクションが起きる。
    /// 移ったか止まったなら、トラックに伝えるもの。
    pub(crate) fn due(
        &mut self,
        rows: &Rows,
        seed: u32,
        (position, before): (Beats, Beats),
        wrapped: Option<Beats>,
    ) -> Option<RowMove> {
        let queued = self.queued.and_then(|queued| {
            let beat = wrapped.or((queued.beat < before).then_some(queued.beat))?;
            Some((queued.launch, beat))
        });
        if let Some((launch, beat)) = queued {
            self.queued = None;
            let mut requests = rows.requests.iter();
            if let Some(entry) = requests.find(|entry| entry.launch == launch) {
                self.fire(entry, beat, position);
            }
            self.plan_ahead(rows, position);
            return None;
        }
        let (own, next) = (self.active?, self.next?);
        let beat = own.origin.after(next);
        if beat >= ClipOrigin::at(before).ticks() {
            return None;
        }
        self.next = None;
        let (place, scene) = rows.find(own.scene)?;
        let planned = scene.follow.as_ref()?;
        let draw = draw_row(seed, own.launch, own.step);
        let deed = planned.action.choose(draw).common();
        let to = follow(deed, place, &scene.group, draw, |id| Some(rows.find(id)?.0));
        let step = own.step.saturating_add(1);
        let origin = ClipOrigin::from_ticks(beat);
        let place = match to {
            Followed::Stay => {
                self.active = Some(Row {
                    step,
                    done: next,
                    ..own
                });
                self.plan_ahead(rows, position);
                return None;
            }
            Followed::Stop => None,
            Followed::Start(place) => Some(place),
        };
        let target = place.and_then(|place| rows.scenes.get(place));
        self.active = target.map(|scene| Row {
            scene: scene.id,
            origin,
            counted: counted_from(origin, position),
            step,
            done: Beats::ZERO,
            ..own
        });
        self.plan_ahead(rows, position);
        Some(RowMove {
            launch: own.launch,
            place,
            origin,
            step,
        })
    }

    /// 起動したものが、もう 1 つも鳴っていない。
    pub(crate) const fn end(&mut self) {
        self.active = None;
        self.next = None;
    }

    pub(crate) fn wrap(&mut self, rows: &Rows, by: Beats, start: Beats) {
        if let Some(own) = &mut self.active {
            own.origin = own.origin.moved_back(by);
            if let Some(counted) = counted_after_turn(own.origin, start) {
                own.counted = counted;
                self.plan_ahead(rows, start);
            }
        }
    }

    pub(crate) fn align(&mut self, rows: &Rows, from: Beats, to: Beats, meter: &Meter) {
        if let Some(own) = &mut self.active {
            if own.origin == ClipOrigin::at(from) {
                own.origin = ClipOrigin::at(to);
                own.counted = to;
            }
            own.done = own.done.min(own.origin.elapsed(to));
        }
        self.aim(rows, to, meter);
        self.plan_ahead(rows, to);
    }

    /// 曲が行の頭より前に戻っていたら、間隔の中の位置を変えずに、頭を前へ移す ([`crate::launch::Lane::rewind`])。
    pub(crate) fn rewind(&mut self, rows: &Rows, position: Beats, next: Beats) {
        let Some(own) = &mut self.active else {
            return;
        };
        if own.origin < ClipOrigin::at(next) {
            return;
        }
        let every = rows
            .find(own.scene)
            .and_then(|(_, scene)| scene.follow.as_ref());
        let every = every.map_or(1, |follow| follow.every(own.counted).ticks().max(1));
        let ahead = u64::try_from(own.origin.after(Beats::ZERO)).unwrap_or(0);
        let laps = ahead.saturating_sub(position.ticks()).div_ceil(every);
        let by = Beats::from_ticks(laps.saturating_mul(every));
        own.origin = own.origin.moved_back(by);
        own.done = own.done.min(own.origin.elapsed(position));
        self.plan_ahead(rows, position);
    }

    pub(crate) fn next_frame(&self, timeline: &Timeline) -> Option<SampleFrame> {
        let step = self.active.zip(self.next);
        let step = step.map(|(own, next)| own.origin.after(next));
        let step = step.map(|tick| Beats::from_ticks(u64::try_from(tick).unwrap_or(0)));
        let queued = self.queued.map(|queued| queued.beat);
        let beat = queued.into_iter().chain(step).min()?;
        Some(timeline.frame_at(beat))
    }

    /// [`crate::launch::Launches::to_words`] の、行のぶん。
    pub(crate) fn to_words(self) -> [u64; ROW_WORDS] {
        let [launch, scene, origin, counted, step, done] = self.active.map_or([0; 6], |own| {
            [
                own.launch,
                own.scene.get(),
                own.origin.ticks().cast_unsigned(),
                own.counted.ticks(),
                own.step,
                own.done.ticks(),
            ]
        });
        let [waiting, target] = self
            .queued
            .map_or([0; 2], |queued| [queued.launch, queued.beat.ticks()]);
        // 次の拍は 0 にならない (間隔は 1 拍から)。
        let next = self.next.map_or(0, Beats::ticks);
        [
            launch, scene, origin, counted, step, done, next, waiting, target,
        ]
    }

    pub(crate) fn from_words(words: [u64; ROW_WORDS]) -> Self {
        let [launch, scene, origin, counted, step, done, next, waiting, target] = words;
        Self {
            active: (launch != 0).then(|| Row {
                launch,
                scene: SceneId::from_number(scene),
                origin: ClipOrigin::from_ticks(origin.cast_signed()),
                counted: Beats::from_ticks(counted),
                step,
                done: Beats::from_ticks(done),
            }),
            queued: (waiting != 0).then(|| Mark {
                launch: waiting,
                beat: Beats::from_ticks(target),
            }),
            next: (next != 0).then(|| Beats::from_ticks(next)),
        }
    }

    pub(crate) fn report(&self) -> aoto_core::RowReport {
        aoto_core::RowReport {
            active: self.active.map(|own| aoto_core::ActiveRow {
                launch: own.launch,
                scene: own.scene,
                origin: own.origin,
                next: self.next,
                stepped: own.step > 0,
            }),
            queued: self.queued.map(|queued| (queued.launch, queued.beat)),
        }
    }
}

pub(crate) const ROW_WORDS: usize = 9;
