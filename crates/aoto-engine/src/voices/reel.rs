//! オーディオクリップの発音: トラックに 1 つ。
//!
//! 読み方は、サンプラーの発音 ([`Sampler`]) と同じもの (同じ補間、同じつなぎめ)。違うのは、次のところ:
//!
//! - **鳴り終わっても、周の終わりまで残る。** 音がクリップより短ければ、残りは何も足さない (計算もしない)。残しておくのは、
//!   「もう鳴り終わった」と「まだ音が届いていない」を見分けるため: 計画を取り替えても、テンポを変えても、鳴り終わった音の
//!   終わりが、もう 1 度鳴ることはない。
//! - **鳴らし方を変えると、すぐ効く。** ファイルの同じところから、新しい鳴らし方で続ける ([`Reel::recut`])。
//!
//! # 交代
//!
//! 鳴っている音が別の音に替わるとき (別のクリップ、次の周、頭出し、差し替え、編集) は、いま鳴っている音と新しい音を、**足して 1 に
//! なる重み**で混ぜる ([`Mix`])。同じ音どうしなら大きさは変わらず、違う音でも段差ができず、どちらか大きいほうを超えない。
//!
//! - 長さは [`super::STEAL_FADE_SECONDS`]。新しい音の重みは、はじめほど速く増える: 境界ちょうどの打音のアタックを、なるべく
//!   残す。
//! - 頭から始まる音で、前の音が先に鳴り終わるなら、混ぜるのはそこまで。**前の音がなければ、混ぜない**: 録音されたアタックが、
//!   そのまま出る。
//! - 混ぜているあいだに、また替わったら、**混ぜ終わるまで待つ** ([`Want`]。1 ms まで。何度替わっても、最後のものだけ)。待っていた音は、
//!   待たずに始まっていたら読んでいるはずのところから鳴る。だから、いくら短い周でも、いくら続けて編集しても、計算するのは
//!   2 つまでで、重みの和は 1 のまま。

use aoto_core::{AudioClip, SampleRate};
use aoto_pcm::Sample;

use super::kernel::Kernels;
use super::sampler::{Patch, Regions, Sampler};
use super::source::Tuning;
use crate::chain::Frame;

/// 混ぜるときに、1 度に計算するフレーム数。
const MIXED_AT_ONCE: usize = 64;

/// いま鳴っている音から、新しい音へ移る途中。
#[derive(Debug, Clone, Copy)]
struct Mix {
    done: u32,
    over: u32,
}

impl Mix {
    const fn left(self) -> u32 {
        self.over - self.done
    }

    /// 前の音の重みを返してから 1 フレーム進む。新しい音の重みは、1 からこれを引いたもの。
    fn tick(&mut self) -> f64 {
        self.done += 1;
        let left = 1.0 - f64::from(self.done) / (f64::from(self.over) + 1.0);
        left * left
    }
}

/// 次に鳴らすもの。いま混ぜている途中なら、混ぜ終わってから。
#[derive(Debug, Clone)]
enum Want {
    /// `age` フレーム前に始まったはずの周を鳴らす。
    Start {
        patch: Patch,
        age: u64,
        kernels: &'static Kernels,
    },
    /// いまの音を、この鳴らし方で続ける。
    Recut(Patch),
}

