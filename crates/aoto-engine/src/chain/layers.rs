//! 並べ替えの前の並び ([`Layer`]) と、いまの並びへのつなぎ。

use aoto_core::SampleRate;

use super::layout::Layout;
use super::slot::{DeviceSlot, Joint};
use super::{ceiling, pass, Around, Chain, Frame, Smoothed, MAX_EFFECTS, PIECE};
use crate::route::{slowest_device, SWITCH};

#[cfg(doc)]
use crate::chain::history::Tanks;

/// 並べ替えの途中で、つなぎ終えていない前の並びを、いくつまで鳴らしておくか。埋まっているあいだは、いまの並びはつなぎ始めずに待つ:
/// 次に変わったら、まだ聞こえていない、いまの並びが置き換わる。[`SWITCH`] のあいだにこれより多く並べ替えなければ、待たない。
pub(super) const MAX_LAYERS: usize = 5;

/// 並べ替える前の並び (並列のところの形が変わる前も)。次の並びへつなぎ終えるまで、同じ音を通し続ける。
#[derive(Debug)]
pub(super) struct Layer {
    pub(super) slots: Vec<DeviceSlot>,
    pub(super) layout: Layout,
    /// 次の並びへつなぎ始めるまでの、残りのフレーム数。遅れのあるデバイスには、動かす前にそこを通った音が残っている:
    /// それが次の並びを出きるまで待つ。
    wait: u32,
    /// あと何フレームまで、待つのを延ばしてよいか ([`Chain::postpone`])。合わせて [`longest_cross`] まで。
    room: u32,
    /// 次の並び (次の [`Layer`]。最後なら、いまの並び) の割合。
    next: Smoothed,
}

impl Layer {
    /// まだ、つなぎ終えていないか。
    pub(super) const fn sounds(&self) -> bool {
        self.wait > 0 || self.next.ramping()
    }

    /// 待つのもつなぐのも、次に区切りが来るまでの、残りのフレーム数。
    const fn left(&self) -> u32 {
        if self.wait > 0 {
            self.wait
        } else {
            self.next.left()
        }
    }

    /// つなぎ終えたことにする。
    pub(super) fn finish(&mut self) {
        self.wait = 0;
        self.next.arrive();
    }

    /// この並びの音 `heard` を、次の並びの音 `next` へつなぐ。長さは [`Layer::left`] まで。つなぎ終えたら、ちょうど `next`。
    fn blend(&mut self, heard: &mut [Frame], next: &[Frame]) {
        if self.wait > 0 {
            let frames = u32::try_from(next.len()).unwrap_or(u32::MAX);
            self.wait = self.wait.saturating_sub(frames);
            return;
        }
        for (heard, next) in heard.iter_mut().zip(next) {
            self.next.advance();
            for (x, next) in heard.iter_mut().zip(next) {
                *x = if self.next.ramping() {
                    *x + self.next.current() * (*next - *x)
                } else {
                    *next
                };
            }
        }
    }
}

/// 並べ替えで、つなぎ始めるまでに待つ長さの上限。
pub(super) fn longest_cross(rate: SampleRate) -> u32 {
    let effects = u32::try_from(MAX_EFFECTS).unwrap_or(u32::MAX);
    slowest_device(rate).saturating_mul(effects)
}

impl Chain {
    /// 前の並びの置き場が埋まっているか。そのあいだは、いまの並びはつなぎ始めない ([`Self::cross`])。
    fn is_full(&self) -> bool {
        self.layers.iter().filter(|layer| layer.sounds()).count() >= MAX_LAYERS
    }

    /// いまの並びが、鳴っている音を決めているか。まだ待たれていて聞こえていないなら、並べ替えたときに飛ばしてよい。
    pub(super) fn is_heard(&self) -> bool {
        let last = self.layers.iter().rfind(|layer| layer.sounds());
        let begun = last.is_none_or(|last| last.wait == 0 && !self.is_full());
        begun || ceiling::is_holding(&self.slots)
    }

    /// `old` から、どちらでつなぐか。
    pub(super) fn joint(&self, old: &Self) -> Joint {
        let serial = self.layout.is_serial() && old.layout.is_serial();
        if serial && self.reorders(old) {
            Joint::Reorder
        } else if !serial && self.reshapes(old) {
            Joint::Reshape
        } else {
            Joint::Devices
        }
    }

