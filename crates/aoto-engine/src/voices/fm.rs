//! FM の発音: 変調するサイン波 (か矩形波) が、音になるサイン波の位相を揺らす。
//!
//! 出力は `sin(2π (φ₁ + 深さ × 包絡 × 波(φ₂) / 2π))`。位相はどれも、高さが動かないあいだはフレームの 1 次式なので、
//! 途中から鳴らすときの状態は式で求まる。鳴っているあいだは足し込む (高さや倍率が動いても、波形は途切れない)。
//!
//! 深い変調は高い倍音を作り、ナイキスト周波数を超えたぶんは折り返す。抑えていない (音色のうち)。
//!
//! 仕事はまとめて ([`BATCH`] フレームずつ) する。状態は 1 フレームずつ同じ順に進めるので、区切り方によって出力は変わらない。

use std::f64::consts::TAU;

use aoto_core::{DeviceSettings, FmShape, SampleRate};

use super::envelope::{Contour, Envelope};
use super::moving::{detune, Moves};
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
            ratio: f64::from(fm.fm_ratio) * detune(fm.fm_fine.into()),
            index: f64::from(fm.fm_index),
            sweep: Contour {
                attack: frames(fm.fm_attack_ms, rate),
                decay: frames(fm.fm_decay_ms, rate),
                sustain: f64::from(fm.fm_sustain),
            },
            shape: fm.fm_shape,
        })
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
    /// `ratio` と `index` は、最後に聞いた値 ([`Moves`])。
    patch: Patch,
    /// 途中から鳴らすとき、まだ 1 フレームも書いていなければ、発音からのフレーム数と、そのときの `increment`。変調する波の位相は、
    /// はじめに聞く比から求める: 比が動いているときは、いまの比でずっと鳴っていたことにする。
    entering: Option<(f64, f64)>,
    /// 位相 (周期)。
    phases: [f64; OPERATORS],
    /// ノートの高さの、1 フレームの位相の進み。
    increment: f64,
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
            entering: (age > 0).then_some((frames, increment)),
            phases: [0.0; OPERATORS],
            increment,
            envelope: Envelope::at(&patch.contour, age),
            sweep: Envelope::at(&patch.sweep, age),
            amp: velocity * FM_AMP * patch.gain,
        }
    }

    /// 高さを変える。位相と音量は途切れない。
    pub(super) const fn tune(&mut self, increment: f64) {
        self.increment = increment;
    }

    pub(super) fn release(&mut self) {
        self.envelope.release(self.patch.release);
    }

    pub(super) fn is_done(&self) -> bool {
        self.envelope.is_done()
    }

    /// `out` に足す。`moves` があれば、そのフレームごとの値を聞く。足したフレーム数 (鳴り終わるか、`fade` が消えきるまで) を返す。
    pub(super) fn render(
        &mut self,
        mut fade: Option<&mut Fade>,
        moves: Option<Moves<'_>>,
        out: &mut [f64],
    ) -> usize {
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
            let waves = self.waves(moves.map(|own| own.part(written..written + count)), count);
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
    fn waves(&mut self, moves: Option<Moves<'_>>, count: usize) -> [f64; BATCH] {
        let mut ratios = [self.patch.ratio; BATCH];
        let mut depth = [self.patch.index; BATCH];
        if let Some(moves) = moves {
            let heard = moves.ratio.iter().zip(moves.index);
            for ((ratio, index), own) in ratios.iter_mut().zip(&mut depth).zip(heard) {
                (*ratio, *index) = (*own.0, *own.1);
                (self.patch.ratio, self.patch.index) = (*own.0, *own.1);
            }
        }
        if let Some((frames, increment)) = self.entering.take_if(|_| count > 0) {
            let [ratio, ..] = ratios;
            self.phases = std::array::from_fn(|operator| {
                (frames * step_of(operator, increment, ratio)).fract()
            });
        }
        for depth in depth.iter_mut().take(count) {
            *depth = self.sweep.tick(&self.patch.sweep) * *depth / TAU;
        }
        let mut waves = [0.0; BATCH];
        for (operator, phase) in self.phases.iter_mut().enumerate().rev() {
            let mut turns = [0.0; BATCH];
            let mut turn_by = |turn: &mut f64, step: f64| {
                *turn = *phase;
                *phase += step;
                *phase -= f64::from(u8::from(*phase >= 1.0));
            };
            if operator > 0 && moves.is_some() {
                for (turn, ratio) in turns.iter_mut().zip(ratios).take(count) {
                    turn_by(turn, step_of(operator, self.increment, ratio));
                }
            } else {
                // 止まっている比と、音になる波は、フレームごとに計算しない。
                let step = step_of(operator, self.increment, self.patch.ratio);
                for turn in turns.iter_mut().take(count) {
                    turn_by(turn, step);
                }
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

    use super::super::source::{Bus, Voice};
    use super::{sine, Contour, Fade, Fm, Moves, Patch, FM_AMP};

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
        }
    }

    fn play(voice: &mut Fm, frames: usize) -> Vec<f64> {
        let mut out = vec![0.0; frames];
        voice.render(None, None, &mut out);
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
            },
        )
    }

    /// 動いている値を聞くと、止まったあとは、初めからその深さで鳴らしたのと同じ音になる。途中で飛ばない。
    #[test]
    fn a_moved_value_is_heard_without_a_step_and_held() {
        let (from, to) = (patch(1.0, 1.0), patch(1.0, 20.0));
        let hz = 110.0 / RATE;
        let mut voice = Fm::at(&from, hz, 1.0, 0);
        play(&mut voice, 1_000);
        let index: Vec<f64> = (1..=240)
            .map(|at| 1.0 + 19.0 * f64::from(at) / 240.0)
            .collect();
        let mut heard = vec![0.0; 240];
        let moves = Moves {
            ratio: &[1.0; 240],
            index: &index,
        };
        voice.render(None, Some(moves), &mut heard);
        heard.extend(play(&mut voice, 760));
        let told = play(&mut Fm::at(&to, hz, 1.0, 1_000), 1_000);
        assert!(furthest(&heard[240..], &told[240..]) < 1e-6);
        assert!(furthest(&heard[..240], &told[..240]) > 0.01);
        // 位相が 1 フレームに動く量の上限: 基音、深さ × 変調する波の傾き、深さが動く速さ。
        let fastest = TAU * hz * (1.0 + 20.0) + 19.0 / 240.0;
        let jumps = heard.windows(2).map(|own| (own[1] - own[0]).abs());
        assert!(jumps.fold(0.0, f64::max) <= FM_AMP * fastest);
    }

    /// 横取りされて消えていく発音も、動いている値を聞く。
    #[test]
    fn a_stolen_note_hears_the_moves_while_it_fades() {
        let fresh = || Voice::Fm(Fm::at(&patch(1.0, 1.0), 110.0 / RATE, 1.0, 0));
        let moves = Moves {
            ratio: &[2.0; 100],
            index: &[8.0; 100],
        };
        let heard = |mut voice: Voice, moves| {
            let mut mono = [0.0; 100];
            let mut sides = crate::chain::Sides::new(0);
            let mut bus = Bus::new(&mut mono, &mut [], (&mut sides, 0), moves);
            voice.render_fading(&mut Fade::over(200), &mut bus);
            mono
        };
        let told = Voice::Fm(Fm::at(&patch(2.0, 8.0), 110.0 / RATE, 1.0, 0));
        assert_eq!(heard(fresh(), Some(moves)), heard(told, None));
        assert_ne!(heard(fresh(), Some(moves)), heard(fresh(), None));
    }

    /// 途中から鳴らすノートは、はじめに聞く比で、ずっと鳴っていたことになる。ノートを作ったときのつまみの値ではない。
    #[test]
    fn a_note_entered_midway_takes_the_ratio_it_hears() {
        let hz = 110.0 / RATE;
        let moves = Moves {
            ratio: &[3.0; 500],
            index: &[4.0; 500],
        };
        let mut heard = vec![0.0; 500];
        Fm::at(&patch(1.0, 9.0), hz, 1.0, 777).render(None, Some(moves), &mut heard);
        assert_eq!(
            heard,
            play(&mut Fm::at(&patch(3.0, 4.0), hz, 1.0, 777), 500)
        );
    }

    proptest! {
        #![proptest_config(aoto_cases::usual(128))]

        /// 途中から鳴らすと、頭から鳴らし続けたときと同じ (丸めを除く)。矩形波は、段差のフレームで符号が分かれうるので、サインで。
        #[test]
        fn midway_is_the_same_as_from_the_start(
            own in patches(), hz in 20.0..5_000.0_f64, age in 0_usize..20_000,
        ) {
            let own = Patch { shape: FmShape::Smooth, ..own };
            let mut first = Fm::at(&own, hz / RATE, 0.8, 0);
            let mut whole = vec![0.0; age + 2_000];
            first.render(None, None, &mut whole);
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
                    // 後ろの半分では、比も深さも、フレームごとに動く。
                    let trail = |from: f64| -> Vec<f64> {
                        (0..frames).map(|at| from + at as f64 * 1e-3).collect()
                    };
                    let (ratio, index) = (trail(own.ratio), trail(own.index));
                    let moves = Moves { ratio: &ratio, index: &index };
                    let mut done = 0;
                    let mut fade = (stolen && part == 1).then(|| Fade::over(48));
                    let mut own = vec![0.0; frames];
                    let mut rest = own.as_mut_slice();
                    for cut in cuts.iter().cycle() {
                        if rest.is_empty() {
                            break;
                        }
                        let (now, later) = rest.split_at_mut((*cut).min(rest.len()));
                        let moves = moves.part(done..done + now.len());
                        done += now.len();
                        voice.render(fade.as_mut(), (part == 1).then_some(moves), now);
                        rest = later;
                    }
                    out.extend(own.iter().map(|own: &f64| own.to_bits()));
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
