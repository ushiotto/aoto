//! 時刻から、進んだ長さを数える ([`Count`])。
//!
//! 起動 1 つが鳴っているあいだ ([`super::heard`]) と、演奏を曲に録っているあいだの曲 (`crate::performance`) の、どちらも、これで数える。
//! 決まりは [`super::heard`] の説明にある: テンポで進む区間 ([`Span`]) の並びで持ち、報告が粒より大きく違ったら、新しい報告が正しい。

use aoto_core::Beats;
use aoto_ipc::Heard;

use super::heard::REMEMBERED_MS;
use super::pace::Pace;

/// 数えた長さは、報告と、1 ブロックとこれだけまでは違ってよい (時刻の丸めと、音声スレッドの揺れ)。
const SLACK_MS: u64 = 5;

/// テンポで進む、1 続きの区間。
#[derive(Debug, Clone)]
struct Span {
    /// はじめと、最後に合っていると分かった時刻。
    from: u64,
    to: u64,
    /// ある時刻と、そのときの、クリップの頭から進んだ長さ (tick)。
    anchor: (u64, u64),
    /// そのときの、曲の拍。
    position: Beats,
    pace: Pace,
    /// 前の区間が進んだ長さ: 数え直しても、戻ることはない (戻ると、あとの動きが、前の動きより前になる)。
    least: u64,
}

impl Span {
    /// 報告 `heard` のところだけの区間。
    fn at(heard: &Heard, elapsed: u64, pace: Pace) -> Self {
        Self {
            from: heard.at_ms,
            to: heard.at_ms,
            anchor: (heard.at_ms, elapsed),
            position: heard.position,
            pace,
            least: 0,
        }
    }

    fn elapsed(&self, at: u64) -> u64 {
        let (from, elapsed) = self.anchor;
        let own = if at >= from {
            elapsed.saturating_add(self.pace.after(self.position, (at - from) as f64))
        } else {
            elapsed.saturating_sub(self.pace.before(self.position, (from - at) as f64))
        };
        own.max(self.least)
    }

    /// 長さが `elapsed` ([`Self::elapsed`] の答え) のときの、曲の拍。
    fn place(&self, elapsed: u64) -> Beats {
        let (_, own) = self.anchor;
        let back = Beats::from_ticks(own.saturating_sub(elapsed));
        let position = self.position.checked_sub(back).unwrap_or(Beats::ZERO);
        self.pace.place(position, elapsed.saturating_sub(own))
    }
}

/// 報告を読むたびに書き足す、時刻と長さの組。
#[derive(Debug, Clone)]
pub(crate) struct Count {
    spans: Vec<Span>,
    /// 最後の報告での長さと、数えた長さより、どれだけ進んでいたか (ミリ秒)。
    seen: u64,
    off: f64,
}