    /// 続けているデバイスの順が、`old` と違うか。
    fn reorders(&self, old: &Self) -> bool {
        let places = self.slots.iter().filter_map(|slot| {
            let mut slots = old.slots.iter();
            slots.position(|old| slot.is_of(old) && !old.is_gone())
        });
        !places.is_sorted()
    }

    /// 並列のところがあるか、あったチェーンで、並びか形が `old` と違うか。挿したものも、抜いたものも、違いに数える: 道の遅れが
    /// 変わるので、そこだけではつなげない。
    fn reshapes(&self, old: &Self) -> bool {
        let same = |(own, old): (&DeviceSlot, &DeviceSlot)| own.is_of(old) && !old.leaving;
        self.slots.len() != old.slots.len()
            || !self.slots.iter().zip(&old.slots).all(same)
            || !self.layout.is_like(&old.layout)
    }

    /// つなぎ終えていない前の並びを引き継ぐ。並びごとつなぐなら、`old` のいまの並びも、その最後に加える。確保も解放もしない:
    /// つなぎ終えた並びは `old` に残り、制御側へ返る。置き場 ([`MAX_LAYERS`]) が埋まっているあいだは、いまの並びのつなぎを
    /// 始めない ([`Self::cross`]) ので、まだ聞こえている並びを手放すことはない (まだ聞こえていない並びの末尾のリミッターが、もう前の音を
    /// 収めているとき ([`ceiling::is_holding`]) だけは、置き換えられずに溢れることがあり、いちばん古い並びから手放す。前からいる
    /// リミッターが末尾に来たときも同じ)。
    pub(super) fn keep_layers(&mut self, old: &mut Self, joint: Joint) {
        let heard = old.is_heard();
        let kept = old.layers.iter().filter(|layer| layer.sounds()).count();
        let pushed = joint != Joint::Devices && heard;
        let extra = (kept + usize::from(pushed)).saturating_sub(MAX_LAYERS);
        let sounding = old.layers.iter_mut().filter(|layer| layer.sounds());
        for layer in sounding.skip(extra) {
            self.layers.push(Layer {
                slots: std::mem::take(&mut layer.slots),
                layout: std::mem::take(&mut layer.layout),
                ..*layer
            });
        }
        if joint == Joint::Devices {
            self.postpone(old);
            return;
        }
        if heard {
            let mut next = Smoothed::at(0.0);
            next.aim(1.0, SWITCH.frames(self.rate));
            for slot in &mut old.slots {
                slot.unit.fork();
            }
            self.layers.push(Layer {
                slots: std::mem::take(&mut old.slots),
                layout: std::mem::take(&mut old.layout),
                wait: 0,
                room: 0,
                next,
            });
        }
        // 鍵を待つぶんがとても長いときは、履歴の置き場 ([`Tanks`]) が枝を覚えていられる長さまでしか待たない。
        let mut late = self.layout.leaves().min(longest_cross(self.rate));
        if joint == Joint::Reshape {
            // 置き直した値 ([`DeviceSlot::place`]) は、向かう途中を飛ばす: それが聞こえないうちに。
            let wires = self.slots.iter().flat_map(|slot| &slot.wires);
            late = wires.map(|wire| wire.pace.ramp).fold(late, u32::max);
        }
        if let Some(last) = self.layers.last_mut() {
            last.wait = late;
            last.room = longest_cross(self.rate).saturating_sub(late);
            for slot in &mut self.slots {
                let twin = last.slots.iter().find(|twin| slot.is_of(twin));
                // 余韻の途中で休んだものは、もう何も書かない。つなぐと、いまの並びのものを、無音のために起こしてしまう。
                if let Some(twin) = twin.filter(|twin| !twin.is_shut() && !twin.resting) {
                    slot.unit.join(&twin.unit, late, SWITCH.frames(self.rate));
                } else if !slot.resting {
                    slot.unit.miss_for(late);
                }
            }
        }
    }

