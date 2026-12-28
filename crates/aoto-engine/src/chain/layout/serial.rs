//! 1 列どうしの変更は、並列ができる前と同じ音のまま。
//!
//! `serial.txt` は、並列のない `main` (`1a63780d`) でこの試しを走らせた、例ごとの、音の重みつきの和。ビットまで同じかは、そのときに
//! 手元で比べた: ここでは、数学の関数の版が違っても通るだけの幅を見る。

use aoto_core::DeviceKind::{Compressor, Drive, Eq, Filter, Gain, Limiter, Saturator};
use aoto_core::{DeviceSettings, ParamId, ParamValue};

use super::super::tests::{both, id, noise, Rig};
use super::super::{DevicePlan, Frame};
use super::tests::{device, RATE};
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
