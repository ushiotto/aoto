//! 曲の進み方 ([`Course`]): いまの時計と、途中で変わるテンポ。前に鳴り始めた音が、いつ、どんなテンポで鳴り始めたかを答える。
//!
//! 時計 ([`Timeline`]) が知っているのは、最後にテンポが変わってからだけ。その前に鳴り始めた音を、いまのテンポがずっと続いていたものとして
//! 数えると、途中から鳴らしたときだけ、音の進み方がずれる。

use aoto_core::{BeatPosition, Beats, Bpm, SampleFrame, SampleRate, Tempo, TICKS_PER_BEAT};

use crate::plan::RenderPlan;
use crate::stream::signed;
use crate::timeline::Timeline;
use crate::transport::Lead;
use crate::voices::{Onset, Paced};
use crate::Engine;

#[derive(Debug, Clone, Copy)]
pub(crate) struct Course<'a> {
    pub(crate) clock: &'a Timeline,
    /// 途中で変わる曲を、曲の時計で鳴らしているときだけ。
    tempo: Option<&'a Tempo>,
}

impl<'a> Course<'a> {
    /// テンポ `tempo` の曲。
    pub(crate) fn of(clock: &'a Timeline, tempo: &'a Tempo) -> Self {
        let tempo = Some(tempo).filter(|tempo| !tempo.is_constant());
        Self { clock, tempo }
    }

    /// 曲が止まっているときの時計: いまのテンポのまま進む。
    pub(crate) const fn free(clock: &'a Timeline) -> Self {
        Self { clock, tempo: None }
    }

    /// 曲の上の tick `since` (曲の頭より前なら負) のテンポ。
    pub(crate) fn paced(&self, since: i64) -> Paced {
        let at = Beats::from_ticks(u64::try_from(since).unwrap_or(0));
        self.tempo
            .map_or(Paced::NOW, |tempo| Paced::at(tempo.at(at)))
    }

    /// 曲の上の tick `since` で鳴り始めた音の、フレーム `frame` の頭で見た鳴り始め。
    pub(crate) fn onset(&self, since: i64, frame: SampleFrame) -> Onset {
        let changing = self
            .tempo
            .and_then(|tempo| tempo.frames_between(since, self.clock.plain(), frame));
        let age = changing.unwrap_or_else(|| self.clock.frames_since_tick(since, frame));
        let now = signed(self.clock.beats_at(frame).ticks());
        #[expect(
            clippy::cast_precision_loss,
            reason = "鳴っている音の長さの tick 数は 2^53 よりずっと小さい"
        )]
        let gone = self
            .tempo
            .map(|_| now.saturating_sub(since).max(0) as f64 / TICKS_PER_BEAT as f64);
        Onset {
            age: Some(age),
            gone,
            paced: self.paced(since),
        }
    }

    /// フレーム `frame` の頭から、止まらずに `frames` フレーム進むあいだの拍。
    pub(crate) fn ahead(&self, frame: SampleFrame, frames: u64) -> Beats {
        let changing = self
            .tempo
            .and_then(|tempo| tempo.beats_ahead(self.clock.plain(), frame, frames));
        let until = changing.unwrap_or_else(|| self.clock.beats_at(frame.saturating_add(frames)));
        until
            .checked_sub(self.clock.beats_at(frame))
            .unwrap_or(Beats::ZERO)
    }

    /// ループを折り返したフレーム `frame` の頭から、範囲の頭 `start` までに、曲が進むはずの長さ: そこで始まるものは、このフレームから鳴る。
    /// 途中で変わらない曲では `None`。
    pub(crate) fn reach(&self, start: Beats, frame: SampleFrame) -> Option<Beats> {
        let tempo = self.tempo?;
        let clock = self.clock.plain();
        let within = |ticks: u64| {
            let since = start
                .ticks()
                .checked_sub(ticks)
                .and_then(|at| i64::try_from(at).ok());
            since.is_some_and(|since| tempo.frames_between(since, clock, frame) == Some(0))
        };
        // 1 フレームは、いつも 1 拍より短い。
        let (mut reached, mut beyond) = (0, TICKS_PER_BEAT);
        while beyond - reached > 1 {
            let middle = reached.midpoint(beyond);
            if within(middle) {
                reached = middle;
            } else {
                beyond = middle;
            }
        }
        Some(Beats::from_ticks(reached))
    }
}