    /// いまの並びが、つなぎ始めるのを待っているあいだに、デバイスを挿したか、遅れが延びた。動かす前の音の残りが、そのぶん
    /// 遅れて出てくるので、待つのも、そのぶん延ばす。覚える音も、並びと一緒に待ち、挿したものとバイパスを解いたものは、並びが
    /// 聞こえ始めてから覚える。
    ///
    /// 延びたり縮んだりし続けても、延ばすのは、合わせて履歴の置き場 ([`Tanks`]) が枝を覚えていられる長さまで: 動かした並びが、
    /// いつまでも聞こえないことはない。
    fn postpone(&mut self, old: &Self) {
        let Some(last) = self.layers.last_mut().filter(|last| last.wait > 0) else {
            return;
        };
        let longer = self.slots.iter().map(|slot| {
            let before = old.slots.iter().find(|old| slot.is_of(old));
            let before = before.map_or(0, |old| old.plan.delay);
            slot.plan.delay.saturating_sub(before)
        });
        let longer = longer.sum::<u32>().min(last.room);
        if longer > 0 {
            last.room -= longer;
            last.wait += longer;
            for slot in &mut self.slots {
                slot.unit.hold(last.wait);
            }
        }
        for slot in &mut self.slots {
            let new = !old.slots.iter().any(|old| slot.is_of(old));
            if !slot.resting && (new || slot.gate.current() <= 0.0) {
                slot.unit.miss_for(last.wait);
            }
        }
    }

    /// 並べ替える前の並びから、つなぐ途中か。
    pub(super) fn crossing(&self) -> bool {
        self.layers.iter().any(Layer::sounds)
    }

    /// 並べ替えの途中なら、つなぎ終えるフレームまで、前の並びといまの並びの両方に通して、つなぐ。返すのは、書いたフレーム数。
    pub(super) fn cross(&mut self, around: Around<'_>, buf: &mut [Frame]) -> usize {
        let mut done = 0;
        loop {
            // 天井をエンベロープが動かすかもしれないなら、どのフレームで動き出すかは、通してみるまで分からない。
            let moves = around.drive.is_some() || self.ceiling_moves();
            let piece = if moves { 1 } else { PIECE };
            let full = self.is_full();
            let sounding = self.layers.iter().filter(|layer| layer.sounds());
            let left = sounding.map(Layer::left).min();
            let left = left.and_then(|left| usize::try_from(left).ok());
            let rest = buf.get_mut(done..).unwrap_or_default();
            let run = left.unwrap_or(0).min(piece).min(rest.len());
            let (mut input, mut heard, mut other) =
                ([[0.0; 2]; PIECE], [[0.0; 2]; PIECE], [[0.0; 2]; PIECE]);
            let (Some(now), Some(input), Some(heard), Some(other)) = (
                rest.get_mut(..run).filter(|now| !now.is_empty()),
                input.get_mut(..run),
                heard.get_mut(..run),
                other.get_mut(..run),
            ) else {
                return done;
            };
            input.copy_from_slice(now);
            // いちばん古い並びから順に、次の並びへつないでいく。
            let mut before: Option<&mut Layer> = None;
            let mut governed = true;
            for layer in self.layers.iter_mut().filter(|layer| layer.sounds()) {
                other.copy_from_slice(input);
                let slots = (&mut *layer.slots, &mut layer.layout);
                pass(slots, around.later(done), self.rate, other);
                if let Some(before) = before.take() {
                    ceiling::hold(&mut layer.slots, heard);
                    before.blend(heard, other);
                    let own = (&*layer.slots, layer.layout.tail());
                    governed = ceiling::finish(own, governed, heard);
                } else {
                    heard.copy_from_slice(other);
                }
                before = Some(layer);
            }
            if let Some(before) = before.as_mut().filter(|_| full) {
                // 置き場が空くまで、つなぎ始めない。覚える音も、並びと一緒に待つ。
                let run = u32::try_from(run).unwrap_or(u32::MAX);
                before.wait = before.wait.max(run);
                for slot in &mut self.slots {
                    slot.unit.hold(run);
                }
            }
            let slots = (&mut *self.slots, &mut self.layout);
            pass(slots, around.later(done), self.rate, now);
            if let Some(before) = before {
                ceiling::hold(&mut self.slots, heard);
                before.blend(heard, now);
                let own = (&*self.slots, self.layout.tail());
                ceiling::finish(own, governed, heard);
            }
            now.copy_from_slice(heard);
            done += run;
            // つなぎ終えた並びより古い並びは、もう聞こえていない。待つ長さは並びごとに違うので、あとから始めたつなぎが先に終わる
            // ことがある: 残しておくと、消えたはずの並びが、いまの並びに直接混ざって、音が飛ぶ。
            let mut newer = self.layers.iter_mut().rev();
            if newer.any(|layer| !layer.sounds()) {
                newer.for_each(Layer::finish);
            }
        }
    }
}
