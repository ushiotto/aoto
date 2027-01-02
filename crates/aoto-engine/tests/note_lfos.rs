//! ノートの頭から始まる LFO (`lfo-set-start note`) を、エンジンの外から聴いた決まり。
//!
//! 揺れの値そのものは `src/voices/sway/tests.rs` が式と比べ、確保をしないことは `realtime.rs` が見る。ここで見るのは音: ノートが、自分の
//! 頭だけで決まる音を出すこと。

#![cfg(test)]

use aoto_core::{
    AnalogFilter, Beats, Bpm, Command, Generation, Instrument, LfoRate, LfoShape, LfoStart,
    ParamId, SampleFrame, Session, Tempo, TempoChange, TempoMap,
};
use aoto_engine::plan::RenderPlan;
use aoto_engine::voices::VOICES_PER_TRACK;
use aoto_engine::Engine;
use proptest::prelude::*;

const SR: u32 = 48_000;
const FRAMES: usize = 6_000;
/// 120 BPM で 1 フレームちょうどになる拍 (1/64 拍は 375 フレーム)。
const GRID: f64 = 64.0;
const SLOT: usize = 375;
/// 横取りされた発音の消えるフレーム数 (1 ms)。
const FADE: f32 = 48.0;

/// 音源と、揺らせる値。
const FACES: [(Instrument, &[ParamId]); 3] = [
    (
        Instrument::Fm,
        &[ParamId::FmRatio, ParamId::FmFine, ParamId::FmIndex],
    ),
    (
        Instrument::Wavetable,
        &[ParamId::WtPosition, ParamId::WtWarp],
    ),
    (
        Instrument::Analog,
        &[ParamId::AnWidth, ParamId::AnCutoffHz, ParamId::AnResonance],
    ),
];