/// 曲の上の tick `since` から `now` までの拍から、`counted` 拍 (数え終えたフレームのぶん) を引いた残り。1 フレームに満たない。
///
/// 位置は tick の単位でしか分からないので、1 tick に満たない残りは、位置ではなく丸めの誤差: 0 にする。残すと、拍がフレームの頭
/// ちょうどのときに、頭から鳴らし続けた音と、丸めの向きが変わる。
pub(crate) fn remainder(since: i64, now: Beats, counted: f64) -> f64 {
    let ticks = now.ticks().cast_signed().saturating_sub(since);
    let beats = Beats::from_ticks(ticks.unsigned_abs()).to_f64();
    let rest = if ticks < 0 { -beats } else { beats } - counted;
    if rest.abs() <= Beats::from_ticks(1).to_f64() {
        0.0
    } else {
        rest
    }
}

/// テンポ `bpm` で、1 フレームに進む tick。
pub(crate) fn ticks_at(bpm: Bpm, rate: SampleRate) -> f64 {
    bpm.get() / 60.0 * TICKS_PER_BEAT as f64 / f64::from(rate.hz())
}

/// 計画 `plan` の曲が、拍 `at` から、1 フレームに進む tick。
pub(crate) fn ticks_per_frame(plan: &RenderPlan, at: Beats) -> f64 {
    ticks_at(plan.time().tempo().at(at), plan.sample_rate())
}

/// 1 拍のフレーム数。
pub(crate) fn frames_per_beat(rate: SampleRate, bpm: Bpm) -> f64 {
    60.0 * f64::from(rate.hz()) / bpm.get()
}

impl Engine {
    /// 次に書くフレームで、`plan` の曲が 1 フレームに進む tick。
    pub(super) fn speed(&self, plan: &RenderPlan) -> f64 {
        let at = self.transport.position_at(self.frame);
        ticks_per_frame(plan, at.map_or(Beats::ZERO, BeatPosition::beats))
    }

    /// 曲の時計のテンポを、発音とデバイスの側にも伝える。同じ中身の計画を、いま受け取ったときと同じになる。
    pub(super) fn follow_tempo(&mut self, plan: &RenderPlan) {
        if let Some(bpm) = self.transport.timeline().map(Timeline::bpm) {
            self.set_tempo(plan, bpm);
        }
    }

    /// いまのテンポを `bpm` にする。途中で変わらない曲のデバイスは、計画が持ってきたもので合っている。
    pub(super) fn set_tempo(&mut self, plan: &RenderPlan, bpm: Bpm) {
        self.tuning.set_tempo(bpm.get());
        if !plan.time().tempo().is_constant() {
            let beat = frames_per_beat(self.rate, bpm);
            self.chains
                .iter_mut()
                .for_each(|chain| chain.keep_time(beat));
        }
    }

    /// 曲が途中のテンポの変化を越えたか、`lead` があれば、テンポの違うところへ折り返した。曲に合わせて鳴っている音も、そこから新しい
    /// テンポで続ける。折り返したときは、自分の時計で続くクリップだけ: 曲に置いたものは、このあと入り直す。
    pub(super) fn keep_time(&mut self, plan: &RenderPlan, lead: Option<Lead>) {
        let Some(position) = self.transport.position_at(self.frame) else {
            return;
        };
        let song = position.beats();
        #[expect(clippy::cast_precision_loss, reason = "端数は、上の 53 桁で足りる")]
        let part = position.fraction() as f64 / 2.0_f64.powi(64) * Beats::from_ticks(1).to_f64();
        for (track, route) in plan.tracks().iter().zip(&self.slots.route) {
            let lane = self.slots.lanes.get(*route);
            let pool = self.slots.pools.get_mut(*route);
            let (Some(lane), Some(pool)) = (lane, pool) else {
                continue;
            };
            if lead.is_some() && lane.placed(track).is_some() {
                continue;
            }
            if let Some((_, origin)) = lane.sounding(track) {
                let back = lead.unwrap_or_default().clip;
                let since = origin.elapsed(song).ticks().saturating_sub(back.ticks());
                pool.keep_time(Beats::from_ticks(since).to_f64() + part, &self.tuning);
            }
        }
    }
}
