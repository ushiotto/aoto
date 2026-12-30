//! FM の発音: 変調するサイン波 (か矩形波) が、音になるサイン波の位相を揺らす。
//!
//! 出力は `sin(2π (φ₁ + 深さ × 包絡 × 波(φ₂) / 2π))`。位相はどれも、高さが動かないあいだはフレームの 1 次式なので、
//! 途中から鳴らすときの状態は式で求まる。鳴っているあいだは足し込む (高さや倍率が動いても、波形は途切れない)。
//!
//! 深い変調は高い倍音を作り、ナイキスト周波数を超えたぶんは折り返す。抑えていない (音色のうち)。
//!
//! 仕事はまとめて ([`BATCH`] フレームずつ) する。状態は 1 フレームずつ同じ順に進めるので、区切り方によって出力は変わらない。

use std::f64::consts::TAU;

use aoto_core::{DeviceSettings, FmShape, ParamId, SampleRate};

use super::envelope::{Contour, Envelope};
use super::sampler::{frames, gain_of};
use super::source::Fade;
use crate::synth::osc::MAX_PHASE_INCREMENT;

/// ノート 1 つ (velocity 127) のピーク振幅。saw と同じ。
pub(super) const FM_AMP: f64 = 0.2;
/// オペレーターの数。0 が音になり、`n + 1` が `n` を変調する。
const OPERATORS: usize = 2;
const BATCH: usize = 32;

/// 音作りの済んだ FM。時間はエンジンのフレーム。
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Patch {
    pub(super) contour: Contour,
    pub(super) release: u32,
    pub(super) gain: f64,
    /// 変調する波の周波数が、ノートの何倍か。
    pub(super) ratio: f64,
    /// 変調の深さ (ラジアン) と、その包絡。包絡は、鍵を離しても続く。
    pub(super) index: f64,
    pub(super) sweep: Contour,
    pub(super) shape: FmShape,
    /// 鳴っている音の高さの比と深さが、新しい値に着くまでのフレーム数。
    pub(super) glide: u32,
}

impl Patch {
    /// 音源の設定から、`rate` のエンジンのための 1 組を作る。
    pub(super) fn of(settings: &DeviceSettings, rate: SampleRate) -> Option<Self> {
        let DeviceSettings::Instrument { sampler, fm, .. } = settings else {
            return None;
        };
        Some(Self {
            contour: Contour {
                attack: frames(sampler.smp_attack_ms, rate),
                decay: frames(sampler.smp_decay_ms, rate),
                sustain: f64::from(sampler.smp_sustain),
            },
            release: frames(sampler.smp_release_ms, rate).max(1),
            gain: gain_of(sampler.smp_gain_db),
            ratio: f64::from(fm.fm_ratio) * (f64::from(fm.fm_fine) / 1_200.0).exp2(),
            index: f64::from(fm.fm_index),
            sweep: Contour {
                attack: frames(fm.fm_attack_ms, rate),
                decay: frames(fm.fm_decay_ms, rate),
                sustain: f64::from(fm.fm_sustain),
            },
            shape: fm.fm_shape,
            glide: ParamId::FmIndex.descriptor().smoothing.frames(rate),
        })
    }
}

/// まっすぐ目標へ向かう値。着いたフレームでは、ちょうど目標になる。
#[derive(Debug, Clone, Copy)]
struct Glide {
    value: f64,
    target: f64,
    step: f64,
    left: u32,
}

impl Glide {
    const fn at(value: f64) -> Self {
        Self {
            value,
            target: value,
            step: 0.0,
            left: 0,
        }
    }

    /// `target` へ、`frames` フレームで向かう。もうそこへ向かっていれば、何も変えない。
    fn aim(&mut self, target: f64, frames: u32) {
        if self.target.to_bits() == target.to_bits() {
            return;
        }
        if frames == 0 {
            *self = Self::at(target);
            return;
        }
        self.target = target;
        self.left = frames;
        self.step = (target - self.value) / f64::from(frames);
    }

