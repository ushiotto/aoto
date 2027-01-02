//! 鳴っているあいだに種類を変える ([`super::Filter::turn_to`])。正解は、別の書き方の模型 ([`Model`])。

use std::f64::consts::{PI, TAU};

use aoto_core::{DeviceSettings, Filter as Kind};
use proptest::prelude::*;

use crate::chain::tests::{id, Rig};
use crate::chain::{DevicePlan, Frame};

const RATES: [u32; 4] = [8_000, 44_100, 48_000, 96_000];

/// つなぐ長さ: 5 ms。表からは読まない: 表が変わったら、ここで分かる。
const fn fade(rate: u32) -> u32 {
    rate / 200
}

fn plan(filter: Kind, (cutoff_hz, resonance): (f32, f32)) -> DevicePlan {
    DevicePlan {
        arrived: 0,
        beat: 24_000.0,
        delay: 0,
        cue: None,
        id: id(1),
        bypassed: false,
        settings: DeviceSettings::Filter {
            filter,
            cutoff_hz,
            resonance,
        },
    }
}

/// 種類と、その種類で鳴らすフレーム数。
type Steps = [(Kind, usize)];

/// `input` を、`steps` の順に種類を変えながら、`cuts` を繰り返して切ったブロックで通す。
fn heard(
    rate: u32,
    tone: (f32, f32),
    steps: &Steps,
    cuts: &[usize],
    input: &[Frame],
) -> Vec<Frame> {
    let mut rig = Rig::new(rate);
    let mut out = input.to_vec();
    let mut rest = out.as_mut_slice();
    let mut cuts = cuts.iter().cycle();
    for (kind, frames) in steps {
        rig.settle(&[plan(*kind, tone)]);
        let (mut now, later) = rest.split_at_mut((*frames).min(rest.len()));
        rest = later;
        while !now.is_empty() {
            let cut = cuts.next().map_or(now.len(), |cut| (*cut).min(now.len()));
            let (block, later) = now.split_at_mut(cut);
            rig.process(block);
            now = later;
        }
    }
    out
}

fn sine(rate: u32, hz: f64, phase: f64, frames: usize) -> Vec<Frame> {
    (0..frames)
        .map(|n| {
            let x = (TAU * (phase + hz * n as f64 / f64::from(rate))).sin();
            // 波が 0 を横切るフレームは、ちょうど 0。
            [if x.abs() < 1e-9 { 0.0 } else { x }; 2]
        })
        .collect()
}

/// 1 フレームの正解。
struct Right {
    sound: f64,
    /// 前のフレームから動いてよい大きさ: 混ざっている音そのものの動きの大きいほうと、混ぜる割合の動きのぶん。
    may_step: f64,
}

/// 片側の模型。割合は足し込まず、つなぎ始めの割合から 1 度で出す。係数も、積分器の進め方も、エンジンとは別の式。
struct Model {
    g: f64,
    k: f64,
    fade: u32,
    low: f64,
    band: f64,
    from: [f64; 4],
    to: usize,
    passed: u32,
    /// 前に入った音。
    last: Frame,
    /// 前のフレームの、種類ごとの音と割合。
    before: ([f64; 4], [f64; 4]),
}

impl Model {
    fn new(rate: u32, (hz, resonance): (f32, f32), kind: usize) -> Self {
        let hz = f64::from(hz).min(f64::from(rate) * 0.49);
        let fade = fade(rate);
        let mut from = [0.0; 4];
        from[kind] = 1.0;
        Self {
            g: (PI * hz / f64::from(rate)).tan(),
            k: 2.0 - 1.96 * f64::from(resonance),
            fade,
            low: 0.0,
            band: 0.0,
            from,
            to: kind,
            passed: fade,
            last: [0.0; 2],
            before: ([0.0; 4], from),
        }
    }

    fn shares(&self) -> [f64; 4] {
        let part = f64::from(self.passed.min(self.fade)) / f64::from(self.fade);
        std::array::from_fn(|kind| {
            let to = if kind == self.to { 1.0 } else { 0.0 };
            self.from[kind] * (1.0 - part) + to * part
        })
    }

