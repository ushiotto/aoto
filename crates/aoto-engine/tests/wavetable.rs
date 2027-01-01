//! ウェーブテーブルの音源が、設定どおりに鳴ることと、つまみ・線・LFO が鳴っているノートに効くこと。
//!
//! 波形そのものは `src/voices/wavetable.rs` のテストと `tests/voices.rs` の式が、確保をしないことは `tests/realtime.rs` が確かめる。

#![cfg(test)]

mod one_note;

use aoto_core::{Command, Instrument, LfoShape, ParamId, ParamValue, Session, WaveTable};
use aoto_engine::Engine;
use one_note::{brightness, far, peak, render, SR};

fn session(settings: &[(ParamId, ParamValue)]) -> Session {
    let own = [
        (ParamId::WtTable, WaveTable::Sync.into()),
        (ParamId::WtPosition, 0.3.into()),
    ];
    one_note::session(Instrument::Wavetable, &[&own, settings].concat())
}

fn alone(settings: &[(ParamId, ParamValue)], frames: usize) -> Vec<f32> {
    render(&mut Engine::new(SR), &session(settings), frames)
}

fn turned(own: &Session, param: ParamId, value: ParamValue) -> Session {
    let mut own = own.clone();
    own.dispatch(&Command::tune(1, param, value)).expect("tune");
    own
}

/// 位置とワープのつまみは、押さえているノートに 5 ms で効く。表と包絡は、次のノートから。
#[test]
fn a_turned_knob_is_heard_on_the_sounding_note() {
    let calm = session(&[]);
    let still = alone(&[], 14_400);
    let after = |param, value| {
        let mut engine = Engine::new(SR);
        render(&mut engine, &calm, 4_800);
        let heard = render(&mut engine, &turned(&calm, param, value), 9_600);
        assert_eq!(engine.census().started, 1, "{param} struck the note again");
        heard
    };
    for param in [ParamId::WtPosition, ParamId::WtWarp] {
        let heard = after(param, 0.8.into());
        assert!(
            far(&heard[..2], &still[4_800..4_802]) < 0.02,
            "{param} jumps"
        );
        assert!(far(&heard, &still[4_800..]) > 0.05, "{param} is not heard");
        let told = alone(&[(param, 0.8.into())], 14_400);
        assert!(far(&heard[240..], &told[5_040..]) < 1e-5, "{param}");
    }
    let later: [(ParamId, ParamValue); 4] = [
        (ParamId::WtTable, WaveTable::Static.into()),
        (ParamId::WtAmount, 0.5.into()),
        (ParamId::WtSustain, 1.0.into()),
        (ParamId::SmpGainDb, 6.0.into()),
    ];
    for (param, value) in later {
        assert_eq!(after(param, value), still[4_800..], "{param}");
    }
}

