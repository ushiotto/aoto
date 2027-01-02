//! 余韻: 止めたチェーンを、どこまで鳴らして、どう終えるか。

use aoto_core::{SampleRate, Smoothing};

use super::slot::DeviceSlot;
use super::{Around, Chain, Frame, MAX_SLOTS};

#[cfg(doc)]
use crate::chain::layout;
#[cfg(doc)]
use crate::chain::unit::Unit;

/// 止めたトラックの余韻の終わり: チェーンの出口に、これから先これより大きな音が出ないと言えたら、そこで切る (-140 dBFS)。
///
/// 24 bit の最下位ビット (-138.5 dBFS) より小さい。ストリップとマスターを上限 (+6 dB ずつ) にした
/// [`aoto_core::MAX_TRACKS`] トラックが、同じフレームで、同じ向きに切れても -92 dBFS で、16 bit の最下位ビットに届かない。
pub const INAUDIBLE: f64 = 1e-7;

/// 余韻の長さの上限 (秒)。止めてからこれだけ経っても聞こえるなら、[`TAIL_FADE`] で消す。
///
/// チェーン 1 つ (音の道の 1 段) ごとの上限: グループとリターンは、入ってくる音が終わってから数える。だから、いちばん長い道
/// (22 段) のどの段も上限まで鳴れば、止めてから終わるまで、合わせて約 660 秒。道の全体にかける上限はない (書き出しは、頼んだ長さで切る)。
/// 残響時間 (-60 dB まで) が 13 秒の残響なら、上限の前に [`INAUDIBLE`] まで下がる。
pub(crate) const TAIL_LIMIT_SECONDS: u32 = 30;

/// 上限に着いた余韻を消す時間。20 Hz の音でも 2 周期かかる。
pub(crate) const TAIL_FADE: Smoothing = Smoothing::Ramp { ms: 100 };

/// 止めたトラックの余韻を、どこまで待って、どれだけかけて消すか (フレーム)。発音とクリップがなくなってから
/// `limit + fade` フレームめで、必ず終わる。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TailBound {
    /// 余韻だけになってから、消し始めるまで。
    pub limit: u32,
    /// 消し始めてから、消しきるまで。
    pub fade: u32,
}

impl TailBound {
    /// エンジンが使う長さ ([`TAIL_LIMIT_SECONDS`] と [`TAIL_FADE`])。
    #[must_use]
    pub fn at(rate: SampleRate) -> Self {
        Self {
            limit: TAIL_LIMIT_SECONDS.saturating_mul(rate.hz()),
            fade: TAIL_FADE.frames(rate),
        }
    }

    fn end(self) -> u64 {
        u64::from(self.limit) + u64::from(self.fade)
    }
}

/// 余韻が終わったかを見る間隔 (止めてからのフレーム数で数えるので、ブロックの切り方によらない)。
const TAIL_CHECK_FRAMES: u64 = 64;

impl Chain {
    /// 余韻だけのチェーンの先頭から、休ませてよいデバイスの数。
    ///
    /// 休ませてよいのは、前のデバイスがどれも休んでいて (入力が無音)、自分も何も出さないもの:
    ///
    /// - 無音を入れれば、ちょうど無音が出る ([`Unit::is_at_rest`])。値が動いている途中でもよい。
    /// - そこまでのデバイスの余韻が、うしろのデバイスを通って出口に着いても、[`INAUDIBLE`] に届かない。見積もりは、
    ///   値がもう動かないときのものなので、まだ余韻のあるデバイスから先に、動いている途中の値があれば、待つ。
    ///
    /// 全部を休ませてよければ、チェーンの余韻は終わり。並列のところがあるチェーンは、全部を 1 度に休ませる ([`layout`])。
    fn at_rest(&self) -> usize {
        if !self.layout.is_serial() {
            // 並列のところがあれば、全部か、なしか。
            let still = !self.layout.ramping() && !self.slots.iter().any(DeviceSlot::moving);
            let quiet = still && self.layout.reach(&self.slots) < INAUDIBLE;
            return if quiet { self.slots.len() } else { 0 };
        }
        let exact = self.slots.iter().take_while(|slot| slot.is_at_rest());
        let exact = exact.count();
        if self.slots.iter().skip(exact).any(DeviceSlot::moving) {
            return exact;
        }
        // デバイスごとの、うしろのデバイスをすべて通ったときの倍率。
        let mut behind = [1.0; MAX_SLOTS];
        let mut gain = 1.0;
        for (slot, behind) in self.slots.iter().zip(&mut behind).rev() {
            *behind = gain;
            gain *= slot.gain();
        }
        let mut quiet = exact;
        let mut reach = 0.0;
        for ((slot, behind), count) in self.slots.iter().zip(behind).zip(1..).skip(exact) {
            reach = slot.reach(reach);
            if reach * behind < INAUDIBLE {
                quiet = count;
            }
        }
        quiet
    }

    /// 休ませてよいデバイスを休ませる。どれも休んでいたら真。
    ///
    /// 前の並びからつなぎ終えるまでは、どれも休ませない: いまの並びが何も出さなくても、覚えるデバイスは、前の並びをまだ通っている音を
    /// 受け取り続けていて、休ませると、そのやまびこや残響が返ってこない。
    ///
    /// 前のデバイスが休むと、その残りが見積もりから消えて、次のデバイスも休ませてよくなることがある。だから、増えなくなるまで
    /// 繰り返す: 同じフレームで 2 度呼んでも結果は変わらず、余韻の終わりはブロックの切り方によらない。
    pub(super) fn settle(&mut self) -> bool {
        if self.crossing() {
            return false;
        }
        let mut rested = 0;
        loop {
            let count = self.at_rest();
            if count <= rested {
                return rested == self.slots.len();
            }
            for slot in self.slots.iter_mut().take(count) {
                if !slot.resting {
                    slot.restart(self.rate);
                    slot.resting = true;
                }
            }
            rested = count;
        }
    }

    /// 発音もクリップもないチェーンに、無音 `buf` (0 で埋めてある) を通す。余韻が終わったら、そこでまっさらに戻す。
    /// 返すのは、通したフレーム数: 余韻が続くかぎり `buf` の長さで、それより後ろは書かない。
    ///
    /// 終わりは、聞こえなくなったところ ([`Chain::settle`]) か、`bound` で消しきったフレームちょうど。どちらでも、その場で
    /// 状態をすべて捨てる: **終わったトラックがそれまでに出した音は、そのあとのどのサンプルにも影響しない。**
    pub(crate) fn ring(
        &mut self,
        around: Around<'_>,
        bound: TailBound,
        buf: &mut [Frame],
    ) -> usize {
        let (limit, end) = (u64::from(bound.limit), bound.end());
        let mut done = 0;
        while self.live {
            let rung = *self.rung.get_or_insert(0);
            if rung >= end || (rung.is_multiple_of(TAIL_CHECK_FRAMES) && self.settle()) {
                self.finish();
                break;
            }
            if rung == limit {
                self.fade.aim(0.0, bound.fade);
            }
            // 次に何かが起きるフレームの手前まで。
            let check = TAIL_CHECK_FRAMES - rung % TAIL_CHECK_FRAMES;
            let run = check.min(if rung < limit { limit } else { end } - rung);
            let left = buf.get_mut(done..).unwrap_or_default();
            let run = usize::try_from(run).map_or(left.len(), |run| run.min(left.len()));
            let Some(now) = left.get_mut(..run).filter(|now| !now.is_empty()) else {
                break;
            };
            self.process(around.later(done), now);
            self.rung = Some(rung + run as u64);
            done += run;
        }
        done
    }
}