impl Count {
    /// 報告 `heard` で、`elapsed` まで進んでいた。始まったのは、時刻 `last` よりあと (`None` なら、分からない)。
    pub(crate) fn begun(heard: &Heard, elapsed: u64, last: Option<u64>, pace: Pace) -> Self {
        let span = Span::at(heard, elapsed, pace);
        // それより前から鳴っていたのなら、前の報告でも鳴っていたはず。はじめての報告なら、それより前は知らない。
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "f64 から u64 への変換は、範囲の外なら端になる。負にはならない"
        )]
        let gone = span.pace.ms_before(heard.position, elapsed) as u64;
        let from = last.map_or(heard.at_ms, |last| {
            last.max(heard.at_ms.saturating_sub(gone))
        });
        Self {
            spans: vec![Span {
                from: from.min(heard.at_ms),
                ..span
            }],
            seen: elapsed,
            off: 0.0,
        }
    }

    /// 報告 `heard` で、`elapsed` まで進んでいた。`jumped` は、前の報告のすぐあとに、位置を動かしたか。
    pub(crate) fn follow(&mut self, heard: &Heard, elapsed: u64, pace: &Pace, jumped: bool) {
        self.seen = elapsed;
        let mut span = Span::at(heard, elapsed, pace.clone());
        match self.spans.last_mut() {
            Some(last) if jumped => {
                span.from = last.to;
                self.spans = vec![span];
            }
            Some(last) => {
                // テンポが変わったのは、前の報告のすぐあと。長さは続いている。
                let turned = last.pace != *pace;
                let turned_to = turned.then(|| {
                    let reached = last.elapsed(last.to);
                    Span {
                        anchor: (last.to, reached),
                        position: last.place(reached),
                        ..span.clone()
                    }
                });
                let own = turned_to.as_ref().unwrap_or(last);
                let counted = own.elapsed(heard.at_ms);
                // 遅れているほうから、進んでいるほうまでの時間。
                let (behind, off_by) = if elapsed < counted {
                    (heard.position, counted - elapsed)
                } else {
                    (own.place(counted), elapsed - counted)
                };
                let gone = pace.ms(behind, off_by);
                let off = if elapsed < counted { -gone } else { gone };
                let allowed = heard.grain_ms.saturating_add(SLACK_MS) as f64;
                let jumped = (off - self.off).abs() > allowed;
                self.off = off;
                if turned || gone > allowed {
                    span.least = last.elapsed(last.to);
                    if !jumped {
                        span.from = last.to + 1;
                    }
                    self.off = 0.0;
                    self.spans.push(span);
                } else {
                    last.to = heard.at_ms;
                }
            }
            None => self.spans.push(span),
        }
        let oldest = heard.at_ms.saturating_sub(REMEMBERED_MS);
        self.spans.retain(|own| own.to >= oldest);
    }

    /// 最後の報告での長さ。
    pub(crate) const fn seen(&self) -> u64 {
        self.seen
    }

    /// 最後の報告の時刻。
    pub(crate) fn known_until(&self) -> Option<u64> {
        self.spans.last().map(|own| own.to)
    }

    /// 時刻 `at` までに進んだ長さ。知らない時刻なら `None`。
    pub(crate) fn at(&self, at: u64) -> Option<u64> {
        let own = self.spans.iter().rev().find(|own| own.from <= at)?;
        // 最後の報告より先か、前の区間とのあいだ。
        (at <= own.to).then(|| own.elapsed(at))
    }

    /// 時刻 `at` までに進んだ長さ。最後の報告より先なら、このまま鳴ったとして。分からない時刻なら、その前の、最後に確かめたところ。
    pub(crate) fn reached(&self, at: u64) -> u64 {
        let own = self.spans.iter().rposition(|own| own.from <= at);
        let Some((index, own)) = own.and_then(|index| Some((index, self.spans.get(index)?))) else {
            return 0;
        };
        let last = index + 1 == self.spans.len();
        own.elapsed(if last { at } else { at.min(own.to) })
    }
}

#[cfg(test)]
mod tests {
    use aoto_core::{Bpm, LaunchReport, Tempo, TempoChange, TempoMap, TICKS_PER_BEAT};
    use proptest::prelude::*;

    use super::*;

    /// 粒 (1 ブロックの長さ)。
    const GRAIN_MS: u64 = 12;

    fn beats(beats: f64) -> Beats {
        Beats::from_f64(beats).expect("beats")
    }

    fn heard(position: f64, at_ms: u64) -> Heard {
        Heard {
            position: beats(position),
            rolling: true,
            count_in_left: None,
            played_seconds: None,
            at_ms,
            unix_ms: 0,
            grain_ms: GRAIN_MS,
            pending: false,
            launches: LaunchReport::default(),
        }
    }

    /// 120 BPM で始まり、`changes` (拍、BPM) で変わる曲。
    fn song(changes: &[(f64, f64)]) -> Tempo {
        let bpm = |own| Bpm::new(own).expect("a tempo");
        let changes = changes.iter().map(|(at, own)| TempoChange {
            at: beats(*at),
            bpm: bpm(*own),
        });
        let map = TempoMap::new(bpm(120.0), changes.collect());
        Tempo::changing(map.expect("in order"))
    }

