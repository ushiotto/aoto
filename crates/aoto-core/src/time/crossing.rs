//! 時計が、曲の途中のテンポの変化を越えるところ。
//!
//! 変化は、たいていフレームの途中にある。フレームの頭から変化までは前のテンポで、残りは新しいテンポで進むので、そのフレームだけは、
//! 1 フレームの長さが、どちらのテンポのものとも違う。ここは、そのフレームの終わりがどこかだけを求める。
//!
//! # 丸め
//!
//! 残った時間をテンポの間で移すには割り算が要り、位置の単位 (1 tick の `60,000,000 × サンプルレート` 分の 1) ではちょうどにならない。
//! いつも、位置が**進むほうへ**丸める。だから時計は本当の位置より手前には決して来ず、ちょうど tick の上に来るはずのフレームは、
//! その tick にいる。変化か折り返しを 1 つ越えるたびに進みすぎるのは、着いた先のテンポで 1 単位進む時間まで: いちばん遅い 20 BPM でも、
//! 1 フレームの 2 × 10^14 分の 1 より短い。位置の単位では数えない: 遅いところで進みすぎた 1 単位は、速いところでは何単位にもなる。

use super::{saturate, Beats, Bpm, SampleFrame, Segment, TempoChange, TempoClock};

/// 位置 `at` に、いまのテンポで `left` だけ進める時間を残しているところ。単位は、時計の位置の単位。
#[derive(Debug)]
struct Walk<'a> {
    at: u128,
    left: u128,
    /// いまのテンポで 1 フレームに進む長さ。
    pace: u128,
    span: u128,
    /// まだ越えていない変化。
    changes: &'a [TempoChange],
    /// 変化を越えたか。
    crossed: bool,
}

impl Walk<'_> {
    /// 残った時間がなくなるか、位置 `stop` に着くまで進む。
    fn go(&mut self, stop: Option<u128>) {
        loop {
            let next = self.changes.split_first();
            let next = next.map(|(own, rest)| (u128::from(own.at.0) * self.span, own.bpm, rest));
            let end = self.at + self.left;
            // 終わりちょうどの変化は、次のフレームの頭のもの。
            let next = next.filter(|(at, ..)| *at < end && stop.is_none_or(|stop| *at < stop));
            let Some((at, bpm, rest)) = next else {
                let to = stop.map_or(end, |stop| stop.min(end));
                self.left -= to - self.at;
                self.at = to;
                return;
            };
            self.left -= at - self.at;
            self.at = at;
            self.changes = rest;
            self.crossed = true;
            self.pace_up(bpm);
        }
    }

    /// 残った時間を、テンポ `bpm` で進める長さに直す。
    fn pace_up(&mut self, bpm: Bpm) {
        let pace = u128::from(bpm.ticks_per_span());
        self.left = converted(self.left, self.pace, pace);
        self.pace = pace;
    }
}

/// 1 フレームに `from` 進むテンポで `length` 進む時間に、1 フレームに `to` 進むテンポで進む長さ。端数は切り上げる。
fn converted(length: u128, from: u128, to: u128) -> u128 {
    if from == to {
        length
    } else {
        // どちらも 1 フレームぶん (2^54 より小さい) の数倍までなので、積はあふれない。
        (length * to).div_ceil(from)
    }
}

/// 折り返したあとの時計 ([`TempoClock::turned`])。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Turned {
    /// 折り返した先のテンポの時計。
    pub plain: TempoClock,
    /// 折り返したフレームの 1 フレームだけに使う時計。`plain` で足りれば `None`。
    pub blended: Option<TempoClock>,
}

impl TempoClock {
    /// フレーム `at` の途中に変化があれば、その 1 フレームのあいだだけ正しい時計。なければ `None`。
    ///
    /// `changes` は、`at` の頭の拍より後ろの変化 ([`crate::Tempo::after`])。返る時計は、`at` の頭ではこの時計と同じ位置に、次のフレームの頭では、
    /// 途中の変化をすべて越えた位置にいる。そこで [`retempo`](Self::retempo) すれば、先へ続く。メモリを確保しない。
    #[must_use]
    pub fn blended(&self, at: SampleFrame, changes: &[TempoChange]) -> Option<Self> {
        let next = changes.first()?;
        if next.at > self.beats_at(at.saturating_add(1)) {
            return None;
        }
        let mut walk = self.walk(at, changes);
        let from = walk.at;
        walk.go(None);
        walk.crossed.then(|| self.one_frame(at, from, walk.at))
    }

