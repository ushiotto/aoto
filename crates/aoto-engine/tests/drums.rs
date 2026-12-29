//! ドラムのパッド (`aoto_engine::voices` の `Source::Drums`) を、エンジンを通して確かめる。
//!
//! パッド 1 枚は、同じ設定のサンプラーがノート 60 で鳴らす音と、1 ビットも違わない。ノートと強さは、どのパッドかを選ぶだけ。

#![cfg(test)]

mod sampler_support;

use aoto_core::strategies::param_value;
use aoto_core::{
    BandSwitch, ClipRef, Command, Instrument, MidiMessage, Pad, PadUse, ParamHome, ParamId,
    ParamValue, SampleFrame, SampleMode,
};
use aoto_engine::live::{LiveDeed, LiveEvent, LiveSource};
use aoto_engine::plan::RenderPlan;
use aoto_engine::voices::{Census, VOICES_PER_TRACK};
use aoto_engine::Engine;
use aoto_pcm::Pcm;
use proptest::prelude::*;
use sampler_support::*;

/// 1 拍のフレーム数 (120 BPM)。
const BEAT: usize = 24_000;

fn render(engine: &mut Engine, plan: &RenderPlan, frames: usize) -> Vec<[f32; 2]> {
    let mut out = vec![0.0_f32; frames * 2];
    engine.render(plan, &mut out);
    out.as_chunks::<2>().0.to_vec()
}

fn play(studio: &Studio, frames: usize) -> Vec<[f32; 2]> {
    render(&mut Engine::new(SR), &studio.plan(), frames)
}

fn bits(out: &[[f32; 2]]) -> Vec<[u32; 2]> {
    out.iter().map(|own| own.map(f32::to_bits)).collect()
}

fn silent(out: &[[f32; 2]]) -> bool {
    out.iter().flatten().all(|x| *x == 0.0)
}

/// 左右で違う、長さ `frames` の音。`seed` ごとに違う。
fn sound_of(seed: u32, frames: usize) -> Pcm {
    let wave = |cycles: f64| {
        let wave = |n: usize| 0.4 * (std::f64::consts::TAU * cycles * n as f64).cos();
        (0..frames).map(wave).collect::<Vec<f64>>()
    };
    let cycles = 0.003 + f64::from(seed) * 0.0017;
    sound(44_100, &[wave(cycles), wave(cycles * 1.31)])
}

fn pad(note: u8, asset: Option<usize>, (low, high): (u8, u8)) -> Command {
    Command::PadAdd {
        track: 1.into(),
        note,
        asset: asset.map(Into::into),
        low: Some(low),
        high: Some(high),
        name: None,
    }
}

fn turn(pad: usize, param: ParamId, value: impl Into<ParamValue>) -> Command {
    Command::DeviceSetParam {
        track: 1.into(),
        device: ParamHome::Pad { pad: pad.into() },
        param,
        value: value.into(),
    }
}

const ANY: (u8, u8) = (1, 127);

/// パッド `pads` (ノート、強さ) を、それぞれ別の音で並べて、クリップを起動したもの。
fn kit(notes: &[NoteSpec], pads: &[(u8, (u8, u8))]) -> Studio {
    let mut studio = Studio::new(4.0, notes);
    for (seed, &(note, strengths)) in (0..).zip(pads) {
        let asset = studio.add(sound_of(seed, 6_000));
        studio.run(&[pad(note, Some(asset), strengths)]);
    }
    studio.run(&[LAUNCH]);
    studio
}

/// サンプラーとパッドの、どちらにもあるパラメータと、範囲の中の値。
fn values() -> impl Strategy<Value = Vec<(ParamId, ParamValue)>> {
    let shared: Vec<ParamId> = Pad::params()
        .filter(|param| param.descriptor().pads == PadUse::Both)
        .collect();
    let one = |param: ParamId| param_value(param).prop_map(move |value| (param, value));
    shared.into_iter().map(one).collect::<Vec<_>>()
}