    fn turn_to(&mut self, kind: usize) {
        if kind != self.to {
            (self.from, self.to, self.passed) = (self.shares(), kind, 0);
            if self.is_silent(self.last) {
                // 前のフレームは、どの種類の音も 0。だから、前から新しい種類だったのと同じ。
                self.passed = self.fade;
                self.before.1 = self.shares();
            }
        }
    }

    /// 積分器が空のところへ `frame` が無音なら、どの種類の音も 0: つなぐものがない。
    fn is_silent(&self, frame: Frame) -> bool {
        frame == [0.0; 2] && (self.low, self.band) == (0.0, 0.0)
    }

    fn pass(&mut self, frame: [f64; 2], x: f64) -> Right {
        if self.is_silent(frame) {
            self.passed = self.fade;
        }
        self.last = frame;
        self.passed += 1;
        let shares = self.shares();
        if self.passed >= self.fade && Kind::ALL[self.to] == Kind::Off {
            (self.low, self.band) = (0.0, 0.0);
        }
        let high = (x - self.low - (self.g + self.k) * self.band)
            / (1.0 + self.k * self.g + self.g * self.g);
        let band = self.band + self.g * high;
        let low = self.low + self.g * band;
        let sounds = Kind::ALL.map(|kind| match kind {
            Kind::Off => x,
            Kind::Lowpass => low,
            Kind::Highpass => high,
            Kind::Bandpass => band,
        });
        if self.passed < self.fade || Kind::ALL[self.to] != Kind::Off {
            (self.band, self.low) = (band + self.g * high, low + self.g * band);
        }
        let (old, held) = std::mem::replace(&mut self.before, (sounds, shares));
        let kinds = (0..4).filter(|kind| held[*kind] > 0.0 || shares[*kind] > 0.0);
        let (mut own, mut least, mut most) = (0.0f64, f64::INFINITY, f64::NEG_INFINITY);
        for kind in kinds {
            if held[kind] > 0.0 {
                own = own.max((sounds[kind] - old[kind]).abs());
            }
            (least, most) = (least.min(sounds[kind]), most.max(sounds[kind]));
        }
        Right {
            sound: (0..4).map(|kind| shares[kind] * sounds[kind]).sum(),
            may_step: own + (most - least) / f64::from(self.fade),
        }
    }
}

/// 模型と同じ音で、どのフレームでも、動いてよい大きさより大きくは動かない。
fn check(
    rate: u32,
    tone: (f32, f32),
    steps: &Steps,
    cuts: &[usize],
    input: &[Frame],
) -> Result<(), String> {
    let out = heard(rate, tone, steps, cuts, input);
    let index = |kind: Kind| Kind::ALL.iter().position(|own| *own == kind).unwrap_or(0);
    for side in 0..2 {
        let mut model = Model::new(rate, tone, index(steps[0].0));
        let mut at = 0;
        for (kind, frames) in steps {
            model.turn_to(index(*kind));
            for _ in 0..*frames {
                let right = model.pass(input[at], input[at][side]);
                let now = out[at][side];
                let slack = 1e-9 * (1.0 + right.sound.abs());
                let step = if at == 0 {
                    0.0
                } else {
                    (now - out[at - 1][side]).abs()
                };
                if step > right.may_step + slack && at > 0 {
                    return Err(format!(
                        "{at} フレームめの段差 {step} (上限 {})",
                        right.may_step
                    ));
                }
                if (now - right.sound).abs() > slack {
                    return Err(format!("{at} フレームめ: {now} (正解 {})", right.sound));
                }
                at += 1;
            }
        }
    }
    Ok(())
}

