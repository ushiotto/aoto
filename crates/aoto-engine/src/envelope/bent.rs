//! 曲がった線の区間を作る (制御側)。式は [`aoto_core::Bend`]。音声スレッドは、ここで求めた定数で、いまの tick だけから値を計算する
//! ([`super::Segment::at`]): 途中へ飛んでも、頭から鳴らしたのと同じ値。
//!
//! # 急すぎるところ
//!
//! まっすぐな線は、つまみより急なら、全体が頭での飛びになる ([`super::is_steep`])。曲がった線は、場所ごとに決める。傾きは増えるだけか減るだけ
//! なので、つまみより急なところは、頭からか、終わりまでの 1 続き。そこだけを、その頭での飛びにする。
//!
//! 境の tick は閉じた式で出る。まっすぐなときの傾きの、つまみの速さに対する比を `s` (`share * ramp / frames`)、区間の長さを `T` として
//!
//! ```text
//! s k e^(k t / T) / (e^k - 1) = 1     から     t = T / k * ln((e^k - 1) / (k s))
//! ```
//!
//! `frames` は区間の長さをフレームで数えたものなので、**境はテンポで動く**: 1 フレームの tick が変われば、作り直す。

use aoto_core::{Bend, ParamValue};

use super::{Scale, Shape};

/// `from` から `to` への、長さ `ticks` の、曲がった線。
#[derive(Debug, Clone, Copy)]
pub(super) struct Bent {
    pub(super) from: f64,
    pub(super) to: f64,
    pub(super) bend: Bend,
    /// `bend` の `k`。0 ではない。
    pub(super) rate: f64,
    pub(super) ticks: u64,
}

/// 区間 1 つ: 線の頭からの tick と、値と、線の終わりの値と、動き方。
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

    fn shape(&self, scale: &Scale) -> Shape {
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
    pub(super) fn pieces(&self, scale: &Scale, frame_ticks: f64, heard: u64) -> [Option<Piece>; 2] {
        #[expect(clippy::cast_possible_truncation, reason = "f32 から広げた値")]
        let (from, to) = (self.from as f32, self.to as f32);
        let heard = heard.min(self.ticks);
        let border = self.border(scale, frame_ticks);
        let hold = |at: u64, value: f32| Some((at, value.into(), value, Shape::Hold));
        if self.rate > 0.0 {
            // はじめがゆっくりで、終わりが急。
            let line = Some((0, from.into(), to, self.shape(scale)));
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
            return [Some((0, from.into(), to, self.shape(scale))), None];
        }
        let value = self.at(scale, border.min(heard));
        let part = border as f64 / self.ticks as f64;
        let (_, bend) = self.bend.split(part);
        let rest = (border < heard).then(|| {
            let rest = Self {
                from: value.into(),
                bend,
                ticks: self.ticks - border,
                ..*self
            };
            // 端の値が、丸めると同じになったら、平ら。
            let shape = match bend.rate(self.to > self.from) {
                Some(rate) if value.to_bits() != to.to_bits() => Self { rate, ..rest }.shape(scale),
                _ => Shape::Hold,
            };
            (border, value.into(), to, shape)
        });
        [hold(0, value), rest]
    }
}
