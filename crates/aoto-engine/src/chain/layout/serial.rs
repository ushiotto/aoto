//! 1 列どうしの変更は、並列ができる前と同じ音のまま。
//!
//! `serial.txt` は、並列のない `main` (`1a63780d`) でこの試しを走らせた、例ごとの、音の重みつきの和。ビットまで同じかは、そのときに
//! 手元で比べた: ここでは、数学の関数の版が違っても通るだけの幅を見る。

use aoto_core::DeviceKind::{Compressor, Drive, Eq, Filter, Gain, Limiter, Saturator};
use aoto_core::{DeviceSettings, ParamId, ParamValue};

use super::super::tests::{both, id, noise, Rig};
use super::super::{DevicePlan, Frame};

/// 並べ替えだけ、挿してから並べ替え、挿すのと並べ替えを一緒に、続けて 2 つ挿す。レートごとに 64 例ずつ。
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
        for style in 0..4 {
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
                if style != 3 {
                    own.swap(0, 3);
                }
                if style >= 2 {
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
