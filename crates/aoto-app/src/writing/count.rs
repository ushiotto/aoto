//! 時刻から、進んだ長さを数える ([`Count`])。
//!
//! 起動 1 つが鳴っているあいだ ([`super::heard`]) と、演奏を曲に録っているあいだの曲 (`crate::performance`) の、どちらも、これで数える。
//! 決まりは [`super::heard`] の説明にある: テンポで進む区間 ([`Span`]) の並びで持ち、報告が粒より大きく違ったら、新しい報告が正しい。

use aoto_core::TICKS_PER_BEAT;
use aoto_ipc::Heard;

use super::heard::REMEMBERED_MS;

/// 数えた長さは、報告と、1 ブロックとこれだけまでは違ってよい (時刻の丸めと、音声スレッドの揺れ)。
const SLACK_MS: u64 = 5;

/// テンポで進む、1 続きの区間。
#[derive(Debug, Clone, Copy)]
struct Span {
    /// はじめと、最後に合っていると分かった時刻。
    from: u64,
    to: u64,
    /// ある時刻と、そのときの、クリップの頭から進んだ長さ (tick)。
    anchor: (u64, u64),
    ticks_per_ms: f64,
    /// 前の区間が進んだ長さ: 数え直しても、戻ることはない (戻ると、あとの動きが、前の動きより前になる)。
    least: u64,
}

impl Span {
    /// 報告 `heard` のところだけの区間。
    fn at(heard: &Heard, elapsed: u64, tempo: f64) -> Self {
        Self {
            from: heard.at_ms,
            to: heard.at_ms,
            anchor: (heard.at_ms, elapsed),
            ticks_per_ms: tempo / 60_000.0 * TICKS_PER_BEAT as f64,
            least: 0,
        }
    }

    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "f64 から u64 への変換は、範囲の外なら端になる。負にはならない"
    )]
    fn elapsed(&self, at: u64) -> u64 {
        let (from, elapsed) = self.anchor;
        let gone = |ms: u64| (ms as f64 * self.ticks_per_ms).round() as u64;
        let own = if at >= from {
            elapsed.saturating_add(gone(at - from))
        } else {
            elapsed.saturating_sub(gone(from - at))
        };
        own.max(self.least)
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
    pub(crate) fn begun(heard: &Heard, elapsed: u64, last: Option<u64>, tempo: f64) -> Self {
        let span = Span::at(heard, elapsed, tempo);
        // それより前から鳴っていたのなら、前の報告でも鳴っていたはず。はじめての報告なら、それより前は知らない。
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "f64 から u64 への変換は、範囲の外なら端になる。負にはならない"
        )]
        let gone = (elapsed as f64 / span.ticks_per_ms) as u64;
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
    pub(crate) fn follow(&mut self, heard: &Heard, elapsed: u64, tempo: f64, jumped: bool) {
        self.seen = elapsed;
        let mut span = Span::at(heard, elapsed, tempo);
        let ticks_per_ms = span.ticks_per_ms;
        match self.spans.last_mut() {
            Some(last) if jumped => {
                span.from = last.to;
                self.spans = vec![span];
            }
            Some(last) => {
                // テンポが変わったのは、前の報告のすぐあと。長さは続いている。
                let turned = last.ticks_per_ms.to_bits() != ticks_per_ms.to_bits();
                let counted = if turned {
                    let own = Span {
                        anchor: (last.to, last.elapsed(last.to)),
                        ..span
                    };
                    own.elapsed(heard.at_ms)
                } else {
                    last.elapsed(heard.at_ms)
                };
                let gone = elapsed.abs_diff(counted) as f64 / ticks_per_ms;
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