    /// 拍 `from` から `ms` ミリ秒で進む拍と、着いた拍。変化と折り返しを、1 つずつ越える。
    fn walk(
        changes: &[(f64, f64)],
        turns: Option<(f64, f64)>,
        from: f64,
        mut ms: f64,
    ) -> (f64, f64) {
        let (mut at, mut gone) = (from, 0.0);
        loop {
            let passed = changes.iter().rev().find(|own| own.0 <= at);
            let rate = passed.map_or(120.0, |own| own.1) / 60_000.0;
            let next = changes.iter().map(|own| own.0).find(|own| *own > at);
            let next = next.unwrap_or(f64::INFINITY);
            let end = turns.map(|own| own.1).filter(|end| at < *end);
            let border = end.map_or(next, |end| end.min(next));
            let whole = (border - at) / rate;
            if ms < whole {
                return (gone + ms * rate, at + ms * rate);
            }
            (ms, gone, at) = (ms - whole, gone + border - at, border);
            if let Some((start, _)) = turns.filter(|own| Some(own.1) == end && own.1 == border) {
                at = start;
            }
        }
    }

    fn ticks(own: f64) -> u64 {
        Beats::from_f64(own).map_or(u64::MAX, Beats::ticks)
    }

    #[test]
    fn a_count_goes_over_a_change_and_back_to_the_start_of_a_loop() {
        // 2 拍めまで 1 拍 500 ms、そこから 1,000 ms。1〜3 拍めをくり返す。
        let tempo = song(&[(2.0, 60.0)]);
        let pace = Pace::new(&tempo, Some((beats(1.0), beats(3.0))));
        let count = Count::begun(&heard(1.0, 100), ticks(1.0), None, pace.clone());
        let reached = |ms: u64| count.reached(100 + ms) as f64 / TICKS_PER_BEAT as f64;
        for (ms, own) in [
            (0, 1.0),
            (500, 2.0),
            (1_000, 2.5),
            (1_500, 3.0),
            (2_000, 4.0),
            (3_000, 5.0),
            (3_500, 6.0),
        ] {
            assert!((reached(ms) - own).abs() < 1e-5, "{ms}: {}", reached(ms));
        }
        // 始まりの分からないものは、変化をさかのぼって、始まった時刻を求める: 2.5 拍めまでに 1,000 ms。
        let count = Count::begun(&heard(2.5, 2_000), ticks(1.5), Some(0), pace);
        assert!(count.at(995).is_none());
        let first = count.at(1_001).expect("known");
        assert!(first < ticks(0.01), "{first}");
    }

    /// 曲のテンポを書き換えると、前の報告のところから、新しい進み方で続く。
    #[test]
    fn an_edit_of_the_tempo_goes_on_from_the_last_report() {
        let before = Pace::new(&song(&[(2.5, 60.0)]), None);
        let after = Pace::new(&song(&[(3.0, 240.0)]), None);
        let mut count = Count::begun(&heard(1.0, 0), ticks(1.0), None, before.clone());
        count.follow(&heard(2.0, 500), ticks(2.0), &before, false);
        // 2 拍めから書き換わって、3 拍めまでは 120 BPM のまま。
        count.follow(&heard(3.0, 1_000), ticks(3.0), &after, false);
        count.follow(&heard(5.0, 1_500), ticks(5.0), &after, false);
        let reached = |ms: u64| count.at(ms).expect("known") as f64 / TICKS_PER_BEAT as f64;
        for (ms, own) in [(0, 1.0), (750, 2.5), (1_000, 3.0), (1_250, 4.0)] {
            assert!((reached(ms) - own).abs() < 1e-5, "{ms}: {}", reached(ms));
        }
    }

