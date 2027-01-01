//! 届いた数が、つまみをどう動かすか: 14 bit の位置の組み立て ([`Halves`]) と、まだ当てていない動き ([`Travel`])。

use aoto_core::{share_of, share_of_pair};

/// 当てるまでに覚えておく、途中の値の数。
const TRAIL: usize = 256;
/// 下の 7 bit が来ないまま、上だけがこれだけ続けて届いたら、下を送らない機器として読む ([`share_of`])。
///
/// 上だけを送る機器は、はじめからそう読む。下を送るのをやめた機器は、そのままでは手前の端に留まって、範囲の終わりに届かない。両方を送る機器では、
/// 上だけが続くことはない。
const UPPERS_ALONE: u8 = 8;

/// 届いた 14 bit の位置の、上と下。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Halves {
    upper: u8,
    /// 下の 7 bit。まだ来ていないか、もう来ないなら `None`: 上だけを 7 bit の位置として読む。
    lower: Option<u8>,
    /// 下を挟まずに、続けて届いた上の数。
    alone: u8,
}

impl Halves {
    /// 上が届いた。
    pub(super) fn upper(before: Option<Self>, upper: u8) -> Self {
        let alone = before.map_or(0, |own| own.alone).saturating_add(1);
        let lower = before.and_then(|own| Some((own.upper, own.lower?)));
        let lower = lower.filter(|_| alone < UPPERS_ALONE);
        let lower = lower.map(|(before, lower)| match upper.cmp(&before) {
            std::cmp::Ordering::Greater => 0,
            std::cmp::Ordering::Equal => lower,
            std::cmp::Ordering::Less => 127,
        });
        Self {
            upper,
            lower,
            alone,
        }
    }

    /// 下が届いた。上を知らなければ、どこにいるか分からないので、何もしない。
    pub(super) fn lower(before: Option<Self>, lower: u8) -> Option<Self> {
        before.map(|own| Self {
            lower: Some(lower),
            alone: 0,
            ..own
        })
    }

    pub(super) fn share(self) -> f64 {
        self.lower.map_or_else(
            || share_of(self.upper),
            |lower| share_of_pair(self.upper, lower),
        )
    }
}

/// 届いた 1 つが、値の割り当て 1 つをどう動かすか。
#[derive(Debug, Clone, Copy)]
pub(super) enum Pull {
    /// 範囲の中の位置 (0 から 1) `from` から `to` へ。
    To { from: f64, to: f64 },
    /// いまいるところから、この目盛りだけ。
    By(i32),
}

/// まだ当てていない動きが、どこへ行くか。途中で通ったところと、その時刻も持つ。いちばんうしろは、行き先。[`TRAIL`] を超えたら、1 つおきに間引く。
#[derive(Debug)]
pub(super) enum Travel {
    /// 位置。`low` と `high` は、通った範囲 (動き始める前の位置から)。
    To {
        low: f64,
        high: f64,
        last: f64,
        trail: Vec<(u64, f64)>,
    },
    /// 回した目盛りの合計。`trail` は、そこまでの合計。
    By { steps: i32, trail: Vec<(u64, i32)> },
}

/// `trail` に足す。長くなりすぎたら、1 つおきに間引く。
pub(super) fn pass<T>(trail: &mut Vec<(u64, T)>, now: u64, place: T) {
    if trail.len() >= TRAIL {
        let mut odd = false;
        trail.retain(|_| {
            odd = !odd;
            odd
        });
    }
    trail.push((now, place));
}

impl Travel {
    pub(super) fn new(pull: Pull, now: u64) -> Self {
        match pull {
            Pull::To { from, to } => Self::To {
                low: to.min(from),
                high: to.max(from),
                last: to,
                trail: vec![(now, to)],
            },
            Pull::By(steps) => Self::By {
                steps,
                trail: vec![(now, steps)],
            },
        }
    }

    /// 動いたか。同じ位置がもう 1 度届いただけでは、動いていない。
    pub(super) const fn moved(&self) -> bool {
        match self {
            Self::To { low, high, .. } => *low < *high,
            // 0 目盛りの回しは、届いたところで捨てている。
            Self::By { .. } => true,
        }
    }

    /// `pull` の分も動いた。読み方の違うもの (割り当てが替われば、宛先ごと捨てているので、来ない) なら、新しい動きにする。
    pub(super) fn join(&mut self, pull: Pull, now: u64) {
        match (self, pull) {
            (
                Self::To {
                    low,
                    high,
                    last,
                    trail,
                },
                Pull::To { to, .. },
            ) => {
                (*low, *high, *last) = (low.min(to), high.max(to), to);
                pass(trail, now, to);
            }
            (Self::By { steps, trail }, Pull::By(more)) => {
                *steps = steps.saturating_add(more);
                pass(trail, now, *steps);
            }
            (own, pull) => *own = Self::new(pull, now),
        }
    }
}
