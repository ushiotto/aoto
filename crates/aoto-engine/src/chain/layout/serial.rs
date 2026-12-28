//! 1 列どうしの変更は、並列ができる前と同じ音のまま。
//!
//! `serial.txt` は、並列のない `main` (`1a63780d`) でこの試しを走らせた、例ごとの、音の重みつきの和。ビットまで同じかは、そのときに
//! 手元で比べた: ここでは、数学の関数の版が違っても通るだけの幅を見る。

use aoto_core::DeviceKind::{Compressor, Drive, Eq, Filter, Gain, Limiter, Saturator};
use aoto_core::{DeviceSettings, ParamId, ParamValue};

use super::super::tests::{both, id, noise, Rig};
use super::super::{DevicePlan, Frame};
use super::tests::{device, idle, RATE};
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

/// 残っている穴。まだ聞こえていない並びに挿したばかりのリミッターが、もう前の音を収めているあいだは、その並びを置き換えられない
/// ([`super::super::ceiling::is_holding`])。5 ms のうちに、リミッターを 6 回以上新しいものに替えて置き場を溢れさせると、いちばん古い
/// 並びが切り落とされて飛ぶ。1 列では、並列ができる前からある (同じ試しで 0.142。いまは 0.108)。ラックのあるチェーンでは、それより
/// 大きい (0.285)。
#[test]
fn only_many_new_limiters_at_once_cut_off_an_order() {
    let [first, second] = [1, 2].map(|number| idle(number, Gain));
    let gap = 16;
    let worst = |layout: &LayoutPlan, changes: usize| {
        let mut rig = Rig::new(RATE);
        let mut heard = vec![[1.0; 2]; 2_000];
        rig.arrange(layout.clone(), &[first, second]);
        rig.process(&mut heard[..500]);
        for (at, part) in heard[500..500 + changes * gap].chunks_mut(gap).enumerate() {
            let last = device(10 + at as u64, Limiter, &[(ParamId::LimCeilingDb, -20.0)]);
            let [one, two] = [[second, first], [first, second]][at % 2];
            rig.arrange(layout.clone(), &[one, two, last]);
            rig.process(part);
        }
        rig.process(&mut heard[500 + changes * gap..]);
        let steps = heard.windows(2).map(|pair| (pair[1][0] - pair[0][0]).abs());
        steps.fold(0.0, f64::max)
    };
    let racked = LayoutPlan::rack(0, &[(2, 1.0), (0, 0.0)]);
    for (layout, most) in [(LayoutPlan::SERIAL, 0.12), (racked, 0.3)] {
        let (fits, spills) = (worst(&layout, 5), worst(&layout, 10));
        assert!(
            fits < 0.02 && (0.05..most).contains(&spills),
            "{fits} {spills}"
        );
    }
}
