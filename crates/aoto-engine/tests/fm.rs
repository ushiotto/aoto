//! FM の音源が、設定どおりに鳴ることと、つまみが鳴っているノートに効くこと。
//!
//! 波形そのものは `src/voices/fm.rs` のテストと `tests/voices.rs` の式が、確保をしないことは `tests/realtime.rs` が確かめる。

#![cfg(test)]

use aoto_core::{Command, FmShape, Generation, Instrument, LfoShape, ParamId, ParamValue, Session};
use aoto_engine::plan::RenderPlan;
use aoto_engine::Engine;

const SR: u32 = 48_000;

fn session(settings: &[(ParamId, ParamValue)]) -> Session {
    let track = 1.into();
    let mut commands = vec![
        Command::TrackAdd { name: "Fm".into() },
        Command::SceneAdd { name: "A".into() },
        Command::ClipSet {
            track,
            scene: 1.into(),
            name: "Clip".into(),
        },
        Command::ClipSetLength {
            track,
            scene: 1.into(),
            beats: 8.0,
        },
        Command::tune(1, ParamId::Instrument, Instrument::Fm),
        Command::NoteAdd {
            track,
            scene: 1.into(),
            pitch: 45,
            start: 0.0,
            length: 1.0,
            velocity: 127,
        },
    ];
    commands.extend(
        settings
            .iter()
            .map(|(param, value)| Command::tune(1, *param, *value)),
    );
    commands.push(Command::ClipLaunch {
        track,
        scene: 1.into(),
    });
    let mut session = Session::default();
    for command in &commands {
        session.dispatch(command).expect("setup");
    }
    session
}

fn plan(session: &Session) -> RenderPlan {
    RenderPlan::new(Generation::FIRST, session.project(), session.runtime(), SR)
}

fn render(engine: &mut Engine, session: &Session, frames: usize) -> Vec<f32> {
    let mut out = vec![0.0f32; frames * 2];
    engine.render(&plan(session), &mut out);
    out.iter().step_by(2).copied().collect()
}

fn alone(settings: &[(ParamId, ParamValue)], frames: usize) -> Vec<f32> {
    render(&mut Engine::new(SR), &session(settings), frames)
}

fn peak(samples: &[f32]) -> f32 {
    samples.iter().fold(0.0, |most, own| most.max(own.abs()))
}

/// 隣どうしの差の 2 乗を、音の 2 乗で割ったもの。明るい音ほど大きい。
fn brightness(samples: &[f32]) -> f64 {
    let square = |own: f32| f64::from(own) * f64::from(own);
    let moves: f64 = samples.windows(2).map(|own| square(own[1] - own[0])).sum();
    moves / samples.iter().map(|own| square(*own)).sum::<f64>()
}

fn far(left: &[f32], right: &[f32]) -> f32 {
    assert_eq!(left.len(), right.len());
    let apart = left.iter().zip(right).map(|(l, r)| (l - r).abs());
    apart.fold(0.0, f32::max)
}

/// つまみを回したあとの計画が届くと、押さえているノートの深さと高さの比が、5 ms で新しい値になる。包絡と形は、次のノートから。
#[test]
fn a_turned_knob_is_heard_on_the_sounding_note() {
    let moves: [(ParamId, ParamValue); 3] = [
        (ParamId::FmIndex, 20.0.into()),
        (ParamId::FmRatio, 3.0.into()),
        (ParamId::FmFine, 50.0.into()),
    ];
    for (param, value) in moves {
        let mut own = session(&[]);
        let mut engine = Engine::new(SR);
        render(&mut engine, &own, 4_800);
        own.dispatch(&Command::tune(1, param, value)).expect("tune");
        let heard = render(&mut engine, &own, 9_600);
        let still = &alone(&[], 14_400)[4_800..];
        assert!(far(&heard, still) > 0.01, "{param} is not heard");
        assert!(far(&heard[..2], &still[..2]) < 0.01, "{param} jumps");
        assert_eq!(engine.census().started, 1, "{param} struck the note again");
    }
    let mut own = session(&[]);
    let mut engine = Engine::new(SR);
    render(&mut engine, &own, 4_800);
    own.dispatch(&Command::tune(1, ParamId::FmIndex, 20.0))
        .expect("tune");
    let heard = render(&mut engine, &own, 9_600);
    let told = alone(&[(ParamId::FmIndex, 20.0.into())], 14_400);
    assert!(far(&heard[240..], &told[5_040..]) < 1e-5);
    let later: [(ParamId, ParamValue); 4] = [
        (ParamId::FmShape, FmShape::Square.into()),
        (ParamId::FmSustain, 0.0.into()),
        (ParamId::SmpSustain, 0.0.into()),
        (ParamId::SmpGainDb, 6.0.into()),
    ];
    for (param, value) in later {
        let mut own = session(&[]);
        let mut engine = Engine::new(SR);
        render(&mut engine, &own, 4_800);
        own.dispatch(&Command::tune(1, param, value)).expect("tune");
        let heard = render(&mut engine, &own, 9_600);
        assert_eq!(heard, alone(&[], 14_400)[4_800..], "{param}");
    }
}

