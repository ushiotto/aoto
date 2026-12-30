//! シンセ (FM、ウェーブテーブル) の発音の音量。形はサンプラーと同じ設定値から作る。
//!
//! 仕事はまとめて ([`BATCH`] フレームずつ) する。状態は 1 フレームずつ同じ順に進めるので、区切り方によって出力は変わらない。

use std::ops::Range;

use aoto_core::{SampleRate, SamplerSettings};

use super::envelope::{Contour, Envelope};
use super::sampler::{frames, gain_of};
use super::source::Fade;

/// ノート 1 つ (velocity 127) の大きさ。saw と同じ。
pub(super) const SYNTH_AMP: f64 = 0.2;
pub(super) const BATCH: usize = 32;

/// 音量の形。時間はエンジンのフレーム。
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Loudness {
    pub(super) contour: Contour,
    pub(super) release: u32,
    pub(super) gain: f64,
}

impl Loudness {
    pub(super) fn of(sampler: &SamplerSettings, rate: SampleRate) -> Self {
        Self {
            contour: Contour {
                attack: frames(sampler.smp_attack_ms, rate),
                decay: frames(sampler.smp_decay_ms, rate),
                sustain: f64::from(sampler.smp_sustain),
            },
            release: frames(sampler.smp_release_ms, rate).max(1),
            gain: gain_of(sampler.smp_gain_db),
        }
    }
}

/// 発音 1 つの音量。
#[derive(Debug, Clone, Copy)]
pub(super) struct Amp {
    loudness: Loudness,
    envelope: Envelope,
    level: f64,
}

impl Amp {
    /// 発音から `age` フレームめ。
    pub(super) fn at(loudness: Loudness, velocity: f64, age: u64) -> Self {
        Self {
            loudness,
            envelope: Envelope::at(&loudness.contour, age),
            level: velocity * SYNTH_AMP * loudness.gain,
        }
    }

    pub(super) fn release(&mut self) {
        self.envelope.release(self.loudness.release);
    }

    pub(super) fn is_done(&self) -> bool {
        self.envelope.is_done()
    }

    /// 次の `room` フレーム ([`BATCH`] まで) の音量と、そのうち鳴っているフレーム数 (鳴り終わるか、`fade` が消えきるまで)。
    #[inline]
    pub(super) fn levels(
        &mut self,
        mut fade: Option<&mut Fade>,
        room: usize,
    ) -> ([f64; BATCH], usize) {
        let mut levels = [0.0; BATCH];
        let mut count = 0;
        for level in levels.iter_mut().take(room) {
            if self.envelope.is_done() {
                if let Some(fade) = fade {
                    fade.finish();
                }
                break;
            }
            let gain = match fade.as_deref_mut().map(Fade::tick) {
                Some(None) => break,
                Some(Some(gain)) => gain,
                None => 1.0,
            };
            *level = self.envelope.tick(&self.loudness.contour) * self.level * gain;
            count += 1;
        }
        (levels, count)
    }

    /// `waves` が返す波 (渡した範囲のぶん。長さは [`BATCH`] まで) に音量をかけて、`out` に足す。
    /// 足したフレーム数 (鳴り終わるか、`fade` が消えきるまで) を返す。
    #[inline]
    pub(super) fn render(
        &mut self,
        mut fade: Option<&mut Fade>,
        out: &mut [f64],
        mut waves: impl FnMut(Range<usize>) -> [f64; BATCH],
    ) -> usize {
        let mut written = 0;
        for chunk in out.chunks_mut(BATCH) {
            let (levels, count) = self.levels(fade.as_deref_mut(), chunk.len());
            let waves = waves(written..written + count);
            for ((sample, wave), level) in chunk.iter_mut().zip(waves).zip(levels).take(count) {
                *sample += wave * level;
            }
            written += count;
            if count < chunk.len() {
                break;
            }
        }
        written
    }
}