    proptest! {
        #![proptest_config(aoto_cases::usual(256))]

        /// どの時刻の長さも、変化と折り返しを 1 つずつ越えて数えたものと、報告の粗さの分しか違わない。報告がちょうどなら、区間は分かれない。
        #[test]
        fn a_count_is_never_further_off_than_the_reports(
            changes in prop::collection::btree_map(1u32..160, 20.0..999.0f64, 0..8),
            turns in prop::option::of((0u32..60, 4u32..60)),
            from in 0u32..80,
            reports in prop::collection::vec((1u64..200, 0u64..=GRAIN_MS), 1..40),
            late in any::<bool>(),
        ) {
            let quarter = |own: u32| f64::from(own) / 4.0;
            let changes: Vec<_> =
                changes.iter().map(|(at, bpm)| (quarter(*at), *bpm)).collect();
            let turns = turns.map(|(start, lasts)| (quarter(start), quarter(start + lasts)));
            let from = quarter(from);
            let truth = |ms: f64| walk(&changes, turns, from, ms.max(0.0));
            let range = turns.map(|(start, end)| (beats(start), beats(end)));
            let pace = Pace::new(&song(&changes), range);
            let mut count = Count::begun(&heard(from, 0), 0, None, pace.clone());
            let (mut last, mut allowed) = (0, 1.0);
            if late {
                allowed += (2 * GRAIN_MS + SLACK_MS) as f64;
            }
            for (wait, lag) in reports {
                let now = last + wait;
                let lag = if late { lag.min(wait) } else { 0 };
                let (gone, position) = truth((now - lag) as f64);
                count.follow(&heard(position, now), ticks(gone), &pace, false);
                for at in [last + 1, last.midpoint(now), now] {
                    let own = count.at(at);
                    prop_assert!(own.is_some() || late, "{at} is not known");
                    let own = own.unwrap_or_else(|| count.reached(at));
                    let (least, most) = (at as f64 - allowed, at as f64 + allowed);
                    let (least, most) = (ticks(truth(least).0), ticks(truth(most).0));
                    prop_assert!((least..=most + 1).contains(&own), "{at}: {own}, {least}..{most}");
                }
                last = now;
            }
            prop_assert!(late || count.spans.len() == 1, "{:?}", count.spans);
        }

        /// 長さとミリ秒は、行って戻ると同じ。着く拍は、変化と折り返しを 1 つずつ越えたところ。
        #[test]
        fn a_pace_goes_there_and_back(
            changes in prop::collection::btree_map(1u32..160, 20.0..999.0f64, 0..8),
            turns in prop::option::of((0u32..60, 4u32..60)),
            from in 0u32..80,
            ms in 0.0..60_000.0f64,
        ) {
            let quarter = |own: u32| f64::from(own) / 4.0;
            let changes: Vec<_> = changes.iter().map(|(at, bpm)| (quarter(*at), *bpm)).collect();
            let turns = turns.map(|(start, lasts)| (quarter(start), quarter(start + lasts)));
            let range = turns.map(|(start, end)| (beats(start), beats(end)));
            let pace = Pace::new(&song(&changes), range);
            let (gone, there) = walk(&changes, turns, quarter(from), ms);
            let from = beats(quarter(from));
            let near = |own: f64, other: f64| (own - other).abs() < 1e-3;
            let own = pace.after(from, ms);
            prop_assert!(near(Beats::from_ticks(own).to_f64(), gone), "{own} {gone}");
            prop_assert!(near(pace.ms(from, own), ms), "{} {ms}", pace.ms(from, own));
            // 折り返すちょうどのところは、丸めで決まる。
            let border = turns.is_some_and(|(start, end)| near(there, start) || near(there, end));
            let place = pace.place(from, own).to_f64();
            // どこでも同じ曲では、折り返さない。
            prop_assert!(border || changes.is_empty() || near(place, there), "{place} {there}");
        }
    }
}