/// 同じ中身の計画が、つまみの動いている途中を含めて何度届いても、出力は変わらない。
#[test]
fn an_equal_plan_changes_nothing_even_while_a_knob_moves() {
    let turned = session(&[
        (ParamId::FmIndex, 30.0.into()),
        (ParamId::FmRatio, 2.5.into()),
    ]);
    let play = |blocks: &[usize]| {
        let mut engine = Engine::new(SR);
        let mut heard = render(&mut engine, &session(&[]), 1_000);
        for frames in blocks {
            heard.extend(render(&mut engine, &turned, *frames));
        }
        heard.iter().map(|own| own.to_bits()).collect::<Vec<_>>()
    };
    assert_eq!(play(&[6_000]), play(&[1, 100, 39, 200, 660, 5_000]));
}

/// どの設定も、音に届いている。
#[test]
fn every_setting_reaches_the_sound() {
    let plain = alone(&[], 30_000);
    let held = 1_000..20_000;
    let own = |settings: &[(ParamId, ParamValue)]| alone(settings, 30_000);
    let bright = brightness(&plain[held.clone()]);
    for (param, value) in [
        (ParamId::FmIndex, ParamValue::from(20.0)),
        (ParamId::FmRatio, 7.0.into()),
        (ParamId::FmShape, FmShape::Square.into()),
    ] {
        assert!(
            brightness(&own(&[(param, value)])[held.clone()]) > 2.0 * bright,
            "{param}"
        );
    }
    let dull = own(&[(ParamId::FmIndex, 0.0.into())]);
    assert!(brightness(&dull[held.clone()]) < 0.5 * bright);
    // 深さの包絡: 立ち上がりの途中は暗く、サステイン 0 なら、下がりきったあとは深さ 0 と同じ音。
    let slow = own(&[(ParamId::FmAttackMs, 1_000.0.into())]);
    assert!(brightness(&slow[..2_000]) < 0.5 * brightness(&plain[..2_000]));
    let falling = own(&[
        (ParamId::FmSustain, 0.0.into()),
        (ParamId::FmDecayMs, 50.0.into()),
    ]);
    assert!(brightness(&falling[..500]) > 1.5 * brightness(&dull[..500]));
    assert!(far(&falling[2_500..20_000], &dull[2_500..20_000]) < 1e-5);
    // 音量の包絡と大きさは、サンプラーと同じ値で決まる。
    let soft = own(&[(ParamId::SmpAttackMs, 100.0.into())]);
    assert!(peak(&soft[..480]) < 0.2 * peak(&plain[..480]));
    let low = own(&[
        (ParamId::SmpSustain, 0.25.into()),
        (ParamId::SmpDecayMs, 50.0.into()),
    ]);
    let ratio = peak(&low[10_000..20_000]) / peak(&plain[10_000..20_000]);
    assert!((ratio - 0.25).abs() < 0.001, "{ratio}");
    let long = own(&[(ParamId::SmpReleaseMs, 100.0.into())]);
    assert_eq!(peak(&plain[24_480..]), 0.0);
    assert!(peak(&long[24_480..25_000]) > 0.02 && peak(&long[28_801..]) == 0.0);
    let loud = own(&[(ParamId::SmpGainDb, 24.0.into())]);
    assert!(
        peak(&loud) > 2.5,
        "0 dB を超えても止めない: {}",
        peak(&loud)
    );
}

/// トラック 1 のクリップに、音源の `param` の線を書く。
fn line(param: ParamId, points: &str) -> Command {
    Command::EnvelopeSet {
        track: 1.into(),
        scene: 1.into(),
        target: format!("device_param/1/{param}").parse().unwrap(),
        points: points.split(' ').map(|own| own.parse().unwrap()).collect(),
    }
}

fn with(mut own: Session, commands: &[Command]) -> Session {
    for command in commands {
        own.dispatch(command).expect("command");
    }
    own
}

fn heard(own: &Session, frames: usize) -> Vec<f32> {
    render(&mut Engine::new(SR), own, frames)
}

/// 動かない線は、その値のつまみと 1 ビットも違わない。線が動かしているあいだ、つまみは効かない。
#[test]
fn a_flat_line_is_the_knob_at_its_value() {
    for (param, points, value) in [
        (ParamId::FmIndex, "0:20", 20.0),
        (ParamId::FmRatio, "0:3.5:hold", 3.5),
        (ParamId::FmFine, "0:-40 2:-40", -40.0),
    ] {
        let lined = with(session(&[]), &[line(param, points)]);
        let knob = alone(&[(param, value.into())], 40_000);
        assert_eq!(heard(&lined, 40_000), knob, "{param}");
        assert!(far(&knob, &alone(&[], 40_000)) > 0.01, "{param}");
        let turned = with(lined, &[Command::tune(1, param, 1.0)]);
        assert_eq!(heard(&turned, 40_000), knob, "{param}");
    }
}

