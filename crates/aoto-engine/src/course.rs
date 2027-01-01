//! 曲の進み方 ([`Course`]): いまの時計と、途中で変わるテンポ。前に鳴り始めた音が、いつ、どんなテンポで鳴り始めたかを答える。
//!
//! 時計 ([`Timeline`]) が知っているのは、最後にテンポが変わってからだけ。その前に鳴り始めた音を、いまのテンポがずっと続いていたものとして
//! 数えると、途中から鳴らしたときだけ、音の進み方がずれる。

use aoto_core::{Beats, SampleFrame, Tempo, TICKS_PER_BEAT};

use crate::timeline::Timeline;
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
        Onset {
            age: Some(age),
            paced: self.paced(since),
        }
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

impl Engine {
    /// 曲の時計のテンポを、発音の側にも伝える。同じ中身の計画を、いま受け取ったときと同じになる。
    pub(super) fn follow_tempo(&mut self) {
        if let Some(timeline) = self.transport.timeline() {
            self.tuning.set_tempo(timeline.bpm().get());
        }
    }
}