/// 始まり、長さ (拍)、強さ。
fn beats() -> impl Strategy<Value = Vec<(f64, f64, u8)>> {
    let step = (0u8..12).prop_map(|step| f64::from(step) / 4.0);
    let length = (1u8..8).prop_map(|step| f64::from(step) / 8.0);
    prop::collection::vec((step, length, 1u8..=127), 1..6)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// パッドは、同じ設定のサンプラーがノート 60 で鳴らすのと同じ音。頭からでも、途中へ移ってからでも。
    #[test]
    fn a_pad_is_the_sampler_playing_note_60(
        values in values(),
        beats in beats(),
        note in 0u8..=127,
        to in 0u64..40_000,
        rate in prop::sample::select(vec![44_100u32, 48_000]),
    ) {
        let studio = |pitch: u8, drums: bool| {
            let notes: Vec<NoteSpec> = beats
                .iter()
                .map(|&(start, length, velocity)| (pitch, start, length, velocity))
                .collect();
            let mut studio = Studio::new(4.0, &notes);
            let asset = studio.add(sound_of(1, 9_000));
            if drums {
                studio.run(&[pad(note, Some(asset), ANY)]);
            } else {
                let (track, asset) = (1.into(), asset.into());
                studio.run(&[
                    Command::TrackSetSample { track, asset },
                    // 足したばかりのパッドは、ここだけがサンプラーの既定と違う。
                    Command::tune(1, ParamId::SmpMode, SampleMode::OneShot),
                ]);
            }
            for &(param, value) in &values {
                // 範囲どうしが合わない値は、どちらも断る。
                let command = if drums { turn(1, param, value) } else { Command::tune(1, param, value) };
                let _ = studio.session.dispatch(&command);
            }
            studio.run(&[LAUNCH]);
            studio
        };
        let heard = |studio: &Studio| {
            let mut engine = Engine::new(rate);
            let plan = studio.plan_at(rate);
            let mut out = render(&mut engine, &plan, 30_000);
            engine.locate(SampleFrame::new(to));
            out.extend(render(&mut engine, &plan, 30_000));
            (bits(&out), engine.census())
        };
        prop_assert!(heard(&studio(note, true)) == heard(&studio(60, false)));
    }
}

/// どのノートの、どの強さでも、鳴るのは、そこを持つパッドの音だけ。
#[test]
fn a_note_finds_the_one_pad_that_holds_it() {
    let pads = [
        (0, ANY),
        (36, (1, 40)),
        (36, (41, 100)),
        (36, (110, 127)),
        (38, (64, 64)),
        (127, ANY),
    ];
    for note in [0u8, 1, 35, 36, 37, 38, 39, 126, 127] {
        for velocity in [1u8, 40, 41, 63, 64, 65, 100, 101, 109, 110, 127] {
            let heard = play(&kit(&[(note, 0.0, 1.0, velocity)], &pads), 2_000);
            let holds = |&&(own, (low, high)): &&(u8, (u8, u8))| {
                own == note && (low..=high).contains(&velocity)
            };
            assert!(pads.iter().filter(holds).count() <= 1);
            let Some(at) = pads.iter().position(|own| holds(&own)) else {
                assert!(silent(&heard), "{note} at {velocity}");
                continue;
            };
            let mut alone = Studio::new(4.0, &[(60, 0.0, 1.0, velocity)]);
            let asset = alone.add(sound_of(u32::try_from(at).expect("small"), 6_000));
            let (track, asset) = (1.into(), asset.into());
            alone.run(&[
                Command::TrackSetSample { track, asset },
                Command::tune(1, ParamId::SmpMode, SampleMode::OneShot),
                LAUNCH,
            ]);
            assert_eq!(
                bits(&heard),
                bits(&play(&alone, 2_000)),
                "{note} at {velocity}"
            );
            assert!(!silent(&heard));
        }
    }
}

/// パンは、ストリップと同じ直線のバランス。片側へ振りきれば、反対側はちょうど 0 で、こちら側は変わらない。ほかのパッドは動かない。
#[test]
fn the_pan_of_a_pad_moves_only_that_pad() {
    let kit = || {
        kit(
            &[(36, 0.0, 1.0, 100), (38, 1.0, 1.0, 100)],
            &[(36, ANY), (38, ANY)],
        )
    };
    let middle = play(&kit(), BEAT * 2);
    for pan in [-1.0_f32, -0.5, 0.25, 1.0] {
        let mut studio = kit();
        studio.run(&[turn(1, ParamId::PadPan, pan)]);
        let heard = play(&studio, BEAT * 2);
        assert_eq!(bits(&heard[BEAT..]), bits(&middle[BEAT..]), "{pan}");
        let sides = [(1.0 - pan).min(1.0), (1.0 + pan).min(1.0)];
        for (own, was) in heard[..BEAT].iter().zip(&middle) {
            for side in [0, 1] {
                assert!((own[side] - was[side] * sides[side]).abs() < 1e-6, "{pan}");
            }
        }
    }
}

/// ミュートしたパッドと、音のないパッドは、発音も使わない。ミュートは、次に弾いた音から効く。
#[test]
fn a_muted_or_an_empty_pad_takes_no_voice() {
    let notes = [(36, 0.0, 0.5, 100), (36, 2.0, 0.5, 100)];
    let mut studio = kit(&notes, &[(36, ANY)]);
    let whole = play(&studio, BEAT * 3);
    let mut engine = Engine::new(SR);
    let mut heard = render(&mut engine, &studio.plan(), 100);
    studio.run(&[turn(1, ParamId::PadMute, BandSwitch::Enabled)]);
    heard.extend(render(&mut engine, &studio.plan(), BEAT * 3 - 100));
    assert_eq!(bits(&heard[..BEAT * 2]), bits(&whole[..BEAT * 2]));
    assert!(!silent(&whole[BEAT * 2..]) && silent(&heard[BEAT * 2..]));
    assert_eq!(engine.census().started, 1);

    let mut empty = Studio::new(4.0, &notes);
    empty.run(&[pad(36, None, ANY), LAUNCH]);
    let mut engine = Engine::new(SR);
    assert!(silent(&render(&mut engine, &empty.plan(), BEAT * 3)));
    assert_eq!(engine.census(), Census::default());
}