    /// いまの値を返してから 1 フレーム進む。
    #[inline]
    fn tick(&mut self) -> f64 {
        let out = self.value;
        if self.left > 0 {
            self.left -= 1;
            self.value = if self.left == 0 {
                self.target
            } else {
                out + self.step
            };
        }
        out
    }
}

/// サインのテイラー展開の係数 (13 次から 3 次)。
const SERIES: [f64; 6] = [
    1.0 / 6_227_020_800.0,
    -1.0 / 39_916_800.0,
    1.0 / 362_880.0,
    -1.0 / 5_040.0,
    1.0 / 120.0,
    -1.0 / 6.0,
];

/// 1 周を 1 とする位相のサイン。誤差は 1e-9 (-180 dB) 未満。分岐がないので、まとめて計算できる。
#[inline]
fn sine(turns: f64) -> f64 {
    let x = turns - turns.round_ties_even();
    let folded = 0.25 - (x.abs() - 0.25).abs();
    let a = folded * TAU;
    let b = a * a;
    let series = SERIES.into_iter().fold(0.0, |sum, own| sum * b + own);
    (a * (1.0 + b * series)).copysign(x)
}

/// FM の発音 1 つ。
#[derive(Debug, Clone, Copy)]
pub(super) struct Fm {
    patch: Patch,
    /// 位相 (周期)。
    phases: [f64; OPERATORS],
    /// ノートの高さの、1 フレームの位相の進み。
    increment: f64,
    ratio: Glide,
    index: Glide,
    envelope: Envelope,
    sweep: Envelope,
    amp: f64,
}

/// オペレーターの、1 フレームの位相の進み。0 が音になり、1 から上が変調する。
fn step_of(operator: usize, increment: f64, ratio: f64) -> f64 {
    let ratio = if operator == 0 { 1.0 } else { ratio };
    (increment * ratio).min(MAX_PHASE_INCREMENT)
}