type Face = (Instrument, &'static [ParamId]);

/// (音程、始まりと長さ (1/64 拍))。
type Key = (u8, usize, usize);

#[derive(Debug, Clone)]
struct Own {
    shape: LfoShape,
    rate: LfoRate,
    phase: f32,
    start: LfoStart,
    depths: Vec<(ParamId, f32)>,
}

fn run(s: &mut Session, commands: &[Command]) {
    for command in commands {
        let done = s.dispatch(command);
        done.unwrap_or_else(|error| panic!("{command:?}: {error}"));
    }
}

fn plan(s: &Session) -> RenderPlan {
    RenderPlan::new(Generation::FIRST, s.project(), s.runtime(), SR)
}

/// LFO `lfos` のついた `instrument` が、`keys` を弾いている。
fn stage(instrument: Instrument, keys: &[Key], lfos: &[Own]) -> Session {
    let (track, scene) = (1.into(), 1.into());
    let mut s = Session::default();
    run(
        &mut s,
        &[
            Command::TempoSet { bpm: 120.0 },
            Command::SceneAdd { name: "a".into() },
            Command::TrackAdd { name: "1".into() },
            Command::ClipSet {
                track,
                scene,
                name: "c".into(),
            },
            Command::ClipSetLength {
                track,
                scene: 1.into(),
                beats: 16.0,
            },
            Command::tune(1, ParamId::Instrument, instrument),
        ],
    );
    if instrument == Instrument::Analog {
        run(
            &mut s,
            &[
                Command::tune(1, ParamId::AnFilter, AnalogFilter::Lp12),
                Command::tune(1, ParamId::AnWave1, aoto_core::AnalogWave::Pulse),
            ],
        );
    }
    for (pitch, start, length) in keys {
        run(
            &mut s,
            &[Command::NoteAdd {
                track,
                scene: 1.into(),
                pitch: *pitch,
                start: *start as f64 / GRID,
                length: *length as f64 / GRID,
                velocity: 90,
            }],
        );
    }
    sway(&mut s, lfos);
    run(
        &mut s,
        &[Command::ClipLaunch {
            track,
            scene: 1.into(),
        }],
    );
    s
}

fn sway(s: &mut Session, lfos: &[Own]) {
    let track = 1.into();
    for own in lfos {
        let (shape, rate) = (own.shape, own.rate);
        run(s, &[Command::LfoAdd { track, shape, rate }]);
        let lfo = s.project().tracks[0].lfos.len().into();
        let (start, phase) = (own.start, own.phase);
        run(
            s,
            &[
                Command::LfoSetStart { track, lfo, start },
                Command::LfoSetPhase { track, lfo, phase },
                // はじめの種は、プロジェクトの番号から決まる。比べる曲どうしで揃える。
                Command::LfoSetSeed {
                    track,
                    lfo,
                    seed: 7,
                },
            ],
        );
        for (param, depth) in &own.depths {
            let target = format!("device_param/1/{param}").parse().unwrap();
            let depth = *depth;
            run(
                s,
                &[Command::LfoSetDepth {
                    track,
                    lfo,
                    target,
                    depth,
                }],
            );
        }
    }
}

/// `cuts` で切り、`swaps` なら毎回中身の同じ計画に取り替えて書いた、左。
fn listen(
    engine: &mut Engine,
    s: &Session,
    frames: usize,
    (cuts, swaps): (&[usize], bool),
) -> Vec<f32> {
    let mut now = plan(s);
    let mut out = vec![0.0; frames * 2];
    let (mut from, mut cuts) = (0, cuts.iter().copied().cycle());
    while from < frames {
        let to = frames.min(from + cuts.next().unwrap_or(frames));
        if swaps {
            now = plan(s);
        }
        engine.render(&now, &mut out[from * 2..to * 2]);
        from = to;
    }
    out.iter().step_by(2).copied().collect()
}

fn alone(s: &Session, frames: usize) -> Vec<f32> {
    listen(&mut Engine::new(SR), s, frames, (&[512], false))
}

fn far(left: &[f32], right: &[f32]) -> f32 {
    assert_eq!(left.len(), right.len());
    let apart = left.iter().zip(right).map(|(l, r)| (l - r).abs());
    apart.fold(0.0, f32::max)
}

fn rate() -> impl Strategy<Value = LfoRate> {
    prop::sample::select(vec![
        LfoRate::Beats(0.0625),
        LfoRate::Beats(0.5),
        LfoRate::Hz(3.0),
        LfoRate::Hz(20.0),
    ])
}

fn shape() -> impl Strategy<Value = LfoShape> {
    use LfoShape::{SampleHold, SawDown, SawUp, Sine, Square, Triangle};
    prop::sample::select(vec![Sine, Triangle, SawUp, SawDown, Square, SampleHold])
}

fn own(params: &'static [ParamId]) -> impl Strategy<Value = Own> {
    let depths = prop::collection::btree_map(0..params.len(), -0.6..0.6f32, 1..=params.len());
    (shape(), rate(), 0.0..1.0f32, depths).prop_map(|(shape, rate, phase, depths)| Own {
        shape,
        rate,
        phase,
        start: LfoStart::Note,
        depths: depths
            .into_iter()
            .map(|(at, own)| (params[at], own))
            .collect(),
    })
}

fn owns() -> impl Strategy<Value = (Face, Vec<Own>)> {
    let face = prop::sample::select(FACES.to_vec());
    face.prop_flat_map(|face| (Just(face), prop::collection::vec(own(face.1), 1..3)))
}

proptest! {
    #![proptest_config(aoto_cases::usual(150))]

    /// 和音の音は、ノートを 1 つずつ鳴らした音の和: ほかのノートがいつ始まっても、揺れは変わらない。ブロックの切り方と、中身の同じ
    /// 計画への取り替えでは、1 ビットも変わらない。
    #[test]
    fn a_chord_is_the_sum_of_its_notes(
        (face, lfos) in owns(),
        keys in prop::collection::btree_map(40u8..80, (0usize..12, 1usize..12), 1..4),
        cuts in prop::collection::vec(1usize..700, 1..6),
    ) {
        let keys: Vec<Key> = keys.into_iter().map(|(pitch, (start, long))| (pitch, start, long)).collect();
        let chord = stage(face.0, &keys, &lfos);
        let whole = alone(&chord, FRAMES);
        let cut = listen(&mut Engine::new(SR), &chord, FRAMES, (&cuts, true));
        prop_assert!(whole.iter().zip(&cut).all(|(a, b)| a.to_bits() == b.to_bits()), "blocks");
        let mut sum = vec![0.0; FRAMES];
        for key in &keys {
            for (sum, own) in sum.iter_mut().zip(alone(&stage(face.0, &[*key], &lfos), FRAMES)) {
                *sum += own;
            }
        }
        prop_assert!(far(&whole, &sum) < 2e-6, "{}", far(&whole, &sum));
    }

    /// 遅く始まるノートは、頭から始まるノートを、そのままずらした音。
    #[test]
    fn a_later_note_is_the_same_note_later(
        (face, lfos) in owns(),
        (pitch, start, long) in (40u8..80, 1usize..12, 1usize..12),
    ) {
        let first = alone(&stage(face.0, &[(pitch, 0, long)], &lfos), FRAMES);
        let later = alone(&stage(face.0, &[(pitch, start, long)], &lfos), FRAMES + start * SLOT);
        prop_assert!(far(&first, &later[start * SLOT..]) < 1e-6);
    }

    /// 曲の途中から始めた音は、頭から鳴らしてきた音と同じ。比を動かす FM と、フィルターの記憶のあるアナログは、揺れのない
    /// ときから違うので (`voices.rs`)、音では比べない。
    #[test]
    fn entering_midway_is_having_played(
        (instrument, lfos) in prop_oneof![
            prop::collection::vec(own(&[ParamId::FmIndex]), 1..3).prop_map(|own| (Instrument::Fm, own)),
            prop::collection::vec(own(FACES[1].1), 1..3).prop_map(|own| (Instrument::Wavetable, own)),
        ],
        pitch in 40u8..80,
        start in 0usize..8,
        from in 1usize..5_000,
    ) {
        let s = stage(instrument, &[(pitch, start, 64)], &lfos);
        let apart = midway(from, || plan(&s));
        prop_assert!(apart < 1e-5, "{apart}");
    }

    /// 途中でテンポの変わった曲でも、頭から進んだ拍を引き継ぐ。変化のところの、1 フレームの中の端数だけは合わない。
    #[test]
    fn entering_after_a_change_of_tempo_keeps_the_beats_gone_by(
        (shape, depth) in (prop::sample::select(vec![LfoShape::Sine, LfoShape::Triangle]), 0.2..0.5f32),
        start in 0usize..4,
        from in 1_500usize..9_000,
        (at, bpm) in (0.0..0.2f64, prop_oneof![40.0..80.0f64, 180.0..300.0f64]),
    ) {
        let lfo = Own {
            shape,
            rate: LfoRate::Beats(0.5),
            phase: 0.0,
            start: LfoStart::Note,
            depths: vec![(ParamId::WtPosition, depth)],
        };
        let s = stage(Instrument::Wavetable, &[(45, start, 64)], &[lfo]);
        let at = Beats::from_f64(at + 1e-3).unwrap();
        let apart = midway(from, || {
            let change = TempoChange { at, bpm: Bpm::new(bpm).unwrap() };
            let map = TempoMap::new(Bpm::new(120.0).unwrap(), vec![change]).unwrap();
            let heard = (s.runtime(), &aoto_pcm::Samples::NONE);
            RenderPlan::with_tempo(Tempo::changing(map), Generation::FIRST, s.project(), heard, SR)
        });
        prop_assert!(apart < 1e-3, "{apart}");
    }
}

/// 頭から鳴らしてきた音の `from` フレームめからと、そこへ移って鳴らし始めた音の、いちばんの違い。起動を受け取ったかどうかは計画が持つので、
/// 計画はエンジンごとに作る。
fn midway(from: usize, plan: impl Fn() -> RenderPlan) -> f32 {
    let mut whole = vec![0.0; (from + 2_000) * 2];
    Engine::new(SR).render(&plan(), &mut whole);
    let mut late = vec![0.0; 2_000 * 2];
    let mut engine = Engine::new(SR);
    engine.locate(SampleFrame::new(from as u64));
    engine.render(&plan(), &mut late);
    far(&whole[from * 2..], &late)
}

/// 頭が曲の頭にあるノートは、トラックの LFO と同じ値を聞く (点のあいだの直線のぶんだけ違う)。八つの値のどれも、音に届いている。
#[test]
fn a_note_at_the_start_of_the_song_hears_what_a_track_lfo_gives() {
    for (instrument, params) in FACES {
        for param in params {
            let lfo = |start| Own {
                shape: LfoShape::Sine,
                rate: LfoRate::Hz(5.0),
                phase: 0.0,
                start,
                depths: vec![(*param, 0.3)],
            };
            let heard = |lfos: &[Own]| alone(&stage(instrument, &[(50, 0, 64)], lfos), 12_000);
            let (still, track) = (heard(&[]), heard(&[lfo(LfoStart::Track)]));
            let note = heard(&[lfo(LfoStart::Note)]);
            let (moved, apart) = (far(&still, &track), far(&note, &track));
            assert!(moved > 0.005, "{param}: {moved}");
            assert!(apart < 0.01 * moved, "{param}: {apart} of {moved}");
        }
    }
}

/// 2 度収める: トラックの LFO が上の端まで押し上げていても、ノートの LFO は、その端から下がる。足しすぎたぶんは、ノートの揺れを隠さない。
#[test]
fn the_sum_of_the_track_is_held_in_range_before_the_note_is_added() {
    let hold = |start, depth| Own {
        shape: LfoShape::Square,
        rate: LfoRate::Hz(0.01),
        phase: 0.0,
        start,
        depths: vec![(ParamId::WtPosition, depth)],
    };
    let heard = |position: f32, lfos: &[Own]| {
        let mut s = stage(Instrument::Wavetable, &[(50, 0, 64)], lfos);
        run(&mut s, &[Command::tune(1, ParamId::WtPosition, position)]);
        alone(&s, 4_000)
    };
    // 0.8 + 1 は 1 に収まり、そこから 0.5 下がる。1 度だけ収めると、0.8 + 1 - 0.5 で 1 のまま。
    let both = [hold(LfoStart::Track, 1.0), hold(LfoStart::Note, -0.5)];
    assert!(far(&heard(0.8, &both), &heard(0.5, &[])) < 1e-5);
    assert!(far(&heard(0.8, &both), &heard(1.0, &[])) > 0.01);
}

/// 鳴っている途中で LFO を足しても、消しても、テンポを変えても、音は飛ばない。離したあとの余韻でも。
#[test]
fn an_edit_makes_no_step_in_the_sound() {
    let lfo = Own {
        shape: LfoShape::Sine,
        rate: LfoRate::Beats(0.5),
        phase: 0.25,
        start: LfoStart::Note,
        depths: vec![(ParamId::FmIndex, 0.5)],
    };
    let bare = stage(Instrument::Fm, &[(33, 0, 16)], &[]);
    let swaying = stage(Instrument::Fm, &[(33, 0, 16)], std::slice::from_ref(&lfo));
    let mut faster = swaying.clone();
    run(&mut faster, &[Command::TempoSet { bpm: 170.0 }]);
    for (name, before, after) in [
        ("add", &bare, &swaying),
        ("remove", &swaying, &bare),
        ("tempo", &swaying, &faster),
    ] {
        for at in [1_000, 3_333, 6_100] {
            let mut engine = Engine::new(SR);
            listen(&mut engine, before, at, (&[256], false));
            let changed = listen(&mut engine, after, 2_000, (&[64], false));
            let kept = &alone(before, at + 2_000)[at..];
            // 変えたフレームは、変えなかったときと同じ。そこから、5 ms かけて離れていく。
            assert!(far(&changed[..1], &kept[..1]) < 1e-6, "{name} {at}");
            if at < 6_000 {
                assert!(far(&changed, kept) > 0.01, "{name} {at} is not heard");
            }
        }
    }
}

/// 横取りされて消えていく発音も、揺れたまま続く: 鳴っている音は、横取りのないときの音から、消えたぶんを引いて、新しい音を足したもの。
/// LFO を替えた直後の、つないでいる途中で横取りされても。
#[test]
fn a_stolen_note_goes_on_from_where_it_was() {
    let lfo = |depth| Own {
        shape: LfoShape::Sine,
        rate: LfoRate::Hz(11.0),
        phase: 0.0,
        start: LfoStart::Note,
        depths: vec![(ParamId::FmIndex, depth)],
    };
    let pitches = (40u8..).take(VOICES_PER_TRACK).enumerate();
    let full: Vec<Key> = pitches.map(|(own, pitch)| (pitch, own / 8, 64)).collect();
    let new = (90, 9, 64);
    let more = [&full[..], &[new]].concat();
    let (still, deep, shallow) = (vec![], vec![lfo(0.8)], vec![lfo(0.2)]);
    for (before, after) in [
        (&still, &still),
        (&deep, &deep),
        (&deep, &shallow),
        (&deep, &still),
    ] {
        let at = 9 * SLOT;
        let heard = |keys: &[Key]| {
            let mut engine = Engine::new(SR);
            let first = stage(Instrument::Fm, keys, before);
            listen(&mut engine, &first, at - 50, (&[512], false));
            let second = stage(Instrument::Fm, keys, after);
            listen(&mut engine, &second, 650, (&[512], false))[50..].to_vec()
        };
        let (kept, stolen) = (heard(&full), heard(&more));
        // いちばん古い発音が譲る。
        let (victim, new) = (heard(&full[..1]), heard(&[new]));
        for frame in 0..600 {
            let gone = (frame as f32 / FADE).min(1.0);
            let want = kept[frame] - victim[frame] * gone + new[frame];
            let apart = (stolen[frame] - want).abs();
            assert!(apart < 1e-5, "{frame}: {} {want}", stolen[frame]);
        }
        assert!(victim.iter().any(|own| own.abs() > 0.05));
    }
}
