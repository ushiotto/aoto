//! アナログの発音を、まとめて並べて鳴らすところ。

use super::Pool;
use crate::voices::analog::choir;
use crate::voices::moving::Moves;
use crate::voices::source::{Bus, Voice};

impl Pool {
    /// 横に並べて鳴らす発音 (アナログ) の、次の `out` の長さだけのフレームを足す。順は [`render`](Self::render) と同じで、
    /// 鳴り終わった置き場は、そちらが空ける。返すものも同じ。
    pub(super) fn sing(&mut self, out: &mut Bus<'_>) -> usize {
        // ほかの音源のトラックでは、鳴っているものを 1 度ずつ見るだけ。
        let marked = |bits: u64| (0..64_usize).filter(move |index| bits >> index & 1 == 1);
        let held = marked(self.voiced).any(|index: usize| {
            let voice = self.slots.get(index).and_then(|own| own.voice.as_ref());
            voice.is_some_and(Voice::is_analog)
        });
        let tail = marked(self.fading).any(|index: usize| {
            let voice = self.tails.get(index).and_then(|own| own.as_ref());
            voice.is_some_and(|(own, ..)| own.is_analog())
        });
        if !held && !tail {
            return 0;
        }
        let (tide, now) = (out.tide, self.sways.now);
        let (mine, theirs) = self.sways.split(tide);
        let held = self.slots.iter_mut().zip(mine).filter_map(|(own, sway)| {
            let sweep = sway.sweep(tide, &own.birth, now);
            Some((own.voice.as_mut()?.analog()?, None, sweep))
        });
        let tails = self.tails.iter_mut().zip(theirs).filter_map(|(own, sway)| {
            let (voice, fade, birth) = own.as_mut()?;
            let sweep = sway.sweep(tide, birth, now);
            Some((voice.analog()?, Some(fade), sweep))
        });
        choir(
            held.chain(tails),
            out.moves.and_then(Moves::analog),
            out.mono,
        )
    }
}
