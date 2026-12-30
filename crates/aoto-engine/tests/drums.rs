//! ドラムのパッド (`aoto_engine::voices` の `Source::Drums`) を、エンジンを通して確かめる。
//!
//! パッド 1 枚は、同じ設定のサンプラーがノート 60 で鳴らす音と、1 ビットも違わない。ノートと強さは、どのパッドかを選ぶだけ。

#![cfg(test)]

mod sampler_support;

use aoto_core::strategies::param_value;
use aoto_core::{
    BandSwitch, ClipRef, Command, DeviceKind, Generation, Instrument, MidiMessage, Pad, PadUse,
    ParamHome, ParamId, ParamValue, SampleFrame, SampleMode,
};
use aoto_engine::live::{LiveDeed, LiveEvent, LiveSource};
use aoto_engine::plan::{Planner, RenderPlan};
use aoto_engine::voices::{Census, VOICES_PER_TRACK};
use aoto_engine::Engine;
use aoto_pcm::{Pcm, SoundKey};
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
    #![proptest_config(aoto_cases::usual(96))]

    /// パッドの 1 打は、同じ設定のサンプラーがノート 60 で鳴らすのと同じ音。頭からでも、途中へ移ってからでも。続けて打つと、前の 1 打が
    /// 止まる ([`a_pad_without_a_group_cuts_its_own_earlier_hit`]) ところだけが、サンプラーと違う。
    #[test]
    fn a_pad_is_the_sampler_playing_note_60(
        values in values(),
        beat in beats().prop_map(|beats| beats[0]),
        note in 0u8..=127,
        to in 0u64..40_000,
        rate in prop::sample::select(vec![44_100u32, 48_000]),
    ) {
        let studio = |pitch: u8, drums: bool| {
            let (start, length, velocity) = beat;
            let mut studio = Studio::new(4.0, &[(pitch, start, length, velocity)]);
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
            // 移る前の余韻も「前の 1 打」なので、頭からと途中からは、別のエンジンで鳴らす。
            [0, to].map(|from| {
                let mut engine = Engine::new(rate);
                engine.locate(SampleFrame::new(from));
                let out = render(&mut engine, &studio.plan_at(rate), 40_000);
                (bits(&out), engine.census())
            })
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

/// 5 ms: 止められた音が消えきるまで。
const HUSH: usize = 240;

fn choke(pad: usize, group: u8) -> Command {
    turn(pad, ParamId::PadChoke, group)
}

/// 長く続く音のパッドの並び。
fn hats(notes: &[NoteSpec], pads: &[(u8, u8)]) -> Studio {
    let mut studio = Studio::new(4.0, notes);
    for (at, &(note, group)) in (1..).zip(pads) {
        let asset = studio.add(sound_of(at, 60_000));
        studio.run(&[pad(note, Some(asset), ANY)]);
        let at = studio.session.project().tracks[0]
            .pads
            .iter()
            .position(|own| own.note == note);
        studio.run(&[choke(at.expect("the pad") + 1, group)]);
    }
    studio.run(&[LAUNCH]);
    studio
}

/// `one` と `other` を足した音との、いちばん大きい違い。
fn gap(sum: &[[f32; 2]], one: &[[f32; 2]], other: &[[f32; 2]]) -> f32 {
    let parts = one
        .iter()
        .zip(other)
        .map(|(a, b)| [a[0] + b[0], a[1] + b[1]]);
    let gaps = sum
        .iter()
        .zip(parts)
        .map(|(s, p)| (s[0] - p[0]).abs().max((s[1] - p[1]).abs()));
    gaps.fold(0.0, f32::max)
}

/// 新しい音のフレームちょうどまで元のまま鳴り、そこから 5 ms で消える。新しい音は、ひとりで鳴るのと同じ。同じパッドの打ち直しも、前の音を止める。
/// 別の組と、組のないパッドは止めない。
#[test]
fn a_hit_chokes_its_group_at_its_own_frame() {
    let first = (46, 0.0, 0.25, 100);
    let second = |note| (note, 1.0 / 3.0, 0.25, 90);
    let at = BEAT / 3;
    let pads = [(42, 1), (46, 1), (49, 2), (51, 0)];
    let open = play(&hats(&[first], &pads), BEAT);
    for (note, chokes) in [(42, true), (46, true), (49, false), (51, false)] {
        let both = play(&hats(&[first, second(note)], &pads), BEAT);
        let alone = play(&hats(&[second(note)], &pads), BEAT);
        assert_eq!(bits(&both[..at]), bits(&open[..at]), "{note}");
        let rest = at + HUSH;
        if chokes {
            assert_eq!(bits(&both[rest..]), bits(&alone[rest..]));
            // 段差なく、下がっていくだけ: 残っている分は、元の音の大きさを超えない。
            let left = |n: usize| (both[n][0] - alone[n][0]).abs();
            assert!((left(at) - open[at][0].abs()).abs() < 0.03);
            assert!((at..rest).all(|n| left(n) <= 0.4));
            assert!(left(rest - 5) < 0.005, "{}", left(rest - 5));
        } else {
            assert!(gap(&both, &open, &alone) < 1e-6, "{note}");
        }
    }
}

/// もう離してあって、長いリリースの途中の音も、5 ms で消える。離しただけなら、鳴り続ける。
#[test]
fn a_long_release_is_cut_short_by_a_choke() {
    let pads = [(42, 1), (46, 1)];
    let slow = |notes: &[NoteSpec]| {
        let mut studio = hats(notes, &pads);
        studio.run(&[
            turn(2, ParamId::SmpMode, SampleMode::Gated),
            turn(2, ParamId::SmpReleaseMs, 2_000.0),
        ]);
        play(&studio, BEAT)
    };
    let (first, second) = ((46, 0.0, 0.1, 100), (42, 0.5, 0.25, 90));
    let (both, alone) = (slow(&[first, second]), slow(&[second]));
    let half = BEAT / 2;
    assert!(!silent(&slow(&[first])[half + HUSH..]));
    assert_eq!(bits(&both[half + HUSH..]), bits(&alone[half + HUSH..]));
}

/// 組がなくても、打ち直しは、同じパッドの前の音を止める。同じフレームなら最後の 1 つだけが鳴り、途中から鳴らしても同じ。
#[test]
fn a_pad_without_a_group_cuts_its_own_earlier_hit() {
    let pads = [(42, 0), (46, 0)];
    let (first, again, other) = ((46, 0.0, 2.0, 127), (46, 0.5, 2.0, 60), (42, 0.5, 2.0, 60));
    let half = BEAT / 2;
    let heard = |notes: &[NoteSpec]| play(&hats(notes, &pads), BEAT);
    let (both, alone) = (heard(&[first, again]), heard(&[again]));
    assert_eq!(bits(&both[..half]), bits(&heard(&[first])[..half]));
    assert_eq!(bits(&both[half + HUSH..]), bits(&alone[half + HUSH..]));
    assert!(gap(&heard(&[first, other]), &heard(&[first]), &heard(&[other])) < 1e-6);
    // 同じフレーム: 並び順で最後の強さ。
    let loud = (46, 0.5, 2.0, 127);
    assert_eq!(bits(&heard(&[loud, again])), bits(&alone));
    // 途中から: 止められたほうは鳴らない。
    let mut engine = Engine::new(SR);
    engine.locate(SampleFrame::new(BEAT as u64));
    render(
        &mut engine,
        &hats(&[first, again, other], &pads).plan(),
        100,
    );
    assert_eq!(engine.held().count(), 2);
}

/// 組のパッドをいちどに弾けば、並び順で最後の 1 枚だけが鳴る。組の外は、そのまま鳴る。前から鳴っていた音は止まる。
#[test]
fn of_the_pads_struck_together_the_last_one_sounds() {
    let pads = [(42, 1), (44, 1), (46, 1), (51, 0)];
    let ringing = (46, 0.0, 0.1, 100);
    let orders = [[42, 44, 51], [44, 42, 51], [44, 51, 42]];
    for order in orders {
        let last = *order.iter().rfind(|note| **note != 51).expect("a hat");
        let hits = order.map(|note| (note, 1.0, 0.5, 100));
        let studio = hats(&[ringing, hits[0], hits[1], hits[2]], &pads);
        let heard = play(&studio, BEAT * 2);
        let alone = |note| play(&hats(&[(note, 1.0, 0.5, 100)], &pads), BEAT * 2);
        let rest = BEAT + HUSH;
        assert!(
            gap(&heard[rest..], &alone(last)[rest..], &alone(51)[rest..]) < 1e-6,
            "{order:?}"
        );
    }
}

/// 鳴らないパッドは、何も止めない: ミュートしたもの、音のないもの、読む範囲が空のもの。
#[test]
fn a_pad_that_makes_no_sound_chokes_nothing() {
    let notes = [(46, 0.0, 0.25, 100), (42, 0.5, 0.25, 100)];
    let pads = [(42, 1), (46, 1)];
    let open = bits(&play(&hats(&notes[..1], &pads), BEAT));
    let track = 1.into();
    for silence in [
        turn(1, ParamId::PadMute, BandSwitch::Enabled),
        Command::PadSetSample {
            track,
            pad: 1.into(),
            asset: None,
        },
    ] {
        let mut studio = hats(&notes, &pads);
        assert_ne!(bits(&play(&studio, BEAT)), open);
        studio.run(&[silence]);
        assert_eq!(bits(&play(&studio, BEAT)), open);
    }
}

/// クリップの音と、弾いた音も止めあう。同じフレームなら、弾いたほうが残る。
#[test]
fn a_key_and_a_note_of_the_clip_choke_each_other() {
    let pads = [(42, 1), (46, 1)];
    let cut = |notes: &[NoteSpec], key: Option<(usize, u8)>, size: usize| {
        let mut studio = hats(notes, &pads);
        let (track, armed) = (1.into(), true);
        studio.run(&[Command::TrackSetArm { track, armed }]);
        let events = key.map(|(offset, key)| LiveEvent {
            offset,
            deed: LiveDeed::Message {
                source: LiveSource(1),
                message: MidiMessage::NoteOn {
                    channel: 0,
                    key,
                    velocity: 100,
                },
            },
        });
        let (plan, mut engine) = (studio.plan(), Engine::new(SR));
        let mut out = vec![0.0_f32; BEAT * 2];
        for (at, block) in out.chunks_mut(size * 2).enumerate() {
            let inside = events.iter().filter(|event| event.offset / size == at);
            let events: Vec<LiveEvent> = inside
                .map(|event| LiveEvent {
                    offset: event.offset % size,
                    ..*event
                })
                .collect();
            engine.render_live(&plan, &events, block);
        }
        out.as_chunks::<2>().0.to_vec()
    };
    let heard = |notes: &[NoteSpec], key: Option<(usize, u8)>| {
        let whole = cut(notes, key, BEAT);
        for size in [64, 701] {
            assert_eq!(bits(&cut(notes, key, size)), bits(&whole), "{size}");
        }
        whole
    };
    let half = BEAT / 2;
    let note = |pitch, start| [(pitch, start, 0.25, 100)];
    // クリップの開いた音を、弾いた閉じた音が止める。
    let both = heard(&note(46, 0.0), Some((half, 42)));
    let key = heard(&[], Some((half, 42)));
    assert_eq!(bits(&both[half + HUSH..]), bits(&key[half + HUSH..]));
    // 弾いた開いた音を、クリップの閉じた音が止める。弾いた音の区切りではなく、ノートのフレームちょうどで。
    let both = heard(&note(42, 0.5), Some((0, 46)));
    let (clip, key) = (heard(&note(42, 0.5), None), heard(&[], Some((0, 46))));
    assert_eq!(bits(&both[..half]), bits(&key[..half]));
    assert_eq!(bits(&both[half + HUSH..]), bits(&clip[half + HUSH..]));
    // 同じフレーム。
    let both = heard(&note(42, 0.5), Some((half, 46)));
    assert_eq!(bits(&both), bits(&heard(&[], Some((half, 46)))));
}

/// 同じフレームで弾かれて鳴らなかったノートは、勝ったほうが終わったあとの途中から鳴らしても、鳴らない。
#[test]
fn a_note_that_lost_its_hit_stays_silent_from_the_middle() {
    let held = |notes: &[NoteSpec]| {
        let mut engine = Engine::new(SR);
        engine.locate(SampleFrame::new(BEAT as u64));
        render(&mut engine, &hats(notes, &[(42, 1), (46, 1)]).plan(), 100);
        engine.held().count()
    };
    let (long, short) = ((46, 0.25, 2.0, 100), (42, 0.25, 0.1, 100));
    assert_eq!(held(&[long]), 1);
    assert_eq!(held(&[long, short]), 0);
    assert_eq!(held(&[short, long]), 1, "最後の 1 枚は鳴り続ける");
}

/// 組を替えると、同じ計画を作る側が続けて作る計画でも、途中から鳴らしたときに止められているノートが替わる。
#[test]
fn a_new_group_is_known_from_the_middle_of_a_clip() {
    let mut studio = hats(
        &[(46, 0.0, 2.0, 100), (42, 0.25, 0.1, 100)],
        &[(42, 1), (46, 0)],
    );
    let mut planner = Planner::new(SR);
    let mut held = |studio: &Studio| {
        let project = studio.session.project();
        let sounds = project
            .assets
            .iter()
            .map(|asset| SoundKey::from(&asset.source));
        let samples = studio.shelf.lend(sounds);
        let runtime = studio.session.runtime();
        let plan = planner.plan_with(Generation::FIRST, project, runtime, &samples);
        let mut engine = Engine::new(SR);
        engine.locate(SampleFrame::new(BEAT as u64));
        // エンジンは毎回べつなので、計画の写しを鳴らす。
        render(&mut engine, &plan.expect("a plan").clone(), 100);
        engine.held().count()
    };
    assert_eq!(held(&studio), 1);
    studio.run(&[choke(2, 1)]);
    assert_eq!(held(&studio), 0);
    studio.run(&[choke(2, 2)]);
    assert_eq!(held(&studio), 1);
}

/// ノートのデバイス `kind` を、音源の前に置く。
fn before(kind: DeviceKind, params: &[(ParamId, f32)]) -> Vec<Command> {
    let track = || 1.into();
    let mut commands = vec![Command::DeviceInsert {
        track: track(),
        position: 1,
        kind,
        chain: None,
    }];
    commands.extend(params.iter().map(|(param, value)| Command::DeviceSetParam {
        track: track(),
        device: 1.into(),
        param: *param,
        value: (*value).into(),
    }));
    commands
}

/// ノートのデバイスが作った音も止めあう。1 つのノートから組のパッドがいくつも鳴れば、最後の 1 枚。途中から鳴らしても同じ。
#[test]
fn the_tones_of_a_chord_choke_each_other() {
    let pads = [(42, 1), (46, 1)];
    let mut chord = hats(&[(42, 0.0, 2.0, 100)], &pads);
    chord.run(&before(DeviceKind::Chord, &[(ParamId::Chord1, 4.0)]));
    let alone = hats(&[(46, 0.0, 2.0, 100)], &pads);
    let from = |studio: &Studio, at: u64| {
        let mut engine = Engine::new(SR);
        engine.locate(SampleFrame::new(at));
        render(&mut engine, &studio.plan(), BEAT / 2)
    };
    for at in [0, 10_000] {
        let expected = from(&alone, at);
        assert!(!silent(&expected));
        assert_eq!(bits(&from(&chord, at)), bits(&expected), "{at}");
    }
}

/// パッドのノートと組、ノート (高さ、始まり、長さ)。
fn choking() -> impl Strategy<Value = (Vec<u8>, Vec<NoteSpec>)> {
    let step = |most: u8| (0..most).prop_map(|step| f64::from(step) / 8.0);
    let length = (1u8..24).prop_map(|step| f64::from(step) / 8.0);
    let note = (36u8..41, step(32), length, 1u8..=127);
    let notes = prop::collection::vec(note, 1..14);
    (prop::collection::vec(0u8..3, 5), notes)
}

proptest! {
    #![proptest_config(aoto_cases::usual(96))]

    /// 途中へ移ってから鳴らしても、頭から鳴らし続けたのと同じパッドが鳴る (止められたものは、鳴らない)。どちらも、ブロックの切り方によらない。
    #[test]
    fn a_choked_kit_sounds_the_same_from_the_middle_and_in_any_blocks(
        (groups, notes) in choking(),
        to in 0usize..90_000,
        sizes in prop::collection::vec(1usize..3_000, 1..8),
        device in 0u8..6,
    ) {
        let pads: Vec<(u8, u8)> = (36..).zip(groups).collect();
        let mut studio = hats(&notes, &pads);
        // 離したら消える: 途中から鳴らすのは、押さえているノートだけなので、ワンショットの残りは比べられない。
        for pad in 1..=pads.len() {
            studio.run(&[
                turn(pad, ParamId::SmpMode, SampleMode::Gated),
                turn(pad, ParamId::SmpReleaseMs, 5.0),
            ]);
        }
        match device {
            0 => studio.run(&before(DeviceKind::Chord, &[(ParamId::Chord1, 1.0), (ParamId::Chord2, 3.0)])),
            1 => studio.run(&before(DeviceKind::Arpeggiator, &[(ParamId::ArpOctaves, 1.0)])),
            _ => {}
        }
        let total = 96_000;
        let whole = play(&studio, total);
        // 1 つの計画は、1 つのエンジンにしか渡せない: エンジンごとに作る。
        let blocks = |engine: &mut Engine, frames: usize| {
            let plan = studio.plan();
            let (mut out, mut sizes) = (Vec::new(), sizes.iter().cycle());
            while out.len() < frames {
                let len = (*sizes.next().expect("a size")).min(frames - out.len());
                out.extend(render(engine, &plan, len));
            }
            out
        };
        prop_assert!(bits(&blocks(&mut Engine::new(SR), total)) == bits(&whole));
        if device < 2 {
            return Ok(());
        }
        let mut engine = Engine::new(SR);
        engine.locate(SampleFrame::new(to as u64));
        let later = blocks(&mut engine, total - to);
        // 消えていく途中の 5 ms は、途中からは鳴らさない。
        let from = (to + HUSH).min(total);
        for (own, was) in later[from - to..].iter().zip(&whole[from..]) {
            prop_assert!((own[0] - was[0]).abs() < 1e-5 && (own[1] - was[1]).abs() < 1e-5);
        }
    }
}