/// 線・LFO・両方が、鳴っているノートを動かす。深さを上げていく線では、ノートは、だんだん明るくなる。
#[test]
fn lines_and_lfos_move_the_sounding_note() {
    // 120 BPM: 1 拍は 24,000 フレーム。
    let rising = with(session(&[]), &[line(ParamId::FmIndex, "0:0.5 1:60")]);
    let parts: Vec<f64> = heard(&rising, 24_000)
        .chunks(6_000)
        .map(brightness)
        .collect();
    assert!(
        parts.windows(2).all(|own| own[1] > 1.5 * own[0]),
        "{parts:?}"
    );
    let swayed = |own: Session| {
        let target = "device_param/1/fm_index".parse().unwrap();
        let (track, lfo) = (1.into(), 1.into());
        let (shape, rate) = (LfoShape::Square, "1".parse().unwrap());
        let depth = Command::LfoSetDepth {
            track,
            lfo,
            target,
            depth: 0.4,
        };
        with(own, &[Command::LfoAdd { track, shape, rate }, depth])
    };
    // 四角の LFO: 半拍ごとに、明るい音と暗い音が入れ替わる。
    let own = heard(&swayed(session(&[])), 24_000);
    let (up, down) = (brightness(&own[500..12_000]), brightness(&own[12_500..]));
    assert!(up > 10.0 * down, "{up} {down}");
    let both = heard(&swayed(rising.clone()), 24_000);
    assert!(far(&both, &heard(&rising, 24_000)) > 0.05);
    assert!(far(&both, &own) > 0.05);
}

/// 値はトラックに 1 つ: 線が動いている途中で始まったノートは、深さの包絡が平らなら、前から鳴っているノートと同じ深さで鳴る。
#[test]
fn a_new_note_joins_the_value_of_the_track() {
    let moving = |points: &str| with(session(&[]), &[line(ParamId::FmIndex, points)]);
    let second = |own: Session| {
        let note = Command::NoteAdd {
            track: 1.into(),
            scene: 1.into(),
            pitch: 45,
            start: 0.5,
            length: 0.5,
            velocity: 127,
        };
        let both = heard(&with(own.clone(), &[note]), 24_000);
        let first = heard(&own, 24_000);
        let own = both.iter().zip(first).map(|(own, first)| own - first);
        own.skip(12_000).collect::<Vec<_>>()
    };
    let (rising, high) = (second(moving("0:0.5 1:60")), second(moving("0:60")));
    assert!(brightness(&rising[..2_000]) < 0.3 * brightness(&high[..2_000]));
    let ends = brightness(&rising[10_000..]) / brightness(&high[10_000..]);
    assert!((0.7..1.3).contains(&ends), "{ends}");
}

/// 音がないあいだにつまみを回したら、次のノートは、途中からではなく、その値から始まる。鳴っているあいだなら、途中の値から。
#[test]
fn a_note_after_silence_starts_at_the_value_itself() {
    let turn = |played: usize| {
        let mut own = session(&[]);
        let start = 1.5;
        let track = 1.into();
        let scene = 1.into();
        let note = Command::NoteAdd {
            track,
            scene,
            pitch: 45,
            start,
            length: 1.0,
            velocity: 127,
        };
        own = with(own, &[note]);
        let mut engine = Engine::new(SR);
        render(&mut engine, &own, played);
        own = with(own, &[Command::tune(1, ParamId::FmIndex, 40.0)]);
        let rest = render(&mut engine, &own, 36_100 - played);
        (
            rest[rest.len() - 100..].to_vec(),
            heard(&own, 36_100)[36_000..].to_vec(),
        )
    };
    // 最初のノートは 24,000 フレームめに離れ、480 フレームで消える。次は 36,000 フレームめ。
    let (late, told) = turn(35_990);
    assert!(peak(&told) > 0.05);
    assert_eq!(late, told);
}

/// 音源を替えて使われなくなった線は、残っていても、音を 1 ビットも変えない。戻せば、また動かす。
#[test]
fn a_line_on_a_value_the_source_does_not_use_does_nothing() {
    let lined = with(session(&[]), &[line(ParamId::FmIndex, "0:0.5 1:60")]);
    let saw = Command::tune(1, ParamId::Instrument, Instrument::Saw);
    let other = with(lined.clone(), std::slice::from_ref(&saw));
    let plain = with(session(&[]), &[saw]);
    assert_eq!(heard(&other, 24_000), heard(&plain, 24_000));
    let again = with(
        other,
        &[Command::tune(1, ParamId::Instrument, Instrument::Fm)],
    );
    assert_eq!(heard(&again, 24_000), heard(&lined, 24_000));
}

/// 線が動かしている音の途中で音源を替えても、余韻は、聞いていた値のまま消える (つまみの値へ跳ばない)。
#[test]
fn a_released_note_keeps_what_it_heard_when_the_source_changes() {
    let release = (ParamId::SmpReleaseMs, 500.0.into());
    let own = with(session(&[release]), &[line(ParamId::FmIndex, "0:50")]);
    let mut engine = Engine::new(SR);
    render(&mut engine, &own, 24_100);
    let still = heard(&own, 25_000)[24_100..].to_vec();
    let own = with(
        own,
        &[Command::tune(1, ParamId::Instrument, Instrument::Saw)],
    );
    assert_eq!(render(&mut engine, &own, 900), still);
}
