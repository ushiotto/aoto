//! 曲が、何ミリ秒で何 tick 進むか ([`Pace`])。
//!
//! 途中でテンポの変わらない曲では、比例するだけ。変わる曲では、いる拍から、変化と曲のループをたどる。

use aoto_core::{Beats, Project, Tempo, TICKS_PER_BEAT};

/// 1 秒のミリ秒。
const SECOND_MS: f64 = 1_000.0;

/// 曲の進み方。
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Pace {
    /// どこでも同じ: 1 ミリ秒に進む tick。
    Steady(f64),
    /// 途中で変わる。
    Changing(Changing),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Changing {
    tempo: Tempo,
    /// 折り返す範囲 (tick)。終わりは、頭より後ろ。
    turns: Option<(i64, i64)>,
}

/// 曲の拍を、差を取れる数で。
fn signed(ticks: u64) -> i64 {
    i64::try_from(ticks).unwrap_or(i64::MAX)
}

/// 負でない tick を、いちばん近い整数で。
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "f64 から u64 への変換は、範囲の外なら端になる。負にはならない"
)]
fn whole(ticks: f64) -> u64 {
    ticks.round() as u64
}

impl Pace {
    /// `project` の曲の、いまの進み方。
    pub(crate) fn of(project: &Project) -> Self {
        let turns = project.transport.loop_range.active();
        let turns = turns.map(|own| (own.start(), own.end()));
        Self::new(project.time().tempo(), turns)
    }

    pub(crate) fn new(tempo: &Tempo, turns: Option<(Beats, Beats)>) -> Self {
        if tempo.is_constant() {
            let bpm = tempo.at(Beats::ZERO).get();
            return Self::Steady(bpm / 60_000.0 * TICKS_PER_BEAT as f64);
        }
        let turns = turns.map(|(start, end)| (signed(start.ticks()), signed(end.ticks())));
        Self::Changing(Changing {
            tempo: tempo.clone(),
            turns: turns.filter(|(start, end)| start < end),
        })
    }

    /// 拍 `from` から `ms` ミリ秒のあいだに進む tick。
    pub(crate) fn after(&self, from: Beats, ms: f64) -> u64 {
        match self {
            Self::Steady(rate) => whole(ms * rate),
            Self::Changing(own) => whole(own.after(signed(from.ticks()), ms)),
        }
    }

    /// 拍 `to` へ来るまでの `ms` ミリ秒に進んだ tick。ループを折り返した直後でも、曲をそのままさかのぼる: どちらから来たのかは、
    /// 位置からは分からない。数え始めより前の、報告 1 回のあいだにしか使わない。
    pub(crate) fn before(&self, to: Beats, ms: f64) -> u64 {
        match self {
            Self::Steady(rate) => whole(ms * rate),
            Self::Changing(own) => whole(-own.straight(signed(to.ticks()), -ms)),
        }
    }

    /// 拍 `from` から `ticks` 進むのにかかるミリ秒。
    pub(crate) fn ms(&self, from: Beats, ticks: u64) -> f64 {
        match self {
            Self::Steady(rate) => ticks as f64 / rate,
            Self::Changing(own) => own.ms(signed(from.ticks()), signed(ticks)),
        }
    }

    /// 拍 `to` へ来るまでの `ticks` にかかったミリ秒。[`Self::before`] と同じく、そのままさかのぼる。
    pub(crate) fn ms_before(&self, to: Beats, ticks: u64) -> f64 {
        match self {
            Self::Steady(rate) => ticks as f64 / rate,
            Self::Changing(own) => {
                let (to, ticks) = (signed(to.ticks()), signed(ticks));
                own.straight_ms(to.saturating_sub(ticks), ticks)
            }
        }
    }

    /// 拍 `from` から `ticks` 進んだところの拍。どこでも同じ曲では、位置は使わない。
    pub(crate) fn place(&self, from: Beats, ticks: u64) -> Beats {
        let straight = from.saturating_add(Beats::from_ticks(ticks));
        let Self::Changing(own) = self else {
            return straight;
        };
        let (from, to) = (signed(from.ticks()), signed(straight.ticks()));
        let turned = own.turns.filter(|(_, end)| from < *end && to >= *end);
        turned.map_or(straight, |(start, end)| {
            let over = (to - end) % (end - start);
            Beats::from_ticks(u64::try_from(start + over).unwrap_or(0))
        })
    }
}

impl Changing {
    /// 折り返さずに、`from` から `ms` ミリ秒 (負なら、さかのぼる) で進む tick。
    fn straight(&self, from: i64, ms: f64) -> f64 {
        let beats = self.tempo.beats_in(from, ms / SECOND_MS);
        beats.unwrap_or_default() * TICKS_PER_BEAT as f64
    }

    /// 折り返さずに、`from` から `ticks` 進むのにかかるミリ秒。
    fn straight_ms(&self, from: i64, ticks: i64) -> f64 {
        let seconds = self.tempo.seconds_in(from, ticks);
        seconds.unwrap_or_default() * SECOND_MS
    }

    fn after(&self, from: i64, ms: f64) -> f64 {
        let Some((start, end)) = self.turns.filter(|(_, end)| from < *end) else {
            return self.straight(from, ms);
        };
        let rest = ms - self.straight_ms(from, end - from);
        if rest < 0.0 {
            return self.straight(from, ms);
        }
        let lap = self.straight_ms(start, end - start);
        let (laps, rest) = ((rest / lap).floor(), rest % lap);
        (end - from) as f64 + laps * (end - start) as f64 + self.straight(start, rest)
    }

    fn ms(&self, from: i64, ticks: i64) -> f64 {
        let Some((start, end)) = self.turns.filter(|(_, end)| from < *end) else {
            return self.straight_ms(from, ticks);
        };
        let over = ticks - (end - from);
        if over < 0 {
            return self.straight_ms(from, ticks);
        }
        let length = end - start;
        self.straight_ms(from, end - from)
            + (over / length) as f64 * self.straight_ms(start, length)
            + self.straight_ms(start, over % length)
    }
}
