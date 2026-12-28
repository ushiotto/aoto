//! 1 列どうしの変更は、並列ができる前と同じ音のまま。
//!
//! `serial.txt` は、並列のない `main` (`1a63780d`) でこの試しを走らせた、例ごとの、音の重みつきの和。ビットまで同じかは、そのときに
//! 手元で比べた: ここでは、数学の関数の版が違っても通るだけの幅を見る。

use aoto_core::DeviceKind::{
    Chorus, Compressor, Delay, Drive, Eq, Filter, Gain, Limiter, Reverb, Saturator,
};
use aoto_core::{DeviceSettings, ParamId, ParamValue};

use super::super::tests::{both, id, noise, Rig};
use super::super::{DevicePlan, Frame};
use super::tests::{device, idle, lowpass, RATE};
use super::LayoutPlan;

/// 並べ替えだけ、挿してから並べ替え、挿すのと並べ替えを一緒に、続けて 2 つ挿す、つなぎ終わらないうちに 4 回並べ替える
/// (`main` が手放さない、いちばん多い回数)。レートごとに 64 例ずつ。
fn sounds(mut each: impl FnMut(&[Frame])) {
    let kinds = [
        Gain, Gain, Drive, Filter, Limiter, Saturator, Compressor, Eq,
    ];
    let mut all: Vec<_> = (1..)
        .zip(kinds)
        .map(|(number, kind)| DevicePlan {
            id: id(number),
            arrived: 0,
            settings: DeviceSettings::default_of(kind),
            bypassed: false,
            delay: 0,
            cue: None,
            beat: 0.0,
        })
        .collect();
    for (own, db) in all.iter_mut().zip([-12.0, 12.0]) {
        let value = ParamValue::Number(db);
        own.settings.set(ParamId::GainDb, value).expect("in range");
    }
    for rate in [44_100, 48_000, 96_000, 192_000] {
        let mut seed = 982_374u64;
        let mut roll = |count: usize| {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
            (seed >> 32) as usize % count
        };
        for style in 0..5 {
            for case in 0..64 {
                let mut rig = Rig::new(rate);
                let mut order = all.clone();
                for at in 0..8 {
                    order.swap(at, roll(8));
                }
                let mut own = order[..5].to_vec();
                rig.settle(&own);
                rig.process(&mut both(&noise(case + 100, 2_500)));
                if style == 1 || style == 3 {
                    own.push(order[5]);
                    rig.settle(&own);
                    rig.process(&mut both(&noise(case + 20, 1 + roll(180))));
                }
                if style == 4 {
                    for _ in 0..3 {
                        own.swap(roll(2), 2 + roll(3));
                        rig.settle(&own);
                        rig.process(&mut both(&noise(case + 30, 1 + roll(70))));
                    }
                }
                if style != 3 {
                    own.swap(0, 3);
                }
                if style == 2 || style == 3 {
                    own.push(order[6]);
                }
                rig.settle(&own);
                let mut heard = both(&noise(case + 10, 2_200));
                rig.process(&mut heard);
                each(&heard);
            }
        }
    }
}

#[test]
fn serial_changes_sound_as_they_did_before_lanes() {
    let mut before = include_str!("serial.txt").lines();
    sounds(|heard| {
        let weighed = heard.iter().enumerate();
        let sum: f64 = weighed.map(|(at, x)| x[0] * (at % 97 + 1) as f64).sum();
        let before: f64 = before.next().expect("a case").parse().expect("a number");
        assert!((sum - before).abs() < 1e-6, "{sum} / {before}");
    });
    assert_eq!(before.next(), None);
}

/// 残っている穴。まだ聞こえていない並びの末尾のリミッターが、もう前の音を収めているあいだは、その並びを置き換えられない
/// ([`super::super::ceiling::is_holding`])。末尾でなかったリミッター 1 つを末尾に出し入れするだけで置き場が溢れ、10 回めから、いちばん
/// 古い並びが切り落とされて飛ぶ。1 列では、並列ができる前からあり (同じ試しを 41 回続けて、間隔の順に 0.851、0.571、0.192、0.041)、
/// いまのほうが小さい。24 フレームより離せば切れない。
#[test]
fn a_limiter_going_in_and_out_of_the_last_place_cuts_off_an_order() {
    let limiter = device(1, Limiter, &[(ParamId::LimCeilingDb, -20.0)]);
    let loud = device(2, Gain, &[(ParamId::GainDb, 20.0)]);
    let worst = |layout: &LayoutPlan, gap: usize, changes: usize| {
        let mut rig = Rig::new(RATE);
        let mut heard = vec![[0.5; 2]; 6_000];
        rig.arrange(layout.clone(), &[limiter, loud]);
        rig.process(&mut heard[..2_000]);
        for (at, part) in heard[2_000..2_000 + changes * gap]
            .chunks_mut(gap)
            .enumerate()
        {
            let own = [[loud, limiter], [limiter, loud]][at % 2];
            rig.arrange(layout.clone(), &own);
            rig.process(part);
        }
        rig.process(&mut heard[2_000 + changes * gap..]);
        let steps = heard[1_999..].windows(2);
        let steps = steps.map(|pair| (pair[1][0] - pair[0][0]).abs());
        steps.fold(0.0, f64::max)
    };
    let racked = LayoutPlan::rack(0, &[(1, 1.0), (0, 0.0)]);
    for (gap, changes, serial, rack) in [
        (1, 80, 0.83, 0.83),
        (8, 14, 0.36, 0.36),
        (16, 10, 0.06, 0.1),
        (24, 41, 0.01, 0.01),
    ] {
        for (layout, most) in [(&LayoutPlan::SERIAL, serial), (&racked, rack)] {
            let (fits, spills) = (worst(layout, gap, 9), worst(layout, gap, changes));
            assert!(
                fits < 0.02 && (most * 0.8..most).contains(&spills),
                "{gap}: {fits} {spills}"
            );
        }
    }
}