/// どの設定も、どの表も、音に届いている。
#[test]
fn every_setting_reaches_the_sound() {
    let plain = alone(&[], 30_000);
    let own = |settings: &[(ParamId, ParamValue)]| alone(settings, 30_000);
    let mut heard = vec![plain.clone()];
    // 表どうしは、始まりの近くではどれもサイン波に近いことがあるので、奥で比べる。
    for table in WaveTable::BUILT.iter().copied() {
        heard.push(own(&[
            (ParamId::WtTable, table.into()),
            (ParamId::WtPosition, 0.8.into()),
        ]));
    }
    heard.push(own(&[(ParamId::WtPosition, 1.0.into())]));
    heard.push(own(&[(ParamId::WtWarp, 1.0.into())]));
    for (at, one) in heard.iter().enumerate() {
        assert!(peak(one) > 0.05 && peak(one) < 1.0, "{at}: {}", peak(one));
        for (next, other) in heard.iter().enumerate().skip(at + 1) {
            let apart = far(one, other);
            assert!(apart > 0.05, "{at} and {next}: {apart}");
        }
    }
    // ワープは、暗い波ほど、はっきり明るくする。
    let sine = |warp: f32| {
        own(&[
            (ParamId::WtTable, WaveTable::Shapes.into()),
            (ParamId::WtPosition, 0.0.into()),
            (ParamId::WtWarp, warp.into()),
        ])
    };
    assert!(brightness(&sine(0.8)) > 4.0 * brightness(&sine(0.0)));

    // 位置の包絡: 着いた先は、その位置で止まっているのと同じ音。
    let sweep = |settings: &[(ParamId, ParamValue)]| {
        own(&[&[(ParamId::WtAmount, 0.5.into())], settings].concat())
    };
    let up = own(&[(ParamId::WtPosition, 0.8.into())]);
    let held = sweep(&[(ParamId::WtSustain, 1.0.into())]);
    assert!(far(&held, &up) < 1e-5);
    let fallen = sweep(&[(ParamId::WtDecayMs, 50.0.into())]);
    assert!(far(&fallen[2_500..], &plain[2_500..]) < 1e-5);
    assert!(far(&fallen[..2_000], &plain[..2_000]) > 0.05);
    let slow = sweep(&[
        (ParamId::WtAttackMs, 100.0.into()),
        (ParamId::WtSustain, 1.0.into()),
    ]);
    assert!(far(&slow[..20], &plain[..20]) < 0.02);
    assert!(far(&slow[4_800..], &up[4_800..]) < 1e-5);

    // 音量の包絡と大きさは、サンプラーと同じ値で決まる。0 dB を超えても止めない。
    let loud = own(&[(ParamId::SmpGainDb, 24.0.into())]);
    assert!(peak(&loud) > 2.0, "{}", peak(&loud));
    let long = own(&[(ParamId::SmpReleaseMs, 100.0.into())]);
    assert_eq!(peak(&plain[24_480..]), 0.0);
    assert!(peak(&long[24_480..25_000]) > 0.02 && peak(&long[28_801..]) == 0.0);
}

/// 線と LFO が、鳴っているノートの位置とワープを動かす。
#[test]
fn lines_and_lfos_move_the_position_and_the_warp() {
    for param in [ParamId::WtPosition, ParamId::WtWarp] {
        let target = || format!("device_param/1/{param}").parse().expect("a target");
        let mut lined = session(&[]);
        let line = Command::EnvelopeSet {
            track: 1.into(),
            scene: 1.into(),
            target: target(),
            points: vec!["0:0.9".parse().expect("a point")],
        };
        lined.dispatch(&line).expect("a line");
        let heard = render(&mut Engine::new(SR), &lined, 20_000);
        assert!(far(&heard, &alone(&[(param, 0.9.into())], 20_000)) < 1e-6);

        let mut swayed = session(&[(param, 0.5.into())]);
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

/// 音源を FM と取り替えると、前の音源の余韻は、自分の値のまま消える: 新しい音源の動く値を、自分のものとは読まない。
#[test]
fn the_tail_of_the_former_instrument_keeps_its_own_values() {
    let tail = [(ParamId::SmpReleaseMs, 500.0.into())];
    for (first, then, params) in [
        (
            Instrument::Fm,
            Instrument::Wavetable,
            ["wt_position", "wt_warp"],
        ),
        (
            Instrument::Wavetable,
            Instrument::Fm,
            ["fm_ratio", "fm_index"],
        ),
    ] {
        let before = one_note::session(first, &tail);
        let after = |sways: bool| {
            let mut own = turned(&before, ParamId::Instrument, then.into());
            // 新しい音源は、ノートを鳴らさない。
            own.dispatch(&Command::ClipClear {
                track: 1.into(),
                scene: 1.into(),
            })
            .expect("clear");
            own.dispatch(&Command::LfoAdd {
                track: 1.into(),
                shape: LfoShape::Square,
                rate: "20hz".parse().expect("a rate"),
            })
            .expect("an LFO");
            for param in params {
                own.dispatch(&Command::LfoSetDepth {
                    track: 1.into(),
                    lfo: 1.into(),
                    target: format!("device_param/1/{param}").parse().expect("a target"),
                    depth: if sways { 0.9 } else { 0.0 },
                })
                .expect("depth");
            }
            let mut engine = Engine::new(SR);
            render(&mut engine, &before, 4_800);
            render(&mut engine, &own, 9_600)
        };
        assert!(peak(&after(false)[..4_800]) > 0.01, "no tail");
        assert_eq!(after(true), after(false), "{first:?}");
    }
}
