//! 有限でない値の入ったデバイス ([`crate::broken`])。

use aoto_core::{BandSwitch, ChainPart, DeviceKind, DeviceSettings, Filter, ParamId, ParamValue};

use super::{both, gain, noise, DevicePlan, Frame, Rig};

const RATE: u32 = 48_000;

/// `kind` のデバイス 1 つ。
fn rig(kind: DeviceKind) -> Rig {
    let mut rig = Rig::new(RATE);
    rig.settle(&[DevicePlan {
        settings: DeviceSettings::default_of(kind),
        ..gain(1, 0.0)
    }]);
    rig
}

/// どのデバイスも、有限でない値を外へ出さず、次のブロックからまた鳴る。
#[test]
fn every_effect_sounds_again_after_a_broken_sound() {
    let audio = |kind: &DeviceKind| kind.part() == ChainPart::Audio;
    for kind in DeviceKind::ALL.into_iter().filter(audio) {
        for bad in [f64::NAN, f64::INFINITY] {
            let mut rig = rig(kind);
            let mut sound: Vec<Frame> = both(&noise(3, 500));
            sound[200] = [bad, 0.1];
            rig.process(&mut sound);
            assert!(
                sound.as_flattened().iter().all(|x| x.is_finite()),
                "{kind:?}"
            );
            let before = rig.broken.count();
            let mut after = both(&noise(4, 20_000));
            rig.process(&mut after);
            assert!(after[10_000..].as_flattened().iter().any(|x| *x != 0.0));
            assert!(after.as_flattened().iter().all(|x| x.is_finite()));
            assert_eq!(rig.broken.count(), before, "{kind:?}: まだ壊れています");
        }
    }
}

/// 値を巡らせるデバイス (EQ) が壊れれば、数に出て、次のブロックは、まっさらなデバイスと同じ音になる。
#[test]
fn a_broken_filter_is_counted_and_starts_afresh() {
    for kind in [DeviceKind::Filter, DeviceKind::Eq] {
        let mut plan = gain(1, 0.0);
        plan.settings = DeviceSettings::default_of(kind);
        let values: [(ParamId, ParamValue); 2] = [
            (ParamId::Filter, Filter::Lowpass.into()),
            (ParamId::EqLowCut, BandSwitch::Enabled.into()),
        ];
        for (param, value) in values {
            if param.device() == kind {
                plan.settings.set(param, value).expect("a value");
            }
        }
        let made = || {
            let mut rig = Rig::new(RATE);
            rig.settle(&[plan]);
            rig
        };
        let (mut broken, mut fresh) = (made(), made());
        let mut bad = both(&noise(3, 500));
        bad[200][0] = f64::NAN;
        broken.process(&mut bad);
        assert_eq!(broken.broken.count(), 300, "{kind:?}");
        let (mut heard, mut expected) = (both(&noise(4, 500)), both(&noise(4, 500)));
        broken.process(&mut heard);
        fresh.process(&mut expected);
        assert_eq!(heard, expected, "{kind:?}");
    }
}