/// 110 Hz の正弦波 (1 フレームに 0.0144 まで動く)。
fn sine(frames: usize) -> Vec<Frame> {
    let angle = |at: usize| std::f64::consts::TAU * 110.0 * at as f64 / f64::from(RATE);
    (0..frames).map(|at| [angle(at).sin(); 2]).collect()
}

fn steepest(heard: &[Frame]) -> f64 {
    let steps = heard.windows(2);
    let steps = steps.map(|pair| (pair[1][0] - pair[0][0]).abs());
    steps.fold(0.0, f64::max)
}

/// 並べ替えを待っているあいだに、遅れのあるデバイスを挿しても、1 つのデバイスの遅れが延びても、飛ばない (#252)。
#[test]
fn a_delay_that_comes_while_a_move_waits_makes_the_move_wait_longer() {
    let play = |gap: usize, added: &[DevicePlan], longer: u32| {
        let own = [idle(1, Limiter), idle(2, Saturator), idle(3, Compressor)];
        let mut rig = Rig::new(RATE);
        let mut heard = sine(6_000);
        rig.settle(&own);
        rig.process(&mut heard[..2_000]);
        let mut moved = vec![own[1], own[2], own[0]];
        rig.settle(&moved);
        rig.process(&mut heard[2_000..2_000 + gap]);
        moved[1].delay = longer;
        moved.extend(added);
        rig.settle(&moved);
        rig.process(&mut heard[2_000 + gap..]);
        steepest(&heard[1_000..])
    };
    let more = [idle(4, Limiter), idle(5, Limiter), idle(6, Saturator)];
    for gap in [1, 3, 60, 100, 181, 183, 500] {
        for (added, longer) in [(0, 200), (0, 900), (1, 0), (3, 0), (2, 300)] {
            let step = play(gap, &more[..added], longer);
            assert!(step < 0.05, "{step}: {added} added after {gap}, {longer}");
        }
    }
}

/// 挿したばかりのコンプレッサーの遅れが、鍵を待つために延び、同じときか、すぐあとに並べ替えても、挿す前の、通っていないところを
/// 読まない (#256)。音に触らないゲインの並べ替えなので、つなぎ終えたあとは、うしろのフィルターの覚えまで、並べ替えなかったのと同じ。
#[test]
fn a_longer_wait_for_the_key_and_a_move_never_read_what_never_passed() {
    let gains = [2, 3].map(|number| device(number, Gain, &[]));
    let play = |low: DevicePlan, delay: u32, passed: usize, gap: Option<usize>| {
        let mut rig = Rig::new(RATE);
        let mut heard = sine(6_000);
        rig.settle(&[gains[0], gains[1], low]);
        rig.process(&mut heard[..2_000]);
        let mut own = idle(1, Compressor);
        rig.settle(&[own, gains[0], gains[1], low]);
        rig.process(&mut heard[2_000..2_000 + passed]);
        own.delay = delay;
        let mut at = 2_000 + passed;
        if gap != Some(0) {
            rig.settle(&[own, gains[0], gains[1], low]);
        }
        if let Some(gap) = gap {
            rig.process(&mut heard[at..at + gap]);
            at += gap;
            rig.settle(&[own, gains[1], gains[0], low]);
        }
        rig.process(&mut heard[at..]);
        heard
    };
    let cases = [(144, 100), (144, 40), (216, 200), (216, 320), (900, 600)].into_iter();
    let behind = || remembering().into_iter().chain([lowpass(9, 50.0)]);
    for ((delay, passed), low) in cases.flat_map(|case| behind().map(move |low| (case, low))) {
        let still = play(low, delay, passed, None);
        for gap in [0, 1, 20, 300] {
            let moved = play(low, delay, passed, Some(gap));
            let off = moved[2_000 + passed + gap + delay as usize + 480..]
                .iter()
                .zip(&still[2_000 + passed + gap + delay as usize + 480..])
                .fold(0.0, |most: f64, (a, b)| most.max((a[0] - b[0]).abs()));
            // 覚えたものをあとから出すデバイスは、つなぎの 5 ms が、いつ始まったかも覚えている。
            let forgets = low.settings.kind() == Filter;
            assert!(
                !forgets || off < 1e-9,
                "{off}: {delay} after {passed}, moved after {gap}"
            );
            assert!(steepest(&moved[1_000..]) < 0.05, "{delay} {passed} {gap}");
        }
    }
}

