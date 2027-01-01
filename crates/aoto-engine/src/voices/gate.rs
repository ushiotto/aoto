//! 塊の届いていないところの、消し方と立ち上げ方 ([`Gate`])。
//!
//! 少しずつ読む音 ([`super::tape::Pieces`]) は、塊が間に合わないことがある。そこは鳴らせないので、無音になる。段差を作らないように:
//!
//! - 読む位置より [`FADE_SECONDS`] 先を、いつも見ておく。そこに塊がなければ、**着くまでのあいだに消しきる**。
//! - 位置は、鳴っていなくても進む。届けば、いまの位置から、同じ長さで立ち上げる: 曲とずれない。
//! - 音量が 1 フレームに動くのは、いつも `1 / (FADE_SECONDS のフレーム数)` まで。塊が揃っていれば、ずっと 1 のままで、掛け算もしない。

use aoto_core::SampleRate;

use super::sampler::{count, Sampler, Scout};
use super::tape::Pieces;

/// 消す長さと、立ち上げる長さ (秒)。
pub(super) const FADE_SECONDS: f64 = 0.005;

#[derive(Debug, Clone)]
pub(super) struct Gate {
    /// 消しきる長さ (フレーム)。
    over: u32,
    /// いまの音量 (`over` が 1)。
    open: u32,
    /// あと何フレーム、立ち上げずに待つか。
    hold: u32,
    /// `over` フレーム先を読む位置。まだ 1 フレームも鳴らしていなければ `None`。
    scout: Option<Scout>,
    /// 先の塊を最後に頼んだブロック。
    asked: u64,
    /// 鳴らせなかったフレームの、まだ知らせていない数。
    late: u64,
}

impl Gate {
    pub(super) fn new(rate: SampleRate) -> Self {
        let over = count(FADE_SECONDS * f64::from(rate.hz()));
        let over = u32::try_from(over).unwrap_or(u32::MAX).max(1);
        Self {
            over,
            open: over,
            hold: 0,
            scout: None,
            asked: 0,
            late: 0,
        }
    }

    /// 先の塊を頼む。ブロックごとに 1 度だけ。
    pub(super) fn ask(&mut self, voice: &Sampler, tape: &Pieces<'_>) {
        if self.asked != tape.block() {
            self.asked = tape.block();
            voice.scout().ask(voice, tape);
            if self.late > 0 && tape.tell_late(self.late) {
                self.late = 0;
            }
        }
    }

    /// 次の `frames` フレームのうち、塊がなくて鳴らせないものを数える。
    pub(super) fn count_late(&mut self, voice: &Sampler, tape: &Pieces<'_>, frames: usize) {
        let mut scout = voice.scout();
        for _ in 0..frames {
            self.late += u64::from(!scout.is_there(voice, tape));
            scout.advance(voice);
        }
    }

    /// 同じ音の続きを、別の鳴らし方で鳴らすもの。音量は、いまのまま。
    pub(super) fn again(&self) -> Self {
        Self {
            scout: None,
            hold: 0,
            ..*self
        }
    }

    /// 次の `gains` フレームの音量を書く。返すのは、どれも 1 か。
    pub(super) fn write(&mut self, voice: &Sampler, tape: &Pieces<'_>, gains: &mut [f64]) -> bool {
        let (open, hold) = (&mut self.open, &mut self.hold);
        let scout = self.scout.get_or_insert_with(|| {
            let mut scout = voice.scout();
            for ahead in 0..self.over {
                if !scout.is_there(voice, tape) {
                    *open = (*open).min(ahead);
                    *hold = ahead + 1;
                }
                scout.advance(voice);
            }
            scout
        });
        let mut whole = true;
        for gain in gains {
            if !scout.is_there(voice, tape) {
                self.hold = self.over + 1;
            }
            scout.advance(voice);
            if self.hold > 0 {
                self.hold -= 1;
                self.open = self.open.saturating_sub(1);
            } else {
                self.open = (self.open + 1).min(self.over);
            }
            whole &= self.open == self.over;
            *gain = f64::from(self.open) / f64::from(self.over);
        }
        whole
    }
}