impl Fm {
    /// 発音から `age` フレームめ。`increment` は、ノートの高さの 1 フレームの位相の進み。
    pub(super) fn at(patch: &Patch, increment: f64, velocity: f64, age: u64) -> Self {
        #[expect(
            clippy::cast_precision_loss,
            reason = "経過フレーム数は、2^53 (48 kHz で 5900 年) よりずっと小さい"
        )]
        let frames = age as f64;
        Self {
            patch: *patch,
            phases: std::array::from_fn(|operator| {
                (frames * step_of(operator, increment, patch.ratio)).fract()
            }),
            increment,
            ratio: Glide::at(patch.ratio),
            index: Glide::at(patch.index),
            envelope: Envelope::at(&patch.contour, age),
            sweep: Envelope::at(&patch.sweep, age),
            amp: velocity * FM_AMP * patch.gain,
        }
    }

    /// 高さを変える。位相と音量は途切れない。
    pub(super) const fn tune(&mut self, increment: f64) {
        self.increment = increment;
    }

    /// 変調する波の高さと深さが、`patch` の値へ滑らかに動く。ほかの値は、鳴り始めたときのまま。
    pub(super) fn aim(&mut self, patch: &Patch) {
        self.ratio.aim(patch.ratio, patch.glide);
        self.index.aim(patch.index, patch.glide);
    }

    pub(super) fn release(&mut self) {
        self.envelope.release(self.patch.release);
    }

    pub(super) fn is_done(&self) -> bool {
        self.envelope.is_done()
    }

    /// `out` に足す。足したフレーム数 (鳴り終わるか、`fade` が消えきるまで) を返す。
    pub(super) fn render(&mut self, mut fade: Option<&mut Fade>, out: &mut [f64]) -> usize {
        let mut written = 0;
        for chunk in out.chunks_mut(BATCH) {
            let mut levels = [0.0; BATCH];
            let mut count = 0;
            for (level, _) in levels.iter_mut().zip(chunk.iter()) {
                if self.envelope.is_done() {
                    if let Some(fade) = fade.as_deref_mut() {
                        fade.finish();
                    }
                    break;
                }
                let gain = match fade.as_deref_mut().map(Fade::tick) {
                    Some(None) => break,
                    Some(Some(gain)) => gain,
                    None => 1.0,
                };
                *level = self.envelope.tick(&self.patch.contour) * self.amp * gain;
                count += 1;
            }
            let waves = self.waves(count);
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

    /// 次の `count` フレームの波。変調する側から順に計算する。
    #[inline]
    fn waves(&mut self, count: usize) -> [f64; BATCH] {
        let mut depth = [0.0; BATCH];
        let mut ratios = [0.0; BATCH];
        for (depth, ratio) in depth.iter_mut().zip(&mut ratios).take(count) {
            *depth = self.sweep.tick(&self.patch.sweep) * self.index.tick() / TAU;
            *ratio = self.ratio.tick();
        }
        let mut waves = [0.0; BATCH];
        for (operator, phase) in self.phases.iter_mut().enumerate().rev() {
            let mut turns = [0.0; BATCH];
            for (turn, ratio) in turns.iter_mut().zip(ratios).take(count) {
                *turn = *phase;
                *phase += step_of(operator, self.increment, ratio);
                *phase -= f64::from(u8::from(*phase >= 1.0));
            }
            for ((wave, turn), depth) in waves.iter_mut().zip(turns).zip(depth) {
                *wave = sine(turn + *wave * depth);
            }
            if operator > 0 && self.patch.shape == FmShape::Square {
                for wave in &mut waves {
                    *wave = if *wave >= 0.0 { 1.0 } else { -1.0 };
                }
            }
        }
        waves
    }
}

#[cfg(test)]
mod tests {
    use std::f64::consts::TAU;

    use aoto_core::FmShape;
    use proptest::prelude::*;

    use super::{sine, Contour, Fade, Fm, Patch, FM_AMP};

    const RATE: f64 = 48_000.0;

    fn patch(ratio: f64, index: f64) -> Patch {
        let held = Contour {
            attack: 0,
            decay: 0,
            sustain: 1.0,
        };
        Patch {
            contour: held,
            release: 480,
            gain: 1.0,
            ratio,
            index,
            sweep: held,
            shape: FmShape::Smooth,
            glide: 240,
        }
    }

    fn play(voice: &mut Fm, frames: usize) -> Vec<f64> {
        let mut out = vec![0.0; frames];
        voice.render(None, &mut out);
        out
    }

    fn furthest(left: &[f64], right: &[f64]) -> f64 {
        assert_eq!(left.len(), right.len());
        let far = left.iter().zip(right).map(|(l, r)| (l - r).abs());
        far.fold(0.0, f64::max)
    }

    #[test]
    fn the_sine_is_a_sine() {
        for step in -200_000..200_000 {
            let turns = f64::from(step) / 9_973.0;
            let far = (sine(turns) - (TAU * turns).sin()).abs();
            assert!(far < 1e-9, "{turns}: {far}");
        }
    }

    /// 部品を使わない式と比べる。
    #[test]
    fn it_is_the_formula() {
        for (hz, ratio, index) in [(65.4, 1.0, 50.0), (440.0, 3.5, 6.0), (4_186.0, 32.0, 100.0)] {
            let heard = play(&mut Fm::at(&patch(ratio, index), hz / RATE, 1.0, 0), 9_600);
            let second = (hz * ratio / RATE).min(0.5);
            let told: Vec<f64> = (0..9_600)
                .map(|frame| {
                    let frame = f64::from(frame);
                    let inner = (TAU * second * frame).sin();
                    (TAU * hz / RATE * frame + index * inner).sin() * FM_AMP
                })
                .collect();
            let far = furthest(&heard, &told);
            assert!(far < 1e-7, "{hz} Hz, {ratio}, {index}: {far}");
        }
    }

    fn contour() -> impl Strategy<Value = Contour> {
        (0..3_000_u32, 0..3_000_u32, 0.0..=1.0_f64).prop_map(|(attack, decay, sustain)| Contour {
            attack,
            decay,
            sustain,
        })
    }

    fn patches() -> impl Strategy<Value = Patch> {
        let shape = prop::sample::select(vec![FmShape::Smooth, FmShape::Square]);
        let sound = (0.125..32.0_f64, 0.0..100.0_f64, shape);
        (contour(), contour(), 1..3_000_u32, sound).prop_map(
            |(contour, sweep, release, (ratio, index, shape))| Patch {
                contour,
                release,
                gain: 1.0,
                ratio,
                index,
                sweep,
                shape,
                glide: 240,
            },
        )
    }

    /// つまみが動くと、`glide` フレームのあとは、初めからその深さで鳴らしたのと同じ音になる。途中で飛ばない。同じ値なら、何も変わらない。
    #[test]
    fn a_turned_knob_moves_the_sounding_note_without_a_step() {
        let (from, to) = (patch(1.0, 1.0), patch(1.0, 20.0));
        let hz = 110.0 / RATE;
        let mut moved = Fm::at(&from, hz, 1.0, 0);
        play(&mut moved, 1_000);
        let mut still = moved;
        still.aim(&from);
        assert_eq!(play(&mut still, 500), play(&mut moved.clone(), 500));
        moved.aim(&to);
        let heard = play(&mut moved, 1_000);
        let told = play(&mut Fm::at(&to, hz, 1.0, 1_000), 1_000);
        assert!(furthest(&heard[240..], &told[240..]) < 1e-6);
        assert!(furthest(&heard[..240], &told[..240]) > 0.01);
        // 位相が 1 フレームに動く量の上限: 基音、深さ × 変調する波の傾き、深さが動く速さ。
        let fastest = TAU * hz * (1.0 + 20.0) + 19.0 / 240.0;
        let jumps = heard.windows(2).map(|own| (own[1] - own[0]).abs());
        assert!(jumps.fold(0.0, f64::max) <= FM_AMP * fastest);
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(128))]

        /// 途中から鳴らすと、頭から鳴らし続けたときと同じ (丸めを除く)。矩形波は、段差のフレームで符号が分かれうるので、サインで。
        #[test]
        fn midway_is_the_same_as_from_the_start(
            own in patches(), hz in 20.0..5_000.0_f64, age in 0_usize..20_000,
        ) {
            let own = Patch { shape: FmShape::Smooth, ..own };
            let mut first = Fm::at(&own, hz / RATE, 0.8, 0);
            let mut whole = vec![0.0; age + 2_000];
            first.render(None, &mut whole);
            let rest = whole.split_off(age);
            let mut late = Fm::at(&own, hz / RATE, 0.8, age as u64);
            let far = furthest(&play(&mut late, 2_000), &rest);
            prop_assert!(far < 1e-6, "{far}");
        }

        /// 区切り方、離したフレーム、横取りで消える途中によらず、出力は 1 ビットも変わらず、必ず終わる。
        #[test]
        fn any_cut_gives_the_same_bits(
            own in patches(), hz in 20.0..13_000.0_f64, held in 0_usize..4_000,
            cuts in prop::collection::vec(1_usize..300, 1..12), stolen in any::<bool>(),
        ) {
            let run = |cuts: &[usize]| {
                let mut voice = Fm::at(&own, hz / RATE, 1.0, 0);
                let mut out = Vec::new();
                for (part, frames) in [held, 4_000].into_iter().enumerate() {
                    if part == 1 {
                        voice.aim(&Patch { ratio: own.ratio + 1.0, index: 30.0, ..own });
                    }
                    let mut fade = (stolen && part == 1).then(|| Fade::over(48));
                    let mut own = vec![0.0; frames];
                    let mut rest = own.as_mut_slice();
                    for cut in cuts.iter().cycle() {
                        if rest.is_empty() {
                            break;
                        }
                        let (now, later) = rest.split_at_mut((*cut).min(rest.len()));
                        voice.render(fade.as_mut(), now);
                        rest = later;
                    }
                    out.extend(own.iter().map(|own| own.to_bits()));
                    voice.release();
                }
                (out, voice.is_done() || stolen)
            };
            let whole = run(&[8_000]);
            prop_assert!(whole.1, "it never ends");
            prop_assert!(whole.0.iter().all(|own| f64::from_bits(*own).abs() <= FM_AMP * 1.000_001));
            prop_assert!(whole == run(&cuts));
        }
    }
}