/// まだ届いていない音のパッドだけが黙っている。届いたら、次に弾いた音から鳴る。
#[test]
fn a_sound_that_arrives_later_sounds_from_the_next_hit() {
    let notes = [
        (36, 0.0, 0.5, 100),
        (38, 0.0, 0.5, 100),
        (36, 2.0, 0.5, 100),
    ];
    let mut studio = kit(&notes, &[(38, ANY)]);
    let only = play(&studio, BEAT);
    let late = sound_of(5, 6_000);
    let (asset, content) = studio.declare(&late);
    studio.run(&[pad(36, Some(asset), ANY)]);
    let mut engine = Engine::new(SR);
    let first = render(&mut engine, &studio.plan(), BEAT);
    assert_eq!(bits(&first), bits(&only));
    studio.put(content, late);
    assert!(silent(&render(&mut engine, &studio.plan(), BEAT)));
    assert!(!silent(&render(&mut engine, &studio.plan(), BEAT)));
}

/// 鳴っている音は、弾いたときのパッドの音のまま: ノートを別のパッドへ移しても、パッドのノートを替えても、消しても、高さも音も変わらない。
#[test]
fn what_already_sounds_stays_with_its_pad() {
    let kit = || kit(&[(36, 0.0, 2.0, 100)], &[(36, ANY), (48, ANY)]);
    let whole = bits(&play(&kit(), 5_000));
    let clip = ClipRef::Scene(1.into());
    let track = 1.into();
    let edits = [
        Command::NoteMove {
            track,
            scene: clip,
            note: 1.into(),
            pitch: 48,
            start: 0.0,
        },
        Command::PadSetKeys {
            track,
            pad: 1.into(),
            note: 40,
            low: None,
            high: None,
        },
        Command::PadRemove {
            track,
            pad: 1.into(),
        },
        turn(1, ParamId::SmpGainDb, -20.0),
    ];
    for edit in edits {
        let mut studio = kit();
        let mut engine = Engine::new(SR);
        let mut heard = render(&mut engine, &studio.plan(), 1_000);
        studio.run(std::slice::from_ref(&edit));
        heard.extend(render(&mut engine, &studio.plan(), 4_000));
        assert_eq!(bits(&heard), whole, "{edit:?}");
    }
}

/// 弾いた鍵も同じ: 高さはノート 60 のまま、強さがパッドを選び、ピッチベンドはサンプラーと同じだけ動かす。
#[test]
fn keys_and_the_bend_play_a_pad_like_the_sampler() {
    let mut drums = kit(&[], &[(36, (1, 99)), (36, (100, 127))]);
    let mut alone = Studio::playing(sound_of(1, 6_000), 4.0, &[]);
    alone.set(ParamId::SmpMode, SampleMode::OneShot);
    let (track, armed) = (1.into(), true);
    for studio in [&mut drums, &mut alone] {
        studio.run(&[Command::TrackSetArm { track, armed }]);
    }
    let heard = |studio: &Studio, key: u8| {
        let channel = 0;
        let events = [
            (
                0,
                MidiMessage::NoteOn {
                    channel,
                    key,
                    velocity: 110,
                },
            ),
            (
                700,
                MidiMessage::Bend {
                    channel,
                    value: 5_000,
                },
            ),
            (2_000, MidiMessage::NoteOff { channel, key }),
        ]
        .map(|(offset, message)| LiveEvent {
            offset,
            deed: LiveDeed::Message {
                source: LiveSource(1),
                message,
            },
        });
        let mut out = vec![0.0_f32; 8_000];
        Engine::new(SR).render_live(&studio.plan(), &events, &mut out);
        out.iter().map(|x| x.to_bits()).collect::<Vec<_>>()
    };
    let own = heard(&drums, 36);
    assert_eq!(own, heard(&alone, 60));
    assert!(own.iter().any(|x| *x != 0));
}

/// 上限の 64 枚を、同じ拍に全部弾いても、発音は上限まで。ドラムから別の音源へ替えれば、パッドは鳴らない。
#[test]
fn a_full_kit_stays_within_the_voices() {
    let notes: Vec<NoteSpec> = (0..64).map(|note| (note, 0.0, 1.0, 100)).collect();
    let mut studio = Studio::new(4.0, &notes);
    let asset = studio.add(sound_of(1, 6_000));
    let pads: Vec<Command> = (0..64).map(|note| pad(note, Some(asset), ANY)).collect();
    studio.run(&pads);
    studio.run(&[LAUNCH]);
    let mut engine = Engine::new(SR);
    render(&mut engine, &studio.plan(), 1_000);
    assert_eq!(engine.census().sounding, VOICES_PER_TRACK as u64);
    studio.set(ParamId::Instrument, Instrument::Sampler);
    assert!(silent(&play(&studio, 1_000)));
}