impl Want {
    const fn patch(&self) -> &Patch {
        match self {
            Self::Start { patch, .. } | Self::Recut(patch) => patch,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub(super) struct Reel {
    /// いま鳴らしている (混ぜている途中なら、移っていく先の) 音。
    now: Option<Sampler>,
    /// その、計画どおりの鳴らし方 (`now` のものは、立ち上げを省いていることがある)。
    played: Option<Patch>,
    /// 混ぜている途中の、前の音。
    old: Option<Sampler>,
    mix: Option<Mix>,
    want: Option<Want>,
    /// 離したか。次に書くフレームから消え始める: 同じフレームで次の音が始まるなら、消さずに、そこから混ぜる。
    released: bool,
    stopped: bool,
    fade_frames: u32,
}

impl Reel {
    /// これから鳴らす (なければ、いま鳴らしている) 鳴らし方。
    pub(super) fn patch(&self) -> Option<&Patch> {
        let want = self.want.as_ref().map(Want::patch);
        want.or(self.played.as_ref())
    }

    /// 次に書くフレームから、`patch` の、周の頭から `age` フレームめのところに替わる。何も鳴っていなくて、途中からなら、立ち上げる。
    pub(super) fn turn_to(&mut self, patch: &Patch, age: u64, tuning: &Tuning) {
        self.want = Some(Want::Start {
            patch: patch.clone(),
            age,
            kernels: tuning.kernels(),
        });
        self.fade_frames = tuning.fade_frames();
        self.released = false;
    }

    /// 鳴らし方を `patch` に変える。ファイルの同じところから続ける。変わっていなければ、何もしない。
    pub(super) fn recut(&mut self, patch: &Patch) {
        if self.patch() == Some(patch) {
            return;
        }
        self.want = match self.want.take() {
            Some(Want::Start { age, kernels, .. }) => Some(Want::Start {
                patch: patch.clone(),
                age,
                kernels,
            }),
            Some(Want::Recut(_)) | None => Some(Want::Recut(patch.clone())),
        };
    }

    /// 離す。まだ鳴り始めていない音は、鳴らさない。
    pub(super) fn release(&mut self) {
        if !self.released {
            self.want = None;
            self.released = true;
            self.stopped = false;
        }
    }

    /// 1 フレームでも鳴らしたか。
    pub(super) const fn has_begun(&self) -> bool {
        self.now.is_some()
    }

    /// 混ぜている途中の、前の音の数 (0 か 1)。
    pub(super) fn fading(&self) -> u64 {
        u64::from(self.old.is_some())
    }

    /// 消音したあとで、もう何も鳴らない。
    pub(super) fn done(&self) -> bool {
        let silent = |voice: &Option<Sampler>| voice.as_ref().is_none_or(Sampler::done);
        self.released && self.want.is_none() && silent(&self.now) && silent(&self.old)
    }

    /// 待っているものへ移り始める。
    fn turn(&mut self) {
        match self.want.take() {
            None => {}
            Some(Want::Start {
                patch,
                age,
                kernels,
            }) => {
                let before = self.now.take().filter(|voice| !voice.done());
                let over = match &before {
                    _ if age > 0 => self.fade_frames,
                    Some(voice) => voice.frames_left().min(self.fade_frames),
                    None => 0,
                };
                // 前の音が最後まで受け止めるなら、区間の途中から始まる音も、自分では立ち上げない (2 重に下げない)。
                let own_edge = before.is_none() || over < self.fade_frames;
                self.now = Sampler::reel(&patch, kernels, age, own_edge);
                self.played = Some(patch);
                self.begin_mix(before, over);
            }
            Some(Want::Recut(patch)) => {
                let Some(before) = self.now.take() else {
                    return;
                };
                self.now = before.recut(&patch);
                self.played = Some(patch);
                if !before.done() {
                    self.begin_mix(Some(before), self.fade_frames);
                }
            }
        }
    }

    fn begin_mix(&mut self, before: Option<Sampler>, over: u32) {
        if over > 0 {
            self.old = before;
            self.mix = Some(Mix { done: 0, over });
        }
    }

    /// 次の `out.len()` フレームを足す。返すのは、音を足したフレーム数。
    pub(super) fn render(&mut self, mut out: &mut [Frame]) -> usize {
        let (mut at, mut lived) = (0, 0);
        while !out.is_empty() {
            if self.mix.is_none() {
                self.turn();
            }
            if self.released && !self.stopped {
                self.stopped = true;
                for voice in [&mut self.now, &mut self.old].into_iter().flatten() {
                    voice.stop();
                }
            }
            let run = self.mix.map_or(usize::MAX, |mix| mix.left() as usize);
            let run = run.min(out.len());
            let (part, rest) = std::mem::take(&mut out)
                .split_at_mut_checked(run)
                .unwrap_or_default();
            let sounded = self.render_part(part);
            if sounded > 0 {
                lived = at + sounded;
            }
            if let Some(Want::Start { age, .. }) = &mut self.want {
                *age = age.saturating_add(part.len() as u64);
            }
            at += part.len();
            out = rest;
        }
        lived
    }

    /// 混ぜ終わるところを越えない `out` を足す。
    fn render_part(&mut self, out: &mut [Frame]) -> usize {
        let Some(mut mix) = self.mix else {
            let now = self.now.as_mut();
            return now.map_or(0, |voice| voice.render(None, out));
        };
        let (mut at, mut lived) = (0, 0);
        for part in out.chunks_mut(MIXED_AT_ONCE) {
            let mut heard = [[[0.0; 2]; MIXED_AT_ONCE]; 2];
            let [now, old] = &mut heard;
            for (voice, own) in [(&mut self.now, &mut *now), (&mut self.old, &mut *old)] {
                let own = own.get_mut(..part.len()).unwrap_or_default();
                let sounded = voice.as_mut().map_or(0, |voice| voice.render(None, own));
                if sounded > 0 {
                    lived = lived.max(at + sounded);
                }
            }
            for (([l, r], now), old) in part.iter_mut().zip(now).zip(old) {
                let fading = mix.tick();
                *l += now[0] * (1.0 - fading) + old[0] * fading;
                *r += now[1] * (1.0 - fading) + old[1] * fading;
            }
            at += part.len();
        }
        self.mix = (mix.left() > 0).then_some(mix);
        if self.mix.is_none() {
            self.old = None;
        }
        lived
    }
}

/// オーディオクリップ `audio` を、`rate` のエンジンで頭から鳴らすときの、立ち上がりと、終わりの消える部分の長さ (ファイルのフレーム)。
/// 鳴らないなら `None`。画面の波形のフェードを、発音そのものと突き合わせるためのもの。
#[must_use]
pub fn clip_slopes(audio: &AudioClip, sample: &Sample, rate: SampleRate) -> Option<[f64; 2]> {
    let patch = Patch::of_clip(audio, sample, rate)?;
    Sampler::reel(&patch, Kernels::shared(), 0, false).map(|voice| voice.slopes())
}

impl Patch {
    /// オーディオクリップ `audio` を、`rate` のエンジンで鳴らす 1 組。区間がファイルの外なら `None` (何も鳴らない)。
    pub(crate) fn of_clip(audio: &AudioClip, sample: &Sample, rate: SampleRate) -> Option<Self> {
        let (start, regions) = Regions::of_clip(audio, sample.frames() as u64, sample.rate())?;
        let mut patch = Self::tape(sample, (regions.start, regions.end), rate)?;
        patch.begin(start);
        patch.fade(audio.fade_in_ms, audio.fade_out_ms, rate);
        if let Some(repeated) = regions.repeated {
            patch.repeat(repeated);
        }
        patch.pitch(f64::from(audio.transpose) + f64::from(audio.fine) / 100.0);
        patch.level(audio.gain_db);
        Some(patch)
    }
}
