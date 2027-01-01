//! アナログの音源が、設定どおりに鳴ることと、つまみ・線・LFO が鳴っているノートに効くこと。
//!
//! 並べて通すフィルターが 1 つずつと同じことは `src/synth/group.rs` と `src/voices/analog.rs` のテストが、確保をしないことは
//! `tests/realtime.rs` が確かめる。

#![cfg(test)]

mod one_note;

use aoto_core::{
    AnalogFilter, AnalogWave, Command, Instrument, LfoShape, ParamId, ParamValue, Session,
};
use aoto_engine::Engine;
use one_note::{brightness, far, peak, render, SR};

type Settings<'a> = &'a [(ParamId, ParamValue)];

fn session(settings: Settings<'_>) -> Session {
    one_note::session(Instrument::Analog, settings)
}

fn alone(settings: Settings<'_>, frames: usize) -> Vec<f32> {
    render(&mut Engine::new(SR), &session(settings), frames)
}

fn turned(own: &Session, param: ParamId, value: ParamValue) -> Session {
    let mut own = own.clone();
    own.dispatch(&Command::tune(1, param, value)).expect("tune");
    own
}

/// カットオフ・レゾナンス・幅のつまみは、押さえているノートに効く。ほかは、次のノートから。
#[test]
fn a_turned_knob_is_heard_on_the_sounding_note() {
    let own = [(ParamId::AnWave1, AnalogWave::Pulse.into())];
    let calm = session(&own);
    let still = alone(&own, 14_400);
    let after = |param, value| {
        let mut engine = Engine::new(SR);
        render(&mut engine, &calm, 4_800);
        let heard = render(&mut engine, &turned(&calm, param, value), 9_600);
        assert_eq!(engine.census().started, 1, "{param} struck the note again");
        heard
    };
    for (param, value) in [
        (ParamId::AnCutoffHz, 300.0),
        (ParamId::AnResonance, 0.9),
        (ParamId::AnWidth, 0.1),
    ] {
        let heard = after(param, value.into());
        assert!(
            far(&heard[..2], &still[4_800..4_802]) < 0.02,
            "{param} jumps"
        );
        assert!(far(&heard, &still[4_800..]) > 0.05, "{param} is not heard");
        // つなぎ (5 ms) が済み、フィルターが落ち着けば、はじめからその値だったのと同じ音。
        let told = alone(&[own[0], (param, value.into())], 14_400);
        assert!(far(&heard[4_800..], &told[9_600..]) < 1e-4, "{param}");
    }
    let later: [(ParamId, ParamValue); 6] = [
        (ParamId::AnWave2, AnalogWave::SineWave.into()),
        (ParamId::AnFilter, AnalogFilter::Ladder.into()),
        (ParamId::AnSub, 1.0.into()),
        (ParamId::AnAmount, 24.0.into()),
        (ParamId::AnSustain, 1.0.into()),
        (ParamId::SmpGainDb, 6.0.into()),
    ];
    for (param, value) in later {
        assert_eq!(after(param, value), still[4_800..], "{param}");
    }
}

/// どの設定も、どの波も、どのフィルターも、音に届いている。
#[test]
fn every_setting_reaches_the_sound() {
    let base: [(ParamId, ParamValue); 5] = [
        (ParamId::AnFilter, AnalogFilter::Ladder.into()),
        (ParamId::AnResonance, 0.4.into()),
        (ParamId::AnAmount, 12.0.into()),
        (ParamId::AnSustain, 0.5.into()),
        (ParamId::AnCutoffHz, 700.0.into()),
    ];
    let with = |settings: Settings<'_>| alone(&[&base, settings].concat(), 24_000);
    let mut heard = vec![("the base", with(&[]))];
    let one = |param: ParamId, value: ParamValue| (param.name(), with(&[(param, value)]));
    for wave in [
        AnalogWave::Pulse,
        AnalogWave::Triangle,
        AnalogWave::SineWave,
    ] {
        heard.push(one(ParamId::AnWave1, wave.into()));
        heard.push(one(ParamId::AnWave2, wave.into()));
    }
    for filter in [AnalogFilter::Lp12, AnalogFilter::Bp12, AnalogFilter::Hp12] {
        heard.push(one(ParamId::AnFilter, filter.into()));
    }
    for (param, value) in [
        (ParamId::AnLevel2, 0.0),
        (ParamId::AnSemi2, 7.0),
        (ParamId::AnFine2, 40.0),
        (ParamId::AnSub, 0.8),
        (ParamId::AnNoise, 0.5),
        (ParamId::AnCutoffHz, 4_000.0),
        (ParamId::AnResonance, 0.8),
        (ParamId::AnDriveDb, 18.0),
        (ParamId::AnTrack, 1.0),
        (ParamId::AnAmount, -24.0),
        (ParamId::AnAttackMs, 200.0),
        (ParamId::AnDecayMs, 40.0),
        (ParamId::AnSustain, 0.0),
    ] {
        heard.push(one(param, value.into()));
    }
    for (at, (name, sound)) in heard.iter().enumerate() {
        assert!(peak(sound) > 0.02, "{name}: {}", peak(sound));
        for (other, next) in &heard[at + 1..] {
            let apart = far(sound, next);
            assert!(apart > 0.005, "{name} and {other}: {apart}");
        }
    }
    // 幅は、矩形波と三角波だけのもの。
    let pulse = (ParamId::AnWave1, AnalogWave::Pulse.into());
    let narrow = (ParamId::AnWidth, 0.1.into());
    assert!(far(&with(&[pulse]), &with(&[pulse, narrow])) > 0.05);
    assert_eq!(with(&[]), with(&[narrow]));
}

