//! ノートの頭から数えた周 ([`aoto_core::LfoStart::Note`]) での、形の値。
//!
//! 時計の履歴も、前のフレームの値も読まない: 鳴り始めてからの長さだけで決まる。だから、途中から鳴らしたノートも、頭から鳴らし続けたものと
//! 同じ値を聞く。値の飛ぶところ (四角、のこぎり、サンプルホールド) も、式のままつなぐ: 角で飛んだぶんを、そこから `ramp` フレームかけて、
//! まっすぐ足し戻す。

use aoto_core::{LfoShape, TICKS_PER_BEAT};

use super::{drawn, Place, Turn, Wave};

/// 1 つの値に重なる角の数の上限。いちばん速い四角 (999 BPM の 1/16 拍) でも、いちばん長いつなぎ (10 ms) の中の角は 6 つ。
const MOST_CORNERS: usize = 8;

/// 鳴り始めてからの長さ。
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Since {
    pub(crate) frames: f64,
    pub(crate) beats: f64,
    /// 1 フレームに進む拍。
    pub(crate) pace: f64,
}

impl Wave {
    /// 鳴り始めてから `since` たったところの値 (-1 から 1)。鳴り始めに角があっても、そこは飛ばない: 角のあとの値から始まる。
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "負にならない周の数"
    )]
    pub(crate) fn rounded(&self, since: Since, ramp: f64) -> f64 {
        let (gone, pace) = match self.turn {
            Turn::Beats { period } => {
                let turns = TICKS_PER_BEAT as f64 / period;
                (since.beats * turns, since.pace * turns)
            }
            Turn::Hz { pace } => (since.frames * pace, pace),
        };
        let at = gone.max(0.0) + self.offset;
        let cycle = at.floor();
        let level = self.level(Place {
            cycle: cycle as u64,
            phase: at - cycle,
        });
        let apart = match self.shape {
            LfoShape::Sine | LfoShape::Triangle => return level,
            LfoShape::Square => 0.5,
            LfoShape::SawUp | LfoShape::SawDown | LfoShape::SampleHold => 1.0,
        };
        let reach = ramp * pace;
        let last = (at / apart).floor() * apart;
        let corners = std::iter::successors(Some(last), |own| Some(own - apart));
        let corners = corners
            .take_while(|own| *own > self.offset && at - own < reach)
            .take(MOST_CORNERS);
        corners.fold(level, |level, own| {
            level - self.leap(own) * (1.0 - (at - own) / reach)
        })
    }

    /// 周 `at` ちょうどの角で、値がどれだけ飛ぶか。
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "1 つめの角より手前では呼ばれないので、1 より小さくならない"
    )]
    fn leap(&self, at: f64) -> f64 {
        match self.shape {
            LfoShape::Sine | LfoShape::Triangle => 0.0,
            LfoShape::SawDown => 2.0,
            LfoShape::Square if at.fract() == 0.0 => 2.0,
            LfoShape::SawUp | LfoShape::Square => -2.0,
            LfoShape::SampleHold => {
                let cycle = at as u64;
                drawn(self.seed, cycle) - drawn(self.seed, cycle.saturating_sub(1))
            }
        }
    }
}
