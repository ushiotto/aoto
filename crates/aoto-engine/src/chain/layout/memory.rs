//! 鳴っている途中に挿した、音を覚えるデバイス (ディレイ、リバーブ、コーラス) が、いつから覚えるか。

use aoto_core::{DeviceKind, Filter, ParamId};

use super::super::{DevicePlan, Frame, LayoutPlan, INAUDIBLE};
use super::tests::{device, idle, RATE};
use crate::chain::tests::Rig;

/// 覚えた音だけを出す、3 種類。
pub(super) fn remembering() -> [DevicePlan; 3] {
    let echo = [(ParamId::DelayMix, 1.0), (ParamId::DelayFeedback, 0.0)];
    let echo = DevicePlan {
        beat: 4_800.0,
        ..device(9, DeviceKind::Delay, &echo)
    };
    // 挿してすぐ (溜まったところ) に、いちばん古いところまで読む揺れ。
    let voices = [
        (ParamId::ChorusMix, 1.0),
        (ParamId::ChorusDryBelowHz, 0.0),
        (ParamId::ChorusDepthMs, 10.0),
        (ParamId::ChorusRateHz, 8.0),
    ];
    [
        echo,
        device(9, DeviceKind::Reverb, &[(ParamId::ReverbMix, 1.0)]),
        device(9, DeviceKind::Chorus, &voices),
    ]
}

/// 110 Hz の正弦波 (1 フレームに 0.0144 まで動く)。
pub(super) fn sine(frames: usize) -> Vec<Frame> {
    let angle = |at: usize| std::f64::consts::TAU * 110.0 * at as f64 / f64::from(RATE);
    (0..frames).map(|at| [angle(at).sin(); 2]).collect()
}

/// いちばん大きな段差と、そのフレーム。
pub(super) fn steepest(heard: &[Frame]) -> (f64, usize) {
    let steps = heard.windows(2);
    let steps = steps.map(|pair| (pair[1][0] - pair[0][0]).abs());
    let steps = steps.zip(1..);
    steps.fold(
        (0.0, 0),
        |most, step| if step.0 > most.0 { step } else { most },
    )
}

const START: usize = 20_000;

/// `START` から何フレームめに、どの形の、どのデバイスにするか。
type Change = (usize, LayoutPlan, Vec<DevicePlan>);

/// `START` から、`changes` (そこからのフレーム、形、デバイス) のとおりに変える。`own` は、鳴り始めから。
fn change(own: &[DevicePlan], changes: &[Change]) -> Vec<Frame> {
    let mut rig = Rig::new(RATE);
    let mut heard = sine(START + 20_000);
    rig.arrange(LayoutPlan::SERIAL, own);
    let mut done = 0;
    for (at, layout, own) in changes {
        rig.process(&mut heard[done..START + at]);
        done = START + at;
        rig.arrange(layout.clone(), own);
    }
    rig.process(&mut heard[done..]);
    heard
}

