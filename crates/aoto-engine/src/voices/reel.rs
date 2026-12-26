//! オーディオクリップの発音: 1 周 (クリップの頭から、次に頭へ戻るまで) に 1 つ。
//!
//! 読み方は、サンプラーの発音 ([`Sampler`]) と同じもの (同じ補間、同じつなぎめ)。違うのは、次のところ:
//!
//! - **鳴り終わっても、周の終わりまで残る。** 音がクリップより短ければ、残りは何も足さない (計算もしない)。残しておくのは、
//!   「もう鳴り終わった」と「まだ音が届いていない」を見分けるため: 計画を取り替えても、テンポを変えても、鳴り終わった音の
//!   終わりが、もう 1 度鳴ることはない。
//! - **鳴らし方を変えると、すぐ効く。** ファイルの同じところから、新しい鳴らし方の発音を立ち上げ、前の発音は同じ長さで消す
//!   ([`Reel::recut`])。どちらも直線なので、同じ音なら和は変わらず、違う音でも段差ができない。

use aoto_core::{AudioClip, FrameSpan, SampleRate};
use aoto_pcm::Sample;

use super::sampler::{Patch, Sampler};
use super::source::{Fade, Tuning};
use crate::chain::Frame;

/// 発音の途中から鳴らし始めるときの、立ち上がり ([`Fade`] を裏返したもの)。
#[derive(Debug, Clone, Copy)]
struct Entry {
    done: u32,
    over: u32,
}

impl Entry {
    /// 立ち上げない。
    const OPEN: Self = Self { done: 0, over: 0 };

    const fn left(self) -> u32 {
        self.over - self.done
    }

    /// いまの倍率を返してから 1 フレーム進む。
    fn tick(&mut self) -> f64 {
        if self.left() == 0 {
            return 1.0;
        }
        let gain = f64::from(self.done) / f64::from(self.over);
        self.done += 1;
        gain
    }
}

#[derive(Debug, Clone)]
pub(super) struct Reel {
    sampler: Sampler,
    entry: Entry,
}

impl Reel {
    /// 周の頭から `age` フレームめのところから鳴らす。途中からなら、立ち上げる。
    pub(super) fn at(patch: &Patch, tuning: &Tuning, age: u64) -> Option<Self> {
        let over = if age == 0 { 0 } else { tuning.fade_frames() };
        Some(Self {
            sampler: Sampler::reel(patch, tuning.kernels(), age)?,
            entry: Entry { done: 0, over },
        })
    }

    pub(super) fn patch(&self) -> &Patch {
        self.sampler.patch()
    }

    /// 鳴らし方を `patch` に変えた発音。ファイルの同じところから続ける。`cross` なら立ち上げる (前の発音を、同じ長さで消す)。
    pub(super) fn recut(&self, patch: &Patch, cross: bool, tuning: &Tuning) -> Option<Self> {
        let over = if cross { tuning.fade_frames() } else { 0 };
        Some(Self {
            sampler: self.sampler.recut(patch)?,
            entry: if cross {
                Entry { done: 0, over }
            } else {
                Entry::OPEN
            },
        })
    }

    /// まだ 1 フレームも鳴っていない発音を、`patch` の鳴らし方に替える。
    pub(super) fn swap(&self, patch: &Patch) -> Option<Self> {
        Some(Self {
            sampler: self.sampler.recut(patch)?,
            entry: self.entry,
        })
    }

    pub(super) fn release(&mut self) {
        self.sampler.stop();
    }

    /// 消音したあとで、もう何も鳴らない。
    pub(super) fn done(&self) -> bool {
        self.sampler.is_released() && self.sampler.done()
    }

    /// 音が鳴り終わっているか (周の終わりを待っているだけ)。
    pub(super) fn is_spent(&self) -> bool {
        self.sampler.done()
    }

    /// 次の `out.len()` フレームを足す。返すのは、音を足したフレーム数。
    pub(super) fn render(&mut self, mut fade: Option<&mut Fade>, out: &mut [Frame]) -> usize {
        let rising = usize::try_from(self.entry.left()).unwrap_or(usize::MAX);
        let (rising, rest) = out.split_at_mut(rising.min(out.len()));
        for (count, frame) in rising.iter_mut().enumerate() {
            let mut one = [[0.0; 2]];
            if self.sampler.render(fade.as_deref_mut(), &mut one) == 0 {
                return count;
            }
            let gain = self.entry.tick();
            let ([l, r], [[left, right]]) = (frame, one);
            *l += left * gain;
            *r += right * gain;
        }
        rising.len() + self.sampler.render(fade, rest)
    }
}

impl Patch {
    /// オーディオクリップ `audio` を、`rate` のエンジンで鳴らす 1 組。区間がファイルの外なら `None` (何も鳴らない)。
    pub(crate) fn of_clip(audio: &AudioClip, sample: &Sample, rate: SampleRate) -> Option<Self> {
        let spans = audio.spans(sample.frames() as u64)?;
        let FrameSpan { start, end } = spans.region;
        let repeated = spans.repeated.map(|span| (span.start, span.end));
        let mut patch = Self::tape(sample, (start, end), rate)?;
        patch.begin(spans.start);
        patch.fade(audio.fade_in_ms, audio.fade_out_ms, rate);
        if let Some(repeated) = repeated {
            patch.repeat(repeated, audio.loop_fade_ms);
        }
        patch.pitch(f64::from(audio.transpose) + f64::from(audio.fine) / 100.0);
        patch.level(audio.gain_db);
        Some(patch)
    }
}