/// 音を覚えるデバイスの 3 種類。覚えた音だけを出す。
fn remembering() -> [DevicePlan; 3] {
    let echo = [(ParamId::DelayMix, 1.0), (ParamId::DelayFeedback, 0.0)];
    let voices = [(ParamId::ChorusMix, 1.0), (ParamId::ChorusDryBelowHz, 0.0)];
    let echo = DevicePlan {
        beat: 4_800.0,
        ..device(9, Delay, &echo)
    };
    let reverb = device(9, Reverb, &[(ParamId::ReverbMix, 1.0)]);
    [echo, reverb, device(9, Chorus, &voices)]
}

/// 待つのが延びれば、ディレイもリバーブもコーラスも、覚える音は一緒に待つ: 動かす前の音の残りが、響きに混ざって、あとから飛ばない (#252)。
#[test]
fn what_a_delay_remembers_waits_together_with_the_move() {
    let gaps = [1, 3, 60, 100].into_iter();
    for (gap, echo) in gaps.flat_map(|gap| remembering().map(|echo| (gap, echo))) {
        let own = [idle(1, Limiter), idle(2, Saturator), idle(3, Saturator)];
        let mut rig = Rig::new(RATE);
        let mut heard = sine(100_000);
        rig.settle(&[own[0], own[1], own[2], echo]);
        rig.process(&mut heard[..50_000]);
        rig.settle(&[own[1], own[2], own[0], echo]);
        rig.process(&mut heard[50_000..50_000 + gap]);
        let more = idle(4, Limiter);
        rig.settle(&[own[1], own[2], own[0], more, echo]);
        rig.process(&mut heard[50_000 + gap..]);
        let step = steepest(&heard[49_000..]);
        let kind = echo.settings.kind();
        assert!(step < 0.05, "{step}: {kind:?}, added after {gap}");
    }
}

/// 線にない長さまで遅れが延びたコンプレッサーを、同じ計画で動かす。一定の音は、どれだけ遅らせても一定: 途中で無音を読めば、うしろの
/// フィルターが覚えていて、つなぎ終えたあとの音がへこむ (#256)。前からいたコンプレッサーでも同じ。
#[test]
fn a_steady_sound_stays_steady_behind_a_compressor_that_waits_longer() {
    let gains = [2, 3].map(|number| device(number, Gain, &[]));
    let low = lowpass(4, 20.0);
    for (first, delay, passed) in [
        (0, 144, 100),
        (0, 216, 200),
        (0, 900, 600),
        (0, 900, 9_000),
        // 短くなるとき: 新しい線には、前の長さのぶんが残っていない。
        (900, 0, 9_000),
    ] {
        let mut rig = Rig::new(RATE);
        let mut own = idle(1, Compressor);
        own.delay = first;
        rig.settle(&[gains[0], gains[1], low]);
        rig.process(&mut vec![[1.0; 2]; 20_000]);
        rig.settle(&[own, gains[0], gains[1], low]);
        rig.process(&mut vec![[1.0; 2]; passed]);
        own.delay = delay;
        rig.settle(&[own, gains[1], gains[0], low]);
        let mut heard = vec![[1.0; 2]; 4_000];
        rig.process(&mut heard);
        let off = heard.iter().map(|x| (x[0] - 1.0).abs()).fold(0.0, f64::max);
        assert!(off < 1e-6, "{off}: {first} to {delay} after {passed}");
    }
}

/// 遅れが延びたり縮んだりし続けても、待つのは、履歴が枝を覚えていられる長さまで: 動かした並びは、いつか必ず聞こえる。
#[test]
fn a_move_does_not_wait_forever_for_delays_that_come_and_go() {
    let mut own = [idle(1, Compressor), idle(2, Gain), idle(3, Limiter)];
    let mut rig = Rig::new(RATE);
    rig.settle(&own);
    rig.process(&mut sine(2_000));
    own.swap(1, 2);
    for round in 0..200 {
        own[0].delay = if round % 2 == 0 { 0 } else { 500 };
        rig.settle(&own);
        rig.process(&mut sine(50));
    }
    let waits = rig.chain.layers.iter().filter(|layer| layer.sounds());
    assert_eq!(waits.count(), 0);
}