/// フィルターが閉じるほど暗く、包絡が開けば明るい。ladder は、もっと急に削る。
#[test]
fn the_filter_does_what_its_names_say() {
    let bright = |settings: Settings<'_>| brightness(&alone(settings, 20_000));
    let at = |hz: f32| (ParamId::AnCutoffHz, ParamValue::from(hz));
    let shape = |own: AnalogFilter| (ParamId::AnFilter, ParamValue::from(own));
    assert!(bright(&[at(8_000.0)]) > 3.0 * bright(&[at(500.0)]));
    assert!(bright(&[at(500.0)]) > 1.5 * bright(&[at(500.0), shape(AnalogFilter::Ladder)]));
    assert!(bright(&[at(500.0), shape(AnalogFilter::Hp12)]) > 3.0 * bright(&[at(500.0)]));
    let open = [
        (ParamId::AnAmount, 48.0.into()),
        (ParamId::AnSustain, 1.0.into()),
    ];
    assert!(bright(&[at(500.0), open[0], open[1]]) > 3.0 * bright(&[at(500.0)]));
    // 包絡が着いた先は、そのカットオフで止まっているのと同じ音 (48 半音で 16 倍)。
    let opened = alone(&[at(500.0), open[0], open[1]], 20_000);
    assert!(far(&opened, &alone(&[at(8_000.0)], 20_000)) < 1e-4);
    // ノートは A2 (110 Hz): ついていけば、真ん中の C からの比だけ下がる。
    let tracked = alone(&[at(2_000.0), (ParamId::AnTrack, 1.0.into())], 20_000);
    let told = alone(&[at(2_000.0 * 110.0 / 261.625_58)], 20_000);
    assert!(far(&tracked, &told) < 1e-4);
}

/// 大きさは止めない: 0 dB を超える。歪ませた ladder も、音量で上がる。上げきったレゾナンスは、音源が鳴り止んでも鳴り続ける。
#[test]
fn nothing_holds_the_level_back_and_the_ladder_sings_by_itself() {
    let ladder = (ParamId::AnFilter, ParamValue::from(AnalogFilter::Ladder));
    let gain = |own: f32| (ParamId::SmpGainDb, ParamValue::from(own));
    assert!(peak(&alone(&[gain(24.0)], 20_000)) > 2.0);
    let driven = [ladder, (ParamId::AnDriveDb, 36.0.into())];
    let (calm, loud) = (
        alone(&driven, 20_000),
        alone(&[driven[0], driven[1], gain(24.0)], 20_000),
    );
    let ratio = peak(&loud) / peak(&calm);
    assert!(
        peak(&loud) > 1.0 && (ratio - 15.849).abs() < 0.01,
        "{ratio}"
    );
    let quiet = |resonance: f32| {
        alone(
            &[
                ladder,
                (ParamId::AnResonance, resonance.into()),
                (ParamId::AnDriveDb, 0.0.into()),
                (ParamId::AnLevel2, 0.0.into()),
                (ParamId::AnWave1, AnalogWave::SineWave.into()),
                (ParamId::AnCutoffHz, 3_000.0.into()),
            ],
            24_000,
        )
    };
    // 110 Hz のサインに、3 kHz のあたりの自分の音が乗る。
    assert!(brightness(&quiet(1.0)) > 20.0 * brightness(&quiet(0.8)));
}

/// 線と LFO が、鳴っているノートのカットオフ・レゾナンス・幅を動かす。線の値のまま始まったノートは、つまみの値から滑ってこない。
#[test]
fn lines_and_lfos_move_the_filter_and_the_width() {
    let pulse = (ParamId::AnWave1, ParamValue::from(AnalogWave::Pulse));
    for (param, value) in [
        (ParamId::AnCutoffHz, 600.0_f32),
        (ParamId::AnResonance, 0.9),
        (ParamId::AnWidth, 0.2),
    ] {
        let target = || format!("device_param/1/{param}").parse().expect("a target");
        let mut lined = session(&[pulse]);
        let line = Command::EnvelopeSet {
            track: 1.into(),
            scene: 1.into(),
            target: target(),
            points: vec![format!("0:{value}").parse().expect("a point")],
        };
        lined.dispatch(&line).expect("a line");
        let heard = render(&mut Engine::new(SR), &lined, 20_000);
        let told = alone(&[pulse, (param, value.into())], 20_000);
        assert!(far(&heard, &told) < 1e-5, "{param}: {}", far(&heard, &told));

        let mut swayed = session(&[pulse]);
        let still = render(&mut Engine::new(SR), &swayed, 20_000);
        for command in [
            Command::LfoAdd {
                track: 1.into(),
                shape: LfoShape::Sine,
                rate: "5hz".parse().expect("a rate"),
            },
            Command::LfoSetDepth {
                track: 1.into(),
                lfo: 1.into(),
                target: target().straight().expect("not a macro"),
                depth: 0.4,
            },
        ] {
            swayed.dispatch(&command).expect("an LFO");
        }
        let heard = render(&mut Engine::new(SR), &swayed, 20_000);
        assert!(far(&heard, &still) > 0.05, "{param}");
    }
}