/// 挿し方と、バイパスの解き方。ほかのデバイスは、音に触らない。
fn ways(new: DevicePlan) -> Vec<(&'static str, Vec<DevicePlan>, Vec<Change>)> {
    let serial = LayoutPlan::SERIAL;
    let [a, b, c] = [
        idle(1, DeviceKind::Limiter),
        idle(2, DeviceKind::Saturator),
        idle(3, DeviceKind::Limiter),
    ];
    let slow = |count| {
        (20..)
            .map(|number| idle(number, DeviceKind::Limiter))
            .take(count)
    };
    let rack = |count: usize| {
        let shape = LayoutPlan::rack(0, &[(count, 0.0), (1, 1.0)]);
        vec![(0, shape, slow(count).chain([new]).collect())]
    };
    // 長く待つものを動かすと、前の音の残りとの飛びが大きい。
    let late = DevicePlan {
        delay: 500,
        ..idle(4, DeviceKind::Compressor)
    };
    let off = DevicePlan {
        bypassed: true,
        ..new
    };
    vec![
        (
            "バイパスを解く",
            vec![a, b, off],
            vec![(0, serial.clone(), vec![a, b, new])],
        ),
        (
            "並べ替えと一緒に解く",
            vec![late, b, off],
            vec![(0, serial.clone(), vec![b, late, new])],
        ),
        (
            "並べ替えを待つあいだに解く",
            vec![late, b, off],
            vec![
                (0, serial.clone(), vec![b, late, off]),
                (3, serial.clone(), vec![b, late, new]),
            ],
        ),
        (
            "長く待つのが、あとから延びる",
            vec![late, b],
            vec![
                (0, serial.clone(), vec![b, late]),
                (3, serial.clone(), vec![b, late, new]),
                (
                    6,
                    serial.clone(),
                    [b, late].into_iter().chain(slow(5)).chain([new]).collect(),
                ),
            ],
        ),
        (
            "1 列",
            vec![a, b],
            vec![(0, serial.clone(), vec![a, b, new])],
        ),
        (
            "並べ替えと一緒",
            vec![a, b],
            vec![(0, serial.clone(), vec![b, a, new])],
        ),
        (
            "並べ替えを待つあいだ",
            vec![a, b],
            vec![
                (0, serial.clone(), vec![b, a]),
                (3, serial.clone(), vec![b, a, new]),
            ],
        ),
        (
            "待つのが、あとから延びる",
            vec![a, b],
            vec![
                (0, serial.clone(), vec![b, a]),
                (3, serial.clone(), vec![b, a, new]),
                (6, serial, vec![b, a, c, new]),
            ],
        ),
        ("ラックと一緒", vec![], rack(1)),
        ("遅いラックと一緒", vec![], rack(8)),
    ]
}

/// 覚えるデバイスを、鳴っている途中にどう挿しても、バイパスを解いても、音の途中や、並びが聞こえる前の飛びから覚えて、あとからくり返さない (#258)。
#[test]
fn a_new_memory_does_not_repeat_a_jump() {
    for new in remembering() {
        for (name, own, changes) in ways(new) {
            let heard = change(&own, &changes);
            let (step, at) = steepest(&heard);
            let kind = new.settings.kind();
            assert!(step < 0.02, "{kind:?}, {name}: {step} at {at}");
            // 覚えなかったのではない。
            let loudest = heard[START + 6_000..].iter().map(|x| x[0].abs());
            assert!(loudest.fold(0.0, f64::max) > 0.1, "{kind:?}, {name}");
        }
    }
}

/// 無音のあとの音は、途中からではない: 挿したばかりでも、頭から、そのままの大きさで覚える。無音を通しても、休んでも同じ。
#[test]
fn a_new_memory_takes_the_attack_after_a_silence_whole() {
    let serial = LayoutPlan::SERIAL;
    let racked = LayoutPlan::rack(0, &[(0, 0.0), (1, 1.0)]);
    let echo = remembering()[0];
    // 挿してから、無音までに通る音の長さ。
    for (layout, sounds, silence) in [
        (&serial, 0, 1),
        (&racked, 0, 1),
        (&racked, 0, 300),
        (&serial, 100, 1),
        (&racked, 100, 300),
    ] {
        let play = |early: bool, rests: bool| {
            let mut rig = Rig::new(RATE);
            let mut before = sine(1_001 + sounds);
            let first = if early { vec![echo] } else { vec![] };
            rig.arrange(layout.clone(), &first);
            rig.process(&mut before[1..1_001]);
            rig.arrange(layout.clone(), &[echo]);
            rig.process(&mut before[1_001..]);
            let mut gap = vec![[0.0; 2]; silence];
            if rests {
                rig.chain.rest(silence);
            } else {
                rig.process(&mut gap);
            }
            let mut heard = vec![[1.0; 2]; 6_000];
            rig.process(&mut heard);
            heard
        };
        // 聞こえるのは、1 つめのやまびこ (2,400 フレームあと)。前の音のやまびこは、そこまでに終わる。
        let (new, old) = (play(false, false), play(true, false));
        assert_eq!(new[2_400..], old[2_400..], "{sounds} {silence}");
        if *layout == LayoutPlan::SERIAL && sounds == 0 {
            assert_eq!(play(false, true)[2_400..], new[2_400..]);
        }
    }
}