/// #265: 切り替わるフレームで、大きさ 1 の正弦波が、ローパスからハイパスで 8.5、ローパスからオフで 4.4 まで飛んでいた
/// (波そのものの動きは 0.0144)。12 通りの組を、波のいろいろな位置で。
#[test]
fn changing_the_type_while_it_sounds_never_steps() {
    let mut wrong = Vec::new();
    for from in Kind::ALL {
        for to in Kind::ALL.into_iter().filter(|to| *to != from) {
            for tone in [(60.0, 0.9), (110.0, 0.9), (1_000.0, 0.9), (1_000.0, 0.0)] {
                // 最後は、替える直前のフレームがちょうど 0 の波: オフから替えるなら、つながずに始める。
                let crossing = -110.0 * 4_999.0 / 48_000.0;
                for phase in (0..8).map(|n| f64::from(n) / 8.0).chain([crossing]) {
                    let input = sine(48_000, 110.0, phase, 6_000);
                    assert_eq!(input[4_999][0] == 0.0, phase < 0.0, "前提");
                    let steps = [(from, 5_000), (to, 1_000)];
                    if let Err(own) = check(48_000, tone, &steps, &[128], &input) {
                        wrong.push(format!("{from:?} → {to:?} {tone:?}: {own}"));
                        break;
                    }
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

fn noise() -> impl Strategy<Value = Vec<Frame>> {
    // ところどころ、ちょうど 0 のフレーム。長く途切れたところの決まりは `a_change_in_silence_...` が見る。
    let frame = prop_oneof![
        4 => [0.001f64..1.0, -1.0f64..-0.001],
        1 => Just([0.0; 2]),
    ];
    prop::collection::vec(frame, 64)
}

proptest! {
    #![proptest_config(aoto_cases::usual(1_000))]

    /// どの組でも、つないでいる途中でまた変えても、模型の音のままで、段差は混ぜるぶんまで。ブロックの切り方にもよらない。
    #[test]
    fn any_run_of_changes_follows_the_model_in_any_blocks(
        rate in prop::sample::select(&RATES[..]),
        tone in (20.0f32..20_000.0, 0.0f32..1.0),
        steps in prop::collection::vec((prop::sample::select(&Kind::ALL[..]), 1usize..400), 2..10),
        cuts in prop::collection::vec(1usize..300, 1..5),
        wave in prop_oneof![
            noise(),
            (20.0f64..2_000.0, 0.01f64..0.99)
                .prop_map(|(hz, phase)| sine(48_000, hz, phase, 4_000)),
        ],
    ) {
        let frames = steps.iter().map(|(_, frames)| frames).sum();
        let input: Vec<Frame> = wave.iter().copied().cycle().take(frames).collect();
        prop_assert_eq!(check(rate, tone, &steps, &cuts, &input), Ok(()));
        let whole = heard(rate, tone, &steps, &[usize::MAX], &input);
        prop_assert!(heard(rate, tone, &steps, &cuts, &input) == whole, "切り方で変わった");
    }
}

/// つなぎ終えたフレームからは、はじめからその種類だったのと 1 ビットも違わない。オフへつなぎ終えれば、元の音。
#[test]
fn from_the_end_of_the_mix_the_old_type_leaves_nothing() {
    let input = sine(48_000, 110.0, 0.1, 4_000);
    let (at, fade) = (1_700, fade(48_000) as usize);
    let of = |steps: &Steps| heard(48_000, (300.0, 0.95), steps, &[100], &input);
    for from in [Kind::Lowpass, Kind::Highpass, Kind::Bandpass] {
        for to in Kind::ALL.into_iter().filter(|to| *to != from) {
            let end = at + fade - 1;
            let (out, always) = (of(&[(from, at), (to, 2_300)]), of(&[(to, 4_000)]));
            assert!(out[end..] == always[end..], "{from:?} → {to:?}");
            assert!(out[end - 1] != always[end - 1], "{from:?} → {to:?}: 前提");
        }
    }
}

/// オフへつなぎ終えたら、積分器は空: 戻したときに、オフにする前の音は鳴り出さない。途中で戻せば、続きから。
#[test]
fn off_forgets_the_sound_once_the_mix_has_ended() {
    let fade = fade(48_000) as usize;
    let ringing = |frames: usize| {
        let mut input = sine(48_000, 110.0, 0.0, 2_000);
        input.resize(2_000 + frames + 1_000, [1e-30; 2]);
        let steps = [
            (Kind::Bandpass, 2_000),
            (Kind::Off, frames),
            (Kind::Bandpass, 1_000),
        ];
        let out = heard(48_000, (110.0, 1.0), &steps, &[64], &input);
        let after = out[2_000 + frames..].iter().map(|frame| frame[0].abs());
        after.fold(0.0, f64::max)
    };
    assert!(ringing(fade) < 1e-20, "{}", ringing(fade));
    assert!(ringing(fade / 2) > 0.5, "{}", ringing(fade / 2));
}

/// 鳴っていないあいだに種類を変えても、つながない: 次の音は、はじめからその種類だったのと 1 ビットも違わない。
/// バイパスしきっているあいだも、無音が続いたあとも同じ。
#[test]
fn a_change_in_silence_is_heard_as_if_the_type_had_always_been_so() {
    let tone = (500.0, 0.3);
    let sound = sine(48_000, 220.0, 0.2, 2_000);
    for from in Kind::ALL {
        for to in Kind::ALL.into_iter().filter(|to| *to != from) {
            let mut fresh = Rig::new(48_000);
            fresh.settle(&[plan(to, tone)]);
            let mut right = sound.clone();
            fresh.process(&mut right);
            for silence in [0, 1, 40_000] {
                let mut rig = Rig::new(48_000);
                rig.settle(&[plan(from, tone)]);
                let long = silence == 40_000;
                if long {
                    rig.process(&mut sound.clone());
                }
                rig.process(&mut vec![[0.0; 2]; silence]);
                rig.settle(&[plan(to, tone)]);
                let mut out = sound.clone();
                rig.process(&mut out);
                assert!(out == right, "{from:?} → {to:?}、無音 {silence}");
            }
            if from == Kind::Off {
                // 余韻のないチェーンは、無音を通さずに時計だけ進めることがある。通したのと同じ。
                let mut rig = Rig::new(48_000);
                rig.settle(&[plan(from, tone)]);
                rig.process(&mut sound.clone());
                rig.chain.rest(1);
                rig.settle(&[plan(to, tone)]);
                let mut out = sound.clone();
                rig.process(&mut out);
                assert!(out == right, "{from:?} → {to:?}、休んだあと");
            }
            let bypassed = |kind, bypassed| DevicePlan {
                bypassed,
                ..plan(kind, tone)
            };
            let played = |first: Kind| {
                let mut rig = Rig::new(48_000);
                rig.settle(&[bypassed(first, false)]);
                rig.process(&mut sound.clone());
                rig.settle(&[bypassed(first, true)]);
                rig.process(&mut sound.clone());
                rig.settle(&[bypassed(to, true)]);
                rig.process(&mut sound.clone());
                rig.settle(&[bypassed(to, false)]);
                let mut out = sound.clone();
                rig.process(&mut out);
                out
            };
            assert!(played(from) == played(to), "{from:?} → {to:?}、バイパス");
        }
    }
}

/// 止めたあとの余韻の途中で種類を変えても、余韻は、つなぎ終えて聞こえなくなるまで続く: 終わりで切れる音は、聞こえない大きさ。
#[test]
fn a_tail_waits_for_the_mix_to_end() {
    for from in Kind::ALL {
        for to in Kind::ALL.into_iter().filter(|to| *to != from) {
            let tail = |ends: bool| {
                let mut rig = Rig::new(48_000);
                rig.settle(&[plan(from, (110.0, 0.9))]);
                rig.process(&mut sine(48_000, 110.0, 0.0, 3_030));
                // 余韻が始まったところで変える。
                let mut out = vec![[0.0; 2]; 24_100];
                let (first, later) = out.split_at_mut(100);
                rig.ring(first);
                rig.settle(&[plan(to, (110.0, 0.9))]);
                if ends {
                    rig.ring(later);
                } else {
                    rig.process(later);
                }
                out
            };
            let (rung, whole) = (tail(true), tail(false));
            for (at, (own, right)) in rung.iter().zip(&whole).enumerate() {
                let gap = (own[0] - right[0]).abs();
                assert!(
                    gap <= crate::chain::INAUDIBLE,
                    "{from:?} → {to:?}: {at}: {gap}"
                );
            }
            assert!(from == Kind::Off || whole[150][0].abs() > 1e-3, "前提");
        }
    }
}