    /// [`wrap`](Self::wrap) と同じところを、同じように折り返す。ただし、折り返したフレームの残りは、折り返した先のテンポで進む。
    ///
    /// `before` は `at` の頭の拍より後ろの変化、`end` は拍 `from` のテンポ、`start` と `after` は、拍 `to` のテンポと、それより後ろの変化。
    /// テンポがどこも同じなら、`wrap` と 1 単位も違わない。メモリを確保しない。
    #[must_use]
    pub fn turned(
        &self,
        at: SampleFrame,
        (from, before, end): (Beats, &[TempoChange], Bpm),
        (to, after, start): (Beats, &[TempoChange], Bpm),
    ) -> Turned {
        let span = u128::from(self.frames_per_span);
        let edge = u128::from(from.0) * span;
        let pace = u128::from(start.ticks_per_span());
        let mut walk = self.walk(at, before);
        // `at` の頭が、もう `from` を過ぎていれば (1 tick 未満)、過ぎたぶんも折り返した先で進む。
        let past = converted(
            walk.at.saturating_sub(edge),
            u128::from(end.ticks_per_span()),
            pace,
        );
        if walk.at < edge {
            walk.go(Some(edge));
            walk.pace_up(start);
        } else {
            walk.left = pace;
        }
        let behind = pace.saturating_sub(walk.left);
        let plain = Self {
            head: Segment {
                tick: to.0,
                frame: at.0,
                ticks_per_span: start.ticks_per_span(),
                remainder: saturate(past.min(span - 1)),
                behind: saturate(behind),
            },
            ..*self
        };
        let from = u128::from(to.0) * span;
        let mut walk = Walk {
            at: from,
            left: past + walk.left,
            pace,
            span,
            changes: after,
            crossed: false,
        };
        walk.go(None);
        // 折り返した先が速くて、過ぎたぶんが 1 tick を超えても、`at` の頭は `to`: `to` ちょうどのイベントは、このフレームで起きる。
        let blended = (walk.crossed || past >= span).then(|| self.one_frame(at, from, walk.at));
        Turned { plain, blended }
    }

    /// `at` の頭が、読める位置 ([`beats_at`](Self::beats_at)) の手前にいる時間。1 フレームの `whole` 分のいくつか (折り返したフレームだけ)。
    pub(super) fn short_of(&self, at: SampleFrame, whole: i128) -> i128 {
        let head = &self.head;
        let since = head.unbounded(at.0.saturating_sub(head.frame));
        let short = u128::from(head.behind).saturating_sub(since);
        i128::try_from(short).unwrap_or(0) * whole / i128::from(head.ticks_per_span)
    }

    /// フレーム `at` の頭から、1 フレームぶん。
    fn walk<'a>(&self, at: SampleFrame, changes: &'a [TempoChange]) -> Walk<'a> {
        let span = u128::from(self.frames_per_span);
        let head = &self.head;
        let since = head.unbounded(at.0.saturating_sub(head.frame));
        let behind = u128::from(head.behind);
        let pace = u128::from(head.ticks_per_span);
        Walk {
            at: u128::from(head.tick) * span + since.saturating_sub(behind),
            left: pace - behind.saturating_sub(since).min(pace),
            pace,
            span,
            changes,
            crossed: false,
        }
    }

    /// フレーム `at` の頭が位置 `from` で、次のフレームの頭が位置 `to` の時計。
    fn one_frame(&self, at: SampleFrame, from: u128, to: u128) -> Self {
        let span = u128::from(self.frames_per_span);
        Self {
            head: Segment {
                tick: saturate(from / span),
                frame: at.0,
                ticks_per_span: saturate(to - from),
                remainder: saturate(from % span),
                behind: 0,
            },
            ..*self
        }
    }
}