/// 覚え始めるところは、ブロックの切り方によらない。
#[test]
fn the_blocks_do_not_matter_while_an_entrance_opens() {
    for new in remembering() {
        for (name, own, changes) in ways(new) {
            let play = |size: usize| {
                let mut rig = Rig::new(RATE);
                let mut heard = sine(START + 6_000);
                rig.arrange(LayoutPlan::SERIAL, &own);
                let mut rest = heard.as_mut_slice();
                let mut done = 0;
                for (at, layout, own) in &changes {
                    let (now, later) = rest.split_at_mut(START + at - done);
                    now.chunks_mut(size).for_each(|block| rig.process(block));
                    (rest, done) = (later, START + at);
                    rig.arrange(layout.clone(), own);
                }
                rest.chunks_mut(size).for_each(|block| rig.process(block));
                heard
            };
            assert_eq!(play(1), play(177), "{name}");
        }
    }
}

/// フィルターをオフにしているあいだに過ぎた音は、戻したときに鳴り出さない (#110)。
#[test]
fn a_filter_switched_back_on_does_not_replay_what_it_held() {
    let kinds = [Filter::Lowpass, Filter::Bandpass, Filter::Highpass];
    for kind in kinds {
        let filter = |kind: Filter| {
            let values = [(ParamId::CutoffHz, 60.0), (ParamId::Resonance, 0.9)];
            let mut own = device(1, DeviceKind::Filter, &values);
            own.settings
                .set(ParamId::Filter, kind.into())
                .expect("a filter");
            own
        };
        let mut rig = Rig::new(RATE);
        rig.settle(&[filter(kind)]);
        rig.process(&mut sine(5_050));
        rig.settle(&[filter(Filter::Off)]);
        rig.process(&mut vec![[0.0; 2]; 1_000]);
        rig.settle(&[filter(kind)]);
        let mut heard = vec![[0.0; 2]; 4_000];
        rig.process(&mut heard);
        let loudest = heard.iter().map(|x| x[0].abs()).fold(0.0, f64::max);

        assert!(loudest <= 0.0, "{kind:?}: {loudest}");
    }
}

/// 鳴らし終えてすぐに形を変えた。新しい並びがまだ何も出さなくても、前の並びに残っている音は、つなぎ終えるまで覚える:
/// やまびこは、止めなかったチェーンと同じに返ってくる。
#[test]
fn a_silent_new_order_still_remembers_the_sound_left_in_the_old_one() {
    let [echo, ..] = remembering();
    let slow = [1, 2, 3].map(|number| idle(number, DeviceKind::Limiter));
    let [a, b, c] = slow;
    let serial = LayoutPlan::SERIAL;
    let muted = LayoutPlan::rack(0, &[(1, 0.0), (2, 0.0)]);
    for (name, layout, after) in [
        ("どの道も音量 0 のラックに入れる", muted, [a, b, c, echo]),
        ("並べ替える", serial.clone(), [c, a, b, echo]),
    ] {
        let play = |rings: bool| {
            let mut rig = Rig::new(RATE);
            rig.arrange(serial.clone(), &[a, b, c, echo]);
            // どの音も、まだリミッターの中にある。
            rig.process(&mut sine(150));
            rig.arrange(layout.clone(), &after);
            let mut heard = vec![[0.0; 2]; 8_000];
            if rings {
                rig.ring(&mut heard);
            } else {
                rig.process(&mut heard);
            }
            heard
        };
        let (rung, whole) = (play(true), play(false));
        let echoed = whole[1_000..].iter().map(|x| x[0].abs());
        let echoed = echoed.fold(0.0, f64::max);
        assert!(echoed > 0.1, "{name}: 前提: やまびこが返る ({echoed})");
        for (at, (rung, whole)) in rung.iter().zip(&whole).enumerate() {
            let apart = (rung[0] - whole[0]).abs();
            assert!(
                apart < 4.0 * INAUDIBLE,
                "{name}: {at}: {rung:?} / {whole:?}"
            );
        }
    }
}
