//! 曲がった線の区間を求める。式は [`aoto_core::Bend`]。音声スレッドは、ここで求めた定数で、いまの tick だけから値を計算する
//! ([`super::line::Segment::at`]): 途中へ飛んでも、頭から鳴らしたのと同じ値。
//!
//! # 急すぎるところ
//!
//! まっすぐな線は、つまみより急なら、全体が頭での飛びになる ([`super::line`])。曲がった線は、場所ごとに決める。傾きは増えるだけか減るだけ
//! なので、つまみより急なところは、頭からか、終わりまでの 1 続き。そこだけを、その頭での飛びにする。
//!
//! 境の tick は閉じた式で出る。まっすぐなときの傾きの、つまみの速さに対する比を `s` (`share * ramp / frames`)、区間の長さを `T` として
//!
//! ```text
//! s k e^(k t / T) / (e^k - 1) = 1     から     t = T / k * ln((e^k - 1) / (k s))
//! ```
//!
//! `frames` は区間の長さをフレームで数えたものなので、**境はテンポで動く**: 線に入ったときと、
//! テンポが変わったときに、読むところが求める。
//!
//! 急なところのうしろも、**線の頭から** 計算する。そこから切り直すと、頭の値を `f32` に丸めるぶんだけ別の線になる: テンポが替わって境が動いただけ
//! で、鳴っているところの値の最後の桁が変わり、編集があったものとして、つなぎが始まる。

use aoto_core::{Bend, ParamValue};

use super::line::Shape;
use super::Scale;

/// `from` から `to` への、長さ `ticks` の、曲がった線。
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Bent {
    pub(super) from: f64,
    pub(super) to: f64,
    pub(super) bend: Bend,
    /// `bend` の `k`。0 ではない。
    pub(super) rate: f64,
    pub(super) ticks: u64,
}

/// 区間 1 つ: 線の頭から何 tick めからか、線の頭での値 (段なら、ずっとその値)、線の終わりの値、動き方。
pub(super) type Piece = (u64, ParamValue, f32, Shape);

impl Bent {
    /// 頭から `gone` tick での値。
    fn at(&self, scale: &Scale, gone: u64) -> f32 {
        let part = gone as f64 / self.ticks as f64;
        scale.between(
            self.from,
            self.to,
            self.bend.height(self.to > self.from, part),
        )
    }

    pub(super) fn shape(&self, scale: &Scale) -> Shape {
        let (whole, rate) = (self.rate.exp_m1(), self.rate / self.ticks as f64);
        if scale.log.is_some() {
            let span = (self.to / self.from).ln() / whole;
            Shape::BentCurve { span, rate }
        } else {
            let span = (self.to - self.from) / whole;
            Shape::Bent { span, rate }
        }
    }

    /// つまみより急なところの境 (頭からの tick)。傾きが増えるなら、急になる 1 つめの tick。減るなら、急でなくなる 1 つめの tick。
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "0 から長さまでに収めてある"
    )]
    fn border(&self, scale: &Scale, frame_ticks: f64) -> u64 {
        let frames = self.ticks as f64 / frame_ticks;
        let steep = scale.share(self.from, self.to) * f64::from(scale.ramp) / frames;
        let part = (self.rate.exp_m1() / (self.rate * steep)).ln() / self.rate;
        let border = part * self.ticks as f64;
        let border = if self.rate > 0.0 {
            border.floor() + 1.0
        } else {
            border.ceil()
        };
        border.clamp(0.0, self.ticks as f64) as u64
    }

    /// 線の区間: ふつうは 1 つ、急なところがあれば 2 つ。`heard` tick より後ろは鳴らない。
    /// `shape` は [`Self::shape`]。
    pub(super) fn pieces(
        &self,
        (scale, shape): (&Scale, Shape),
        frame_ticks: f64,
        heard: u64,
    ) -> [Option<Piece>; 2] {
        #[expect(clippy::cast_possible_truncation, reason = "f32 から広げた値")]
        let (from, to) = (self.from as f32, self.to as f32);
        let heard = heard.min(self.ticks);
        let border = self.border(scale, frame_ticks);
        let hold = |at: u64, value: f32| Some((at, value.into(), value, Shape::Hold));
        if self.rate > 0.0 {
            // はじめがゆっくりで、終わりが急。
            let line = Some((0, from.into(), to, shape));
            let jump = (border < heard)
                .then(|| hold(border, self.at(scale, heard)))
                .flatten();
            return if border == 0 {
                [jump, None]
            } else {
                [line, jump]
            };
        }
        if border == 0 {
            return [Some((0, from.into(), to, shape)), None];
        }
        let value = self.at(scale, border.min(heard));
        let rest = (border < heard).then(|| (border, from.into(), to, shape));
        [hold(0, value), rest]
    }
}

#[cfg(test)]
mod tests {
    use aoto_core::{Automated, EnvelopePoint, MixParam, OpenLine, PointShape, SampleRate};
    use proptest::prelude::*;

    use super::super::line::{Lane, Shape};
    use super::*;

    proptest! {
        #![proptest_config(aoto_cases::usual(2_000))]

        /// 急なところの境は、テンポで動く。どちらのテンポでも急でないところの値は、ビットまで同じ。
        #[test]
        fn a_tempo_moves_only_the_steep_part_of_a_curve(
            (from, to) in (-1.0..=1.0f32, -1.0..=1.0f32),
            bend in prop_oneof![-1.0..=1.0f64, Just(1.0), Just(-1.0)],
            (start, ticks) in (0u64..100_000, 1_000u64..4_000_000),
            tempos in (50.0..2_000.0f64, 50.0..2_000.0f64),
            places in prop::collection::vec(0.0..1.0f64, 1..40),
        ) {
            let point = |tick: u64, value: f32, shape| EnvelopePoint {
                beat: aoto_core::Beats::from_ticks(tick).to_f64(),
                value: value.into(),
                shape,
            };
            let shape = PointShape::Line(Bend::new(bend).expect("a bend"));
            let envelope = OpenLine {
                target: Automated::TrackMix { param: MixParam::Pan },
                points: vec![point(start, from, shape), point(start + ticks, to, PointShape::Hold)].into(),
                r#macro: None,
            };
            let rate = SampleRate::new(48_000).expect("a rate");
            let lane = Lane::new(&envelope, u64::MAX, rate);
            for place in places {
                #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "長さより小さい")]
                let tick = start + (place * ticks as f64) as u64;
                let read = |speed: f64| {
                    let [own, second] = lane.parts(lane.seek(0, tick), speed);
                    let second = second.filter(|second| second.from <= tick);
                    let own = second.or(own).expect("a segment");
                    (own.shape != Shape::Hold).then(|| own.at(tick))
                };
                if let (Some(one), Some(other)) = (read(tempos.0), read(tempos.1)) {
                    prop_assert_eq!(one, other);
                }
            }
        }
    }
}
