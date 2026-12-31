//! 曲の配置のフェードを、オーディオクリップの発音 ([`super::reel`]) に掛ける大きさ。
//!
//! - **移っていくあいだ、前の音は、そのときの大きさのまま。** 新しい音だけが、自分の配置のフェードに従う。離した音も、離したときのまま消える。
//!   だから、境でも、ループの折り返しでも、前の音が新しい配置の 0 から始まるフェードで切れることはない。
//! - **鳴らしながらフェードを直すと、新しい大きさへ寄っていく** (交代と同じ 1 ms)。発音は、始め直さない。

use crate::song::fade::{Fading, Slope};

/// 直す前の大きさから、直したあとの大きさへ寄っていく途中。
#[derive(Debug, Clone, Copy)]
struct Glide {
    /// 始めの差。
    by: f64,
    done: u32,
    over: u32,
}

impl Glide {
    fn left(&self) -> f64 {
        self.by * (1.0 - f64::from(self.done) / (f64::from(self.over) + 1.0))
    }
}

#[derive(Debug, Clone)]
pub(super) struct Shade {
    /// いまの音の配置のフェード。
    slope: Option<Slope>,
    /// いまの音に、最後に掛けた大きさ。
    gain: f64,
    /// 混ぜている途中の、前の音の大きさ。
    old: f64,
    glide: Option<Glide>,
}

impl Default for Shade {
    fn default() -> Self {
        Self {
            slope: None,
            gain: 1.0,
            old: 1.0,
            glide: None,
        }
    }
}

impl Shade {
    /// 前の音の大きさ。
    pub(super) const fn old(&self) -> f64 {
        self.old
    }

    /// いまの音が、前の音になる。
    pub(super) const fn leave(&mut self) {
        self.old = self.gain;
    }

    /// 新しい音が、`fade` の配置で始まる。
    pub(super) fn enter(&mut self, fade: Option<&Fading<'_>>) {
        self.slope = fade.and_then(|fade| fade.slope);
        self.glide = None;
    }

    /// 同じ音のまま、配置のフェードが `fade` のものになった。`over` フレームで寄っていく。
    pub(super) fn follow(&mut self, fade: Option<&Fading<'_>>, over: u32) {
        let slope = fade.and_then(|fade| fade.slope);
        if slope == self.slope {
            return;
        }
        if let Some(fade) = fade {
            let beat = fade.beat();
            let at = |slope: Option<Slope>| slope.map_or(1.0, |slope| slope.gain(beat));
            let left = self.glide.map_or(0.0, |glide| glide.left());
            let by = at(self.slope) + left - at(slope);
            self.glide = (by != 0.0).then_some(Glide { by, done: 0, over });
        }
        self.slope = slope;
    }

    /// `frames` フレームのあいだ、掛けても変わらないか。`follows` は、いまの音が `fade` の配置のものか (そうでなければ、いまの大きさのまま)。
    /// 変わらなければ、大きさを計算せずに書ける。
    pub(super) fn is_open(
        &mut self,
        fade: Option<&Fading<'_>>,
        follows: bool,
        frames: usize,
    ) -> bool {
        if !follows {
            return self.gain == 1.0;
        }
        let open = self.glide.is_none() && fade.is_none_or(|fade| fade.is_flat(frames));
        if open {
            self.gain = 1.0;
        }
        open
    }

    /// 次の `gains.len()` フレームの、いまの音の大きさを書く。
    pub(super) fn write(&mut self, fade: Option<&Fading<'_>>, follows: bool, gains: &mut [f64]) {
        if !follows {
            gains.fill(self.gain);
            return;
        }
        gains.fill(1.0);
        if let Some((fade, slope)) = fade.and_then(|fade| Some((fade, fade.slope?))) {
            for (gain, beat) in gains.iter_mut().zip(fade.beats()) {
                *gain = slope.gain(beat);
            }
        }
        if let Some(glide) = &mut self.glide {
            for gain in gains.iter_mut() {
                glide.done += 1;
                if glide.done > glide.over {
                    break;
                }
                *gain += glide.left();
            }
            if glide.done >= glide.over {
                self.glide = None;
            }
        }
        self.gain = gains.last().copied().unwrap_or(self.gain);
    }
}
