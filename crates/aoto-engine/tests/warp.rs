//! ワープ (#46) を、エンジンを通して、数で確かめる。合格の基準は、音を調整する前に決めたもの (0.5〜2 倍の伸び縮みで):
//!
//! | 音 | 基準 |
//! | --- | --- |
//! | クリック | 拍とのずれ 1 フレームまで、手前の漏れ -60 dB まで |
//! | 正弦波 (220 Hz、1 kHz) | 高さ 1 セント、大きさ 0.1 dB まで、残り -60 dB まで |
//! | 和音 | 大きさ 0.3 dB まで、もとの高さから 12 Hz より離れた音 -24 dB まで |
//! | 雑音 | 50 ms ごとの大きさ 1 dB まで |
//! | 伸び縮みも移調もなし | ワープを切ったときと、1 ビットも違わない |

#![cfg(test)]

#[path = "warp/last_hit.rs"]
mod last_hit;
#[expect(dead_code, reason = "ここでは、サンプラーの音源は鳴らさない")]
mod sampler_support;
#[path = "warp/sections.rs"]
mod sections;

use std::f64::consts::TAU;

use aoto_core::{
    Beats, Bpm, ClipParam, ClipRef, Command, DeviceKind, Filter, LfoRate, LfoShape, ParamId,
    SongPosition, Tempo, TempoChange, TempoMap, WarpScale,
};
use aoto_engine::plan::RenderPlan;
use aoto_engine::Engine;
use aoto_pcm::{Pcm, SoundKey};
use proptest::prelude::*;
use sampler_support::*;

const TRACK: usize = 2;
/// 曲のテンポ。音のテンポを `RATIO × 120` と決めると、音は `RATIO` 倍に伸びる。
const SONG: f64 = 120.0;
/// 確かめる伸び縮み。
const RATIOS: [f64; 6] = [0.5, 0.75, 0.97, 1.04, 1.33, 2.0];
const RATE: f64 = SR as f64;

/// いちばん近い整数のフレーム。
fn whole(frames: f64) -> usize {
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "テストの中のフレーム数は、小さい正の数"
    )]
    let whole = frames.round() as usize;
    whole
}

fn at(scene: usize) -> ClipRef {
    ClipRef::from(scene)
}

fn launch(scene: usize) -> Command {
    Command::ClipLaunch {
        track: TRACK.into(),
        scene: at(scene),
    }
}

fn source_tempo(bpm: f64) -> Command {
    Command::ClipSetWarpTempo {
        track: TRACK.into(),
        scene: at(1),
        bpm,
    }
}

fn enable(enabled: bool) -> Command {
    Command::ClipSetWarp {
        track: TRACK.into(),
        scene: at(1),
        enabled,
    }
}

fn marker(frame: u64, beat: f64) -> Command {
    Command::WarpMarkerAdd {
        track: TRACK.into(),
        scene: at(1),
        frame,
        beat: Some(beat),
    }
}

fn shift(marker: usize, frame: u64, beat: f64) -> Command {
    Command::WarpMarkerMove {
        track: TRACK.into(),
        scene: at(1),
        marker,
        frame,
        beat,
    }
}

fn region(start: u64, end: u64) -> Command {
    Command::ClipSetRegion {
        track: TRACK.into(),
        scene: at(1),
        start,
        end,
    }
}

fn around(start: u64, end: u64) -> [Command; 2] {
    let (track, scene) = (TRACK.into(), at(1));
    [
        Command::ClipSetLoop {
            track,
            scene,
            start,
            end,
        },
        Command::ClipSetLoopEnabled {
            track,
            scene,
            enabled: true,
        },
    ]
}

fn sound_of(param: ClipParam, value: f32) -> Command {
    Command::ClipSetSound {
        track: TRACK.into(),
        scene: at(1),
        param,
        value,
    }
}

fn length(beats: f64) -> Command {
    Command::ClipSetLength {
        track: TRACK.into(),
        scene: at(1),
        beats,
    }
}

fn seek(beats: f64) -> Command {
    Command::TransportSeek {
        position: SongPosition::Beats(beats),
    }
}

fn tempo(bpm: f64) -> Command {
    Command::TempoSet { bpm }
}

/// `pcm` のクリップを、シーン 1 に置いたもの。
fn with_clip(pcm: Pcm, beats: f64) -> Studio {
    let mut studio = Studio::new(4.0, &[]);
    let asset = studio.add(pcm);
    studio.run(&[
        Command::AudioTrackAdd {
            name: "Loops".to_owned(),
        },
        Command::SceneAdd {
            name: "B".to_owned(),
        },
        Command::ClipSetAudio {
            track: TRACK.into(),
            scene: 1.into(),
            asset: asset.into(),
            name: None,
        },
        length(beats),
    ]);
    studio
}

fn render(engine: &mut Engine, plan: &RenderPlan, frames: usize) -> Vec<[f32; 2]> {
    let mut out = vec![0.0_f32; frames * 2];
    engine.render(&plan.clone(), &mut out);
    out.as_chunks::<2>().0.to_vec()
}

fn play(studio: &Studio, frames: usize) -> Vec<[f32; 2]> {
    render(&mut Engine::new(SR), &studio.plan(), frames)
}

fn left(out: &[[f32; 2]]) -> Vec<f64> {
    out.iter().map(|[left, _]| f64::from(*left)).collect()
}

fn mono(samples: Vec<f64>) -> Pcm {
    sound(SR, &[samples])
}

/// `samples` を、`ratio` 倍に伸ばして鳴らしたもの (終わりの手前まで)。
fn stretched(samples: &[f64], ratio: f64, more: &[Command]) -> Vec<f64> {
    let mut studio = with_clip(mono(samples.to_vec()), 1_000.0);
    studio.run(&[source_tempo(SONG * ratio)]);
    studio.run(more);
    studio.run(&[launch(1)]);
    left(&play(
        &studio,
        whole((samples.len() as f64 * ratio).floor()),
    ))
}

fn noise(seed: u64, frames: usize) -> Vec<f64> {
    let mut state = seed | 1;
    let mut next = || {
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (state >> 11) as f64 / (1_u64 << 52) as f64 - 1.0
    };
    (0..frames).map(|_| next()).collect()
}

fn tone(hz: f64, amp: f64, frames: usize) -> Vec<f64> {
    let wave = |n: usize| amp * (TAU * hz * n as f64 / RATE).sin();
    (0..frames).map(wave).collect()
}

fn decibels(power: f64) -> f64 {
    10.0 * power.max(1e-30).log10()
}

fn power(samples: &[f64]) -> f64 {
    samples.iter().map(|x| x * x).sum::<f64>() / samples.len() as f64
}

/// 1 フレームだけの大きな音と、短い余韻を、`gap` フレームごとに。
fn clicks(gap: usize, count: usize) -> Vec<f64> {
    let mut out = vec![0.0; gap * (count + 1)];
    let hiss = noise(3, 240);
    for hit in 1..=count {
        for (n, hiss) in hiss.iter().enumerate() {
            out[hit * gap + n] = 0.4 * hiss * (-(n as f64) / 40.0).exp();
        }
        out[hit * gap] = 0.9;
    }
    out
}

/// `out` の `at` のまわり `reach` フレームで、いちばん大きいフレーム。
fn loudest(out: &[f64], at: usize, reach: usize) -> usize {
    let window = at - reach..at + reach;
    window
        .max_by(|a, b| out[*a].abs().total_cmp(&out[*b].abs()))
        .expect("window")
}

/// クリックは、伸び縮みさせても、テンポの格子から 1 フレームも離れず、手前に漏れない。
#[test]
fn a_click_track_stays_on_the_grid() {
    let gap = 6_000;
    let samples = clicks(gap, 30);
    for ratio in RATIOS {
        let out = stretched(&samples, ratio, &[]);
        for hit in 1..29_usize {
            let at = whole(hit as f64 * gap as f64 * ratio);
            let found = loudest(&out, at, 1_200);
            assert!(found.abs_diff(at) <= 1, "{ratio}: {hit}: {at} {found}");
            let click = power(&out[at..at + 240]);
            let before = decibels(power(&out[at - 900..at - 2]) / click);
            assert!(before <= -60.0, "{ratio}: {hit}: 手前 {before:.1} dB");
        }
    }
}

/// `hz` のそれぞれの正弦波で当てはめた、振幅と、残りの割合 (dB)。
fn fit(samples: &[f64], hz: f64) -> (f64, f64) {
    let (mut cc, mut ss, mut cs, mut xc, mut xs) = (0.0, 0.0, 0.0, 0.0, 0.0);
    for (n, x) in samples.iter().enumerate() {
        let (s, c) = (TAU * hz * n as f64 / RATE).sin_cos();
        (cc, ss, cs) = (cc + c * c, ss + s * s, cs + c * s);
        (xc, xs) = (xc + x * c, xs + x * s);
    }
    let det = cc * ss - cs * cs;
    let (a, b) = ((xc * ss - xs * cs) / det, (xs * cc - xc * cs) / det);
    let whole = power(samples) * samples.len() as f64;
    let rest = whole - a * xc - b * xs;
    (a.hypot(b), decibels(rest.max(0.0) / whole))
}

#[test]
fn a_tone_keeps_its_pitch_its_level_and_its_purity() {
    for hz in [220.0, 1_000.0] {
        let samples = tone(hz, 0.5, 192_000);
        for ratio in RATIOS {
            let out = stretched(&samples, ratio, &[]);
            let middle = &out[12_000..12_000 + 48_000];
            let (amp, rest) = fit(middle, hz);
            let level = 20.0 * (amp / 0.5).log10();
            assert!(level.abs() <= 0.1, "{hz} {ratio}: {level:.3} dB");
            assert!(rest <= -60.0, "{hz} {ratio}: 残り {rest:.1} dB");
            for cents in [-1.0_f64, 1.0] {
                let (_, off) = fit(middle, hz * (cents / 1_200.0).exp2());
                assert!(off > rest, "{hz} {ratio}: 高さが {cents} セント違う");
            }
        }
    }
}

/// 高さを変えても、長さは変わらない。高さは、ちょうど変えただけ変わる。
#[test]
fn a_transposed_tone_changes_its_pitch_and_not_its_length() {
    let samples = tone(440.0, 0.5, 192_000);
    for (semitones, cents) in [(7.0, 0.0), (-12.0, 0.0), (12.0, 50.0), (0.0, -30.0)] {
        for ratio in [0.75, 1.0, 1.33] {
            let pitch = [
                sound_of(ClipParam::Transpose, semitones),
                sound_of(ClipParam::Fine, cents),
            ];
            let out = stretched(&samples, ratio, &pitch);
            let hz = 440.0 * (f64::from(semitones + cents / 100.0) / 12.0).exp2();
            let (amp, rest) = fit(&out[12_000..60_000], hz);
            assert!((20.0 * (amp / 0.5).log10()).abs() <= 0.1);
            assert!(rest <= -55.0, "{semitones} {cents} {ratio}: {rest:.1} dB");
            let end = &out[out.len() - 2_000..out.len() - 100];
            assert!(power(end) > 0.1, "終わりまで鳴る");
        }
    }
}

/// `partials` から 12 Hz より離れた音の割合 (dB) と、近い音の大きさ。
fn beside(samples: &[f64], partials: &[f64]) -> (f64, f64) {
    let size = 32_768;
    let start = samples.len() / 2 - size / 2;
    let window = |n: usize| {
        let t = TAU * n as f64 / size as f64;
        0.358_75 - 0.488_29 * t.cos() + 0.141_28 * (2.0 * t).cos() - 0.011_68 * (3.0 * t).cos()
    };
    let shaped: Vec<f64> = (0..size).map(|n| samples[start + n] * window(n)).collect();
    let whole = shaped.iter().map(|x| x * x).sum::<f64>() * size as f64 / 2.0;
    let near = (1..size / 2).filter(|bin| {
        let hz = *bin as f64 * RATE / size as f64;
        partials.iter().any(|partial| (partial - hz).abs() <= 12.0)
    });
    let near: f64 = near
        .map(|bin| {
            let (mut re, mut im) = (0.0, 0.0);
            for (n, x) in shaped.iter().enumerate() {
                let (s, c) = (TAU * ((bin * n) % size) as f64 / size as f64).sin_cos();
                (re, im) = (re + x * c, im + x * s);
            }
            re * re + im * im
        })
        .sum();
    (decibels((whole - near).max(0.0) / whole), near)
}

/// `notes` の和音。`shape` は、倍音の強さ (いちばん下から)。
fn chord(notes: &[f64], shape: &[f64]) -> (Vec<f64>, Vec<f64>) {
    let mut chord = vec![0.0; 192_000];
    let mut partials = Vec::new();
    for hz in notes {
        for (number, amp) in (1..).zip(shape) {
            let hz = hz * f64::from(number);
            let amp = 0.8 / notes.len() as f64 * amp;
            let part = tone(hz, amp, 192_000);
            chord.iter_mut().zip(part).for_each(|(sum, x)| *sum += x);
            partials.push(hz);
        }
    }
    (chord, partials)
}

/// 和音の濁り。220 Hz から上の正弦波の和音なら、まわりの音は -24 dB まで。低い和音と、倍音のあるパッドでは、約束するのは -20 dB まで
/// (音の選び方で -24 dB を超えるものがある。文書 docs/architecture.md の「ワープ」の表と同じ)。大きさは、どれも変わらない。
#[test]
fn a_chord_keeps_its_level_and_its_purity_falls_with_its_pitch() {
    let sine: &[f64] = &[1.0];
    let pad: &[f64] = &[0.6, 0.3, 0.2, 0.15, 0.12, 0.1];
    let high = [220.0, 277.18, 329.63, 440.0];
    let low = [130.81, 164.81, 196.0, 246.94];
    let deep = [65.41, 82.41, 98.0];
    for (name, notes, shape, most) in [
        ("high", &high[..], sine, -24.0),
        ("high pad", &high[..], pad, -20.0),
        ("low", &low[..], sine, -20.0),
        ("low pad", &low[..], pad, -20.0),
        ("deep", &deep[..], sine, -20.0),
    ] {
        let (samples, partials) = chord(notes, shape);
        let (_, original) = beside(&samples, &partials);
        for ratio in RATIOS {
            let (rest, heard) = beside(&stretched(&samples, ratio, &[]), &partials);
            let level = decibels(heard / original);
            println!("{name:9} {ratio}: level {level:.2} dB, beside {rest:.1} dB");
            assert!(level.abs() <= 0.5, "{name} {ratio}: {level:.2} dB");
            assert!(rest <= most, "{name} {ratio}: まわり {rest:.1} dB");
        }
    }
}

#[test]
fn noise_keeps_its_level_all_the_way() {
    let samples: Vec<f64> = noise(9, 192_000).iter().map(|x| x * 0.3).collect();
    let original = power(&samples);
    for ratio in RATIOS {
        let out = stretched(&samples, ratio, &[]);
        let parts = out[2_400..out.len() - 2_400].as_chunks::<2_400>().0.iter();
        let levels: Vec<f64> = parts.map(|it| decibels(power(it) / original)).collect();
        let (low, high) = levels.iter().fold((0.0_f64, 0.0_f64), |(low, high), x| {
            (low.min(*x), high.max(*x))
        });
        println!("noise {ratio}: {low:.2} .. {high:.2} dB");
        assert!(low >= -1.0 && high <= 1.0, "{ratio}: {low:.2} {high:.2}");
    }
}

/// 低い太鼓に、雑音の頭がついたもの。
fn drums(gap: usize, count: usize) -> Vec<f64> {
    let mut out = vec![0.0; gap * (count + 2)];
    let hiss = noise(5, gap);
    for hit in 0..count {
        for n in 0..gap * 2 {
            let t = n as f64 / RATE;
            let sweep = 50.0 * t + 5.0 * (1.0 - (-t / 0.025).exp());
            let body = 0.6 * (-t / 0.15).exp() * (TAU * sweep).cos();
            let snap = 0.15 * (-t / 0.02).exp() * hiss[n % gap];
            out[hit * gap + n] += body + snap;
        }
    }
    out
}

/// 太鼓のアタックは、もとの音と同じ波形で、1 度だけ鳴る。
#[test]
fn a_drum_keeps_its_attack_bit_for_bit() {
    let gap = 12_000;
    let samples = drums(gap, 14);
    for ratio in RATIOS {
        let out = stretched(&samples, ratio, &[]);
        for hit in 1..13 {
            let at = whole(hit as f64 * gap as f64 * ratio);
            for n in 0..1_000 {
                let (heard, own) = (out[at + n], samples[hit * gap + n]);
                assert!((heard - own).abs() < 1e-6, "{ratio}: {hit}: {n}");
            }
        }
    }
}

/// テンポが同じで、高さも変えていなければ、ワープは何もしない。ループの折り返しも、フェードも、終わりも。
#[test]
fn a_warp_at_the_tempo_of_the_song_changes_no_bit() {
    for looped in [false, true] {
        let mut studio = with_clip(sound(44_100, &[noise(1, 90_000), noise(2, 90_000)]), 6.0);
        studio.run(&[
            region(500, 80_000),
            sound_of(ClipParam::FadeInMs, 30.0),
            sound_of(ClipParam::FadeOutMs, 40.0),
            launch(1),
        ]);
        if looped {
            studio.run(&around(20_000, 60_000));
        }
        let plain = play(&studio, 400_000);
        studio.run(&[source_tempo(SONG)]);
        assert_eq!(play(&studio, 400_000), plain);
        studio.run(&[tempo(121.0)]);
        assert_ne!(play(&studio, 400_000), plain);
        studio.run(&[enable(false), tempo(SONG)]);
        assert_eq!(play(&studio, 400_000), plain);
    }
}

/// マーカーごとに違うテンポでも、マーカーのところの打音は、その拍に来る。
#[test]
fn every_marker_puts_its_hit_on_its_beat() {
    let samples = clicks(12_000, 16);
    let mut studio = with_clip(mono(samples), 32.0);
    let beats = [
        (24_000, 1.25),
        (48_000, 1.75),
        (96_000, 5.0),
        (168_000, 7.0),
    ];
    studio.run(&[source_tempo(120.0)]);
    for (frame, beat) in beats {
        studio.run(&[marker(frame, beat)]);
    }
    let last = studio.session.project().tracks[1].clips[0].as_ref();
    let last = last
        .and_then(|clip| clip.audio()?.warp.as_ref())
        .map(|it| it.markers.len());
    studio.run(&[shift(last.expect("warp"), 204_000, 9.0), launch(1)]);
    let out = left(&play(&studio, 24_000 * 9));
    for (frame, beat) in beats {
        let at = whole((beat * 24_000.0_f64).floor());
        assert!(loudest(&out, at, 1_000).abs_diff(at) <= 1, "{frame}");
    }
}

/// ループの 1 周は、拍で決まる: 何周しても、頭は拍に来て、つなぎめで跳ねない。
#[test]
fn a_loop_turns_in_time_for_ever() {
    // 2 拍 (もとは 100 BPM) の太鼓を、120 BPM で。
    let lap = 57_600;
    let mut studio = with_clip(mono(drums(lap / 4, 4)), 64.0);
    studio.run(&[source_tempo(100.0), region(0, lap as u64)]);
    studio.run(&around(0, lap as u64));
    studio.run(&[launch(1)]);
    let out = left(&play(&studio, 48_000 * 16));
    // 折り返しの前後 1 ms は、音量を動かす。
    for turn in 2..16 {
        for n in 300..11_000 {
            let (now, first) = (out[turn * 48_000 + n], out[48_000 + n]);
            assert!((now - first).abs() < 1e-6, "{turn}: {n}");
        }
    }
    let steepest = |samples: &[f64]| {
        let steps = samples.windows(2).map(|pair| (pair[1] - pair[0]).abs());
        steps.fold(0.0, f64::max)
    };
    // 頭の打音の段差は、もとの音のもの。
    let own = steepest(&drums(lap / 4, 4));
    assert!(steepest(&out) <= own * 1.02);
}

/// 正弦波のループは、重ねて折り返すので、跳ねない。
#[test]
fn a_crossfaded_loop_of_a_tone_has_no_step() {
    let mut studio = with_clip(mono(tone(200.0, 0.5, 96_000)), 64.0);
    studio.run(&[source_tempo(90.0), sound_of(ClipParam::LoopFadeMs, 20.0)]);
    studio.run(&around(24_100, 72_037));
    studio.run(&[launch(1)]);
    let out = left(&play(&studio, 480_000));
    let most = out.windows(2).map(|pair| (pair[1] - pair[0]).abs());
    let most = most.fold(0.0, f64::max);
    assert!(most <= 0.5 * TAU * 200.0 / RATE * 1.6, "{most}");
}

/// 曲の途中でテンポを変えると、高さはそのままで、あとの打音は、新しい格子に来る。
#[test]
fn hits_follow_a_change_of_tempo() {
    let gap = 24_000;
    let mut studio = with_clip(mono(clicks(gap, 20)), 32.0);
    studio.run(&[source_tempo(120.0), launch(1)]);
    let mut engine = Engine::new(SR);
    let mut out = render(&mut engine, &studio.plan(), 60_000);
    // 2.5 拍のところから 90 BPM (1 拍 32,000 フレーム)、4 拍から 150 BPM (19,200 フレーム)。
    studio.run(&[tempo(90.0)]);
    out.extend(render(&mut engine, &studio.plan(), 48_000));
    studio.run(&[tempo(150.0)]);
    out.extend(render(&mut engine, &studio.plan(), 19_200 * 6));
    let out = left(&out);
    let grid = [48_000, 76_000]
        .into_iter()
        .chain((1..6).map(|n| 108_000 + 19_200 * n));
    for at in grid {
        assert!(loudest(&out, at, 2_000).abs_diff(at) <= 1, "{at}");
    }
}

/// 途中でテンポの変わる曲の計画。`changes` は (拍, BPM)。
fn over(studio: &Studio, initial: f64, changes: &[(f64, f64)]) -> RenderPlan {
    let bpm = |value| Bpm::new(value).expect("a tempo");
    let changes = changes.iter().map(|(at, own)| TempoChange {
        at: Beats::from_f64(*at).expect("a beat"),
        bpm: bpm(*own),
    });
    let map = TempoMap::new(bpm(initial), changes.collect()).expect("in order");
    let tempo = Tempo::changing(map);
    RenderPlan::with_tempo(
        tempo,
        aoto_core::Generation::FIRST,
        studio.session.project(),
        (studio.session.runtime(), &studio.samples()),
        SR,
    )
}

/// 曲に書いたテンポの変化は、フレームの頭にあれば、そこで人がテンポを変えたのと、1 ビットも違わない。音のもとのテンポ (120 BPM) の
/// ところでは、もとの速さで読むので、鳴らし方も替わる: 混ぜて移るところまで同じ。
#[test]
fn a_change_in_the_song_sounds_like_a_person_making_it_there() {
    let gap = 24_000;
    let mut studio = with_clip(mono(clicks(gap, 20)), 32.0);
    studio.run(&[source_tempo(120.0), launch(1)]);
    let written = over(&studio, 120.0, &[(2.5, 90.0), (4.0, 150.0), (6.0, 120.0)]);
    let song = render(&mut Engine::new(SR), &written, 200_000);

    let mut engine = Engine::new(SR);
    let mut person = render(&mut engine, &studio.plan(), 60_000);
    for (bpm, frames) in [(90.0, 48_000), (150.0, 38_400), (120.0, 53_600)] {
        studio.run(&[tempo(bpm)]);
        person.extend(render(&mut engine, &studio.plan(), frames));
    }
    let differs = song.iter().zip(&person).position(|(a, b)| a != b);
    assert_eq!(differs, None);
}

/// フレームの途中の変化を何百も越えても、打音は曲の拍から離れない。取り替えても、切り方を変えても、同じ。
#[test]
fn hits_stay_on_the_beat_over_hundreds_of_changes_inside_a_frame() {
    let gap = 24_000;
    let mut studio = with_clip(mono(clicks(gap, 20)), 32.0);
    studio.run(&[source_tempo(120.0), launch(1)]);
    // 1 拍の 1/40 ごとに、遅くなったり速くなったり。
    let mut changes = Vec::new();
    let (mut time, mut beats) = (0.0, vec![0.0]);
    for step in 0..480_u32 {
        let bpm = if step % 2 == 0 { 71.3 } else { 263.7 };
        changes.push((f64::from(step) / 40.0, bpm));
        time += 60.0 / bpm / 40.0 * f64::from(SR);
        if step % 40 == 39 {
            beats.push(time);
        }
    }
    let plan = || over(&studio, changes[0].1, &changes[1..]);
    let frames = whole(time);
    let out = render(&mut Engine::new(SR), &plan(), frames);
    let heard = left(&out);
    for at in &beats[1..beats.len() - 1] {
        let at = whole(*at);
        assert!(loudest(&heard, at, 2_000).abs_diff(at) <= 1, "{at}");
    }
    let mut engine = Engine::new(SR);
    let mut cut = Vec::new();
    for length in [1, 77, 300, 512].into_iter().cycle() {
        let left = frames - cut.len();
        if left == 0 {
            break;
        }
        cut.extend(render(&mut engine, &plan(), length.min(left)));
    }
    let differs = out.iter().zip(&cut).position(|(a, b)| a != b);
    assert_eq!(differs, None);
}

/// 起動したクリップは、テンポの違うところへ折り返しても、自分の拍で続く。折り返しはいつもフレームの途中なので、ずれは溜まりうる。
#[test]
fn hits_stay_on_the_beat_through_turns_between_tempos() {
    let mut studio = with_clip(mono(clicks(24_000, 40)), 64.0);
    studio.run(&[
        source_tempo(120.0),
        Command::LoopSet {
            start: SongPosition::from(0.0),
            end: SongPosition::from(2.0),
        },
        Command::LoopSetEnabled { enabled: true },
        launch(1),
    ]);
    let plan = || over(&studio, 91.7, &[(1.0, 251.3)]);
    let long = |bpm: f64| 60.0 / bpm * f64::from(SR);
    let lap = long(91.7) + long(251.3);
    let out = render(&mut Engine::new(SR), &plan(), whole(lap * 15.0));
    let heard = left(&out);
    for turn in 0..14_u32 {
        let began = lap * f64::from(turn);
        for at in [began + long(91.7), began + lap] {
            let at = whole(at);
            assert!(loudest(&heard, at, 2_000).abs_diff(at) <= 1, "{turn}: {at}");
        }
    }
    let mut engine = Engine::new(SR);
    let mut cut = Vec::new();
    while cut.len() < out.len() {
        cut.extend(render(&mut engine, &plan(), 333.min(out.len() - cut.len())));
    }
    let differs = out.iter().zip(&cut).position(|(a, b)| a != b);
    assert_eq!(differs, None);
}

/// 変化を越えた次のフレームに、ちょうど同じ計画が届いても、ずれの直し方は変わらない: 1 フレームごとに取り替えて確かめる。
#[test]
fn a_plan_for_every_frame_changes_nothing_around_a_change_inside_a_frame() {
    let mut studio = with_clip(mono(tone(220.0, 0.5, 200_000)), 32.0);
    studio.run(&[source_tempo(120.0), launch(1)]);
    // 1 拍は 91.7 BPM で 31,406.8 フレーム: 変化は、どれもフレームの途中。
    let plan = || over(&studio, 91.7, &[(0.05, 263.3), (0.1, 71.9), (0.15, 20.3)]);
    let whole = render(&mut Engine::new(SR), &plan(), 6_000);
    let mut engine = Engine::new(SR);
    let each: Vec<_> = (0..6_000)
        .flat_map(|_| render(&mut engine, &plan(), 1))
        .collect();
    let differs = whole.iter().zip(&each).position(|(a, b)| a != b);
    assert_eq!(differs, None);
}

/// ループの中でテンポが変わらなければ、変化がほかのところにあっても、ずっと変わらない曲と 1 ビットも違わない。
#[test]
fn a_loop_inside_one_tempo_sounds_as_if_the_song_never_changed() {
    let mut studio = with_clip(mono(tone(220.0, 0.5, 400_000)), 64.0);
    studio.run(&[
        source_tempo(120.0),
        tempo(91.7),
        Command::LoopSet {
            start: SongPosition::from(0.0),
            end: SongPosition::from(1.0),
        },
        Command::LoopSetEnabled { enabled: true },
        launch(1),
    ]);
    let never = play(&studio, 200_000);
    let later = over(&studio, 91.7, &[(40.0, 200.0)]);
    let later = render(&mut Engine::new(SR), &later, 200_000);
    let differs = never.iter().zip(&later).position(|(a, b)| a != b);
    assert_eq!(differs, None);
}

/// 同じテンポから離れて、戻っても、位置は曲についていく。
#[test]
fn leaving_and_returning_to_the_own_tempo_stays_in_time() {
    let mut studio = with_clip(mono(clicks(24_000, 20)), 32.0);
    studio.run(&[source_tempo(120.0), launch(1)]);
    let mut engine = Engine::new(SR);
    let _ = render(&mut engine, &studio.plan(), 36_000);
    // 1.5 拍 → 60 BPM で 1 拍ぶん → 戻る (2.5 拍から)。
    studio.run(&[tempo(60.0)]);
    let slow = left(&render(&mut engine, &studio.plan(), 48_000));
    assert!(loudest(&slow, 24_000, 2_000).abs_diff(24_000) <= 1);
    studio.run(&[tempo(120.0)]);
    let back = left(&render(&mut engine, &studio.plan(), 48_000));
    for at in [12_000, 36_000] {
        assert!(loudest(&back, at, 2_000).abs_diff(at) <= 1, "{at}");
    }
}

/// マーカーを動かす・ワープを入れるのは、鳴っている音にもすぐ効き、曲の拍に合う。
#[test]
fn an_edit_of_the_map_is_heard_at_once_and_in_time() {
    let mut studio = with_clip(mono(clicks(24_000, 12)), 32.0);
    studio.run(&[launch(1)]);
    let mut engine = Engine::new(SR);
    let _ = render(&mut engine, &studio.plan(), 36_000);
    // 音は 60 BPM だと決めると、1.5 拍め (0.75 秒) に鳴るのは、音の 1.5 秒のところ。
    studio.run(&[source_tempo(60.0)]);
    let out = left(&render(&mut engine, &studio.plan(), 48_000));
    for at in [0, 12_000, 24_000, 36_000] {
        let found = if at == 0 {
            continue;
        } else {
            loudest(&out, at, 2_000)
        };
        assert!(found.abs_diff(at) <= 1, "{at} {found}");
    }
    studio.run(&[enable(false)]);
    let out = left(&render(&mut engine, &studio.plan(), 24_000));
    assert!(
        out.iter().any(|x| x.abs() > 0.5),
        "切っても、ファイルの同じところから続く"
    );
}

/// 途中から鳴らした音と、頭から鳴らし続けた音の、いちばん大きい違い。
fn difference(a: &[f64], b: &[f64]) -> f64 {
    let pairs = a.iter().zip(b);
    pairs.map(|(a, b)| (a - b).abs()).fold(0.0, f64::max)
}

/// 頭出しをした音は、手前 150 ms までに打音があれば、鳴らし続けたのとまったく同じ (立ち上げる 1 ms のあと)。どこへ頭出ししても、
/// どの伸び縮みでも。
#[test]
fn a_seek_into_a_beat_equals_playing_through() {
    for ratio in [0.5, 0.8, 1.3, 2.0] {
        let mut studio = with_clip(mono(drums(3_000, 60)), 64.0);
        studio.run(&[source_tempo(SONG * ratio)]);
        studio.run(&around(12_000, 156_000));
        studio.run(&[launch(1)]);
        let through = left(&play(&studio, 24_000 * 30));
        for beat in [0.37, 1.0, 2.013, 3.499, 5.5, 9.77, 17.3, 23.01] {
            let mut engine = Engine::new(SR);
            let _ = render(&mut engine, &studio.plan(), 1_000);
            studio.run(&[seek(beat)]);
            let out = left(&render(&mut engine, &studio.plan(), 40_000));
            let from = whole(beat * 24_000.0);
            let off = difference(&out[300..], &through[from + 300..from + 40_000]);
            let first = (300..40_000).find(|n| (out[*n] - through[from + n]).abs() > 1e-6);
            assert!(off < 1e-6, "{ratio}: {beat}: {off} {first:?}");
        }
    }
}

/// 手前の打音から 225 ms (高く移調すると 90 ms) の境目まで、くり返しのない音 (1 発ごとに違う雑音) でも、まったく同じ。
#[test]
fn a_seek_equals_playing_through_up_to_the_border_for_sounds_that_never_repeat() {
    // 伸ばして 11,000 フレーム (229 ms) おき。
    let (gap, around) = (8_000, 11_000);
    let mut samples = noise(11, gap * 30);
    for (n, x) in samples.iter_mut().enumerate() {
        *x *= 0.05 + 0.75 * (-((n % gap) as f64) / 400.0).exp();
    }
    for semitones in [-12.0, 0.0, 7.0, 12.0] {
        let mut studio = with_clip(mono(samples.clone()), 64.0);
        studio.run(&[
            source_tempo(SONG * around as f64 / gap as f64),
            sound_of(ClipParam::Transpose, semitones),
            launch(1),
        ]);
        let through = left(&play(&studio, around * 29));
        for (hit, after) in [(3, 100), (4, 2_000), (7, 4_321), (11, 8_000), (17, 10_600)] {
            // 高く読むと、つなぎが細かくなるので、たどれるのは短くなる。
            if semitones > 0.0 && after > 4_400 {
                continue;
            }
            let from = hit * around + after;
            let mut engine = Engine::new(SR);
            let _ = render(&mut engine, &studio.plan(), 1_000);
            studio.run(&[seek(from as f64 / 24_000.0)]);
            let out = left(&render(&mut engine, &studio.plan(), 30_000));
            let through = &through[from + 300..from + 30_000];
            let off = difference(&out[300..], through);
            assert!(off < 1e-6, "{semitones}: {hit} + {after}: {off}");
        }
    }
}

/// 頭のない音への頭出しは、次の打音までは近似: 大きさは同じで、読む場所は 30 ms までの違い。打音から先は、まったく同じ。
#[test]
fn a_seek_into_a_long_tone_meets_playing_through_at_the_next_hit() {
    let mut samples = tone(150.0, 0.3, 240_000);
    for (n, x) in noise(4, 2_000).iter().enumerate() {
        samples[120_000 + n] += 0.6 * x * (-(n as f64) / 300.0).exp();
    }
    let ratio = 1.3;
    let mut studio = with_clip(mono(samples), 64.0);
    studio.run(&[source_tempo(SONG * ratio), launch(1)]);
    let through = left(&play(&studio, 300_000));
    let mut engine = Engine::new(SR);
    let _ = render(&mut engine, &studio.plan(), 1_000);
    studio.run(&[seek(4.0)]);
    let out = left(&render(&mut engine, &studio.plan(), 200_000));
    let hit = 156_000 - 96_000;
    let level = decibels(power(&out[2_400..50_000]) / power(&through[98_400..146_000]));
    assert!(level.abs() < 0.1, "{level}");
    let off = difference(&out[hit..], &through[96_000 + hit..296_000]);
    assert!(off < 1e-6, "{off}");
}

/// 選んだフェードは、鳴る時間で数える: 伸ばしても、同じミリ秒。終わりは、拍で決まる。
#[test]
fn fades_are_as_long_as_they_say_and_the_end_is_on_its_beat() {
    let mut studio = with_clip(mono(vec![0.5; 48_000]), 8.0);
    studio.run(&[
        source_tempo(SONG * 1.5),
        sound_of(ClipParam::FadeInMs, 100.0),
        sound_of(ClipParam::FadeOutMs, 200.0),
        launch(1),
    ]);
    let out = left(&play(&studio, 90_000));
    for n in [480, 1_200, 2_400, 4_799] {
        assert!(
            (out[n] - 0.5 * n as f64 / 4_800.0).abs() < 1e-3,
            "{n}: {}",
            out[n]
        );
    }
    assert!((out[30_000] - 0.5).abs() < 1e-3);
    for n in [1, 100, 4_800, 9_599] {
        assert!(
            (out[72_000 - n] - 0.5 * n as f64 / 9_600.0).abs() < 1e-3,
            "{n}"
        );
    }
    assert!(out[72_000..].iter().all(|x| *x == 0.0));
}

/// 消え始めてからテンポが変わっても、大きさは跳ねず、新しい終わりの拍でちょうど消える。
#[test]
fn a_fade_out_goes_on_through_a_change_of_tempo() {
    for bpm in [70.0, 200.0] {
        let mut studio = with_clip(mono(vec![0.5; 48_000]), 8.0);
        let fade = sound_of(ClipParam::FadeOutMs, 400.0);
        studio.run(&[source_tempo(SONG * 1.5), fade, launch(1)]);
        let mut engine = Engine::new(SR);
        let mut out = render(&mut engine, &studio.plan(), 60_000);
        studio.run(&[tempo(bpm)]);
        out.extend(render(&mut engine, &studio.plan(), 40_000));
        let out = left(&out);
        let most = out
            .windows(2)
            .map(|it| (it[1] - it[0]).abs())
            .fold(0.0, f64::max);
        assert!(most < 1e-3, "{bpm}: {most}");
        let end = 60_000 + whole(12_000.0 * SONG / bpm);
        assert!(
            out[end - 20] > 0.0 && out[end + 1..].iter().all(|x| *x == 0.0),
            "{bpm}"
        );
    }
}

/// 波形 1 周のような短いループは、伸び縮みさせない: 折り返す間隔は、音の高さ。
#[test]
fn a_loop_of_one_cycle_keeps_its_pitch() {
    let mut studio = with_clip(mono(tone(480.0, 0.5, 4_800)), 8.0);
    studio.run(&[sound_of(ClipParam::LoopFadeMs, 0.0), launch(1)]);
    studio.run(&around(1_000, 1_100));
    let plain = play(&studio, 96_000);
    studio.run(&[source_tempo(77.0)]);
    assert_eq!(play(&studio, 96_000), plain);
}

/// 伸び縮みの端 (音のテンポ 20〜999 BPM) と、高さの端 (移調と微調整を両方) を、いっぺんに: 音は有限で、もとの音より大きく跳ねず、
/// 途中で途切れず、終わりは拍のとおり。ブロックの切り方でも変わらない。
#[test]
fn the_extremes_stay_bounded_and_end_on_their_beat() {
    let samples = drums(6_000, 7);
    let most = samples.iter().fold(0.0_f64, |most, x| most.max(x.abs()));
    for bpm in [20.0, 999.0] {
        for side in [-1.0, 1.0] {
            let mut studio = with_clip(mono(samples.clone()), 1_000.0);
            studio.run(&[
                source_tempo(bpm),
                sound_of(ClipParam::Transpose, 48.0 * side),
                sound_of(ClipParam::Fine, 100.0 * side),
                launch(1),
            ]);
            let end = whole(samples.len() as f64 * bpm / SONG);
            let out = left(&play(&studio, end + 5_000));
            let case = format!("{bpm} BPM, {side}");
            assert!(out.iter().all(|x| x.abs() <= most * 1.5), "{case}");
            assert!(out[end + 1..].iter().all(|x| *x == 0.0), "{case}");
            let quarter = end / 4;
            for part in out[..end].chunks_exact(quarter) {
                assert!(part.iter().any(|x| x.abs() > most * 0.02), "{case}");
            }
            let mut engine = Engine::new(SR);
            let mut cut = Vec::new();
            while cut.len() < end + 5_000 {
                let run = (cut.len() % 611 + 1).min(end + 5_000 - cut.len());
                cut.extend(left(&render(&mut engine, &studio.plan(), run)));
            }
            assert!(cut == out, "{case}");
        }
    }
}

/// 頭がいくら詰まっていても (検出の上限の 50 ms ごと)、6 分の 1 に縮めて頭が 8 ms ごとに来ても、鳴らせる頭は拍の上に来て、
/// 音は大きくなりすぎない。
#[test]
fn a_sound_full_of_onsets_stays_on_the_grid() {
    let (gap, count) = (2_500, 400);
    let samples = clicks(gap, count);
    let out = stretched(&samples, 1.0 / 6.0, &[]);
    assert!(out.iter().all(|x| x.abs() < 1.4));
    let place = |hit: usize| whole(hit as f64 * gap as f64 / 6.0);
    let on_time = |hit: &usize| out[place(*hit)].abs() > 0.85;
    let heard = (1..count - 1).filter(on_time).count();
    assert!(heard > count * 9 / 10, "{heard}");
}

/// 止めれば 5 ms で消え、途中で跳ねない。別のクリップが引き継げば、その音は、1 ms のあと、はじめから鳴らしたものと同じ。
#[test]
fn stopping_and_taking_over_a_warped_clip_leave_no_click() {
    let mut studio = with_clip(mono(tone(100.0, 0.5, 192_000)), 64.0);
    let hit = studio.add(mono(drums(6_000, 8)));
    let (track, scene) = (TRACK.into(), at(2));
    studio.run(&[
        Command::LaunchSetQuantize {
            quantize: aoto_core::LaunchQuantize::None,
        },
        Command::ClipSetAudio {
            track,
            scene: 2.into(),
            asset: hit.into(),
            name: None,
        },
        Command::ClipSetWarpTempo {
            track,
            scene,
            bpm: 90.0,
        },
        source_tempo(SONG * 1.4),
        launch(1),
    ]);
    let (mut stopped, mut taken) = (Engine::new(SR), Engine::new(SR));
    for engine in [&mut stopped, &mut taken] {
        let _ = render(engine, &studio.plan(), 31_000);
    }

    studio.run(&[Command::TrackStop { track }]);
    let out = left(&render(&mut stopped, &studio.plan(), 2_000));
    let steepest = |out: &[f64]| {
        let steps = out.windows(2).map(|it| (it[1] - it[0]).abs());
        steps.fold(0.0, f64::max)
    };
    assert!(steepest(&out) < 0.012, "{}", steepest(&out));
    assert!(out[300..].iter().all(|x| *x == 0.0));

    studio.run(&[launch(2)]);
    let out = left(&render(&mut taken, &studio.plan(), 40_000));
    let alone = left(&render(&mut Engine::new(SR), &studio.plan(), 40_000));
    assert!(power(&alone) > 1e-4);
    let off = difference(&out[100..], &alone[100..]);
    assert!(off < 1e-6, "{off}");
}

/// クリップのエンベロープは、曲の拍で進む: 伸び縮みは、値の動きを変えない。
#[test]
fn clip_envelopes_move_in_beats_of_the_song() {
    let mut studio = with_clip(mono(vec![0.5; 96_000]), 4.0);
    studio.run(&[source_tempo(SONG * 1.5)]);
    studio.run(&[Command::EnvelopeSet {
        track: TRACK.into(),
        scene: at(1).into(),
        target: "track_mix/volume_db".parse().expect("target"),
        points: ["0:0:hold", "2:-12:hold"]
            .map(|point| point.parse().expect("point"))
            .to_vec(),
    }]);
    studio.run(&[launch(1)]);
    let out = left(&play(&studio, 90_000));
    let soft = 0.5 * 10.0_f64.powf(-12.0 / 20.0);
    assert!((out[40_000] - 0.5).abs() < 1e-3, "{}", out[40_000]);
    assert!((out[70_000] - soft).abs() < 1e-3, "{}", out[70_000]);
}

/// トラックの LFO は、伸ばしたクリップの時計ではなく、曲の位置で回る: 頭出しをしても、テンポを変えても。クリップは 3 拍で折り返し、
/// LFO は 8 拍で 1 周するので、クリップの位置で回れば、違う値になる。
#[test]
fn an_lfo_on_the_filter_of_a_warped_clip_follows_the_song() {
    const CUTOFF: f64 = 1_000.0;
    let scene = |cutoff: f64, sways: bool| {
        let mut studio = with_clip(mono(tone(2_000.0, 0.5, 480_000)), 3.0);
        #[expect(clippy::cast_possible_truncation, reason = "数百から数千 Hz")]
        let cutoff = cutoff as f32;
        studio.run(&[
            source_tempo(SONG * 1.33),
            Command::DeviceInsert {
                track: TRACK.into(),
                position: 1,
                kind: DeviceKind::Filter,
                chain: None,
            },
            Command::DeviceSetParam {
                track: TRACK.into(),
                device: 1.into(),
                param: ParamId::Filter,
                value: Filter::Lowpass.into(),
            },
            Command::DeviceSetParam {
                track: TRACK.into(),
                device: 1.into(),
                param: ParamId::CutoffHz,
                value: cutoff.into(),
            },
        ]);
        if sways {
            studio.run(&[
                Command::LfoAdd {
                    track: TRACK.into(),
                    shape: LfoShape::Sine,
                    rate: LfoRate::Beats(8.0),
                },
                Command::LfoSetDepth {
                    track: TRACK.into(),
                    lfo: 1.into(),
                    target: "device_param/1/cutoff_hz".parse().expect("target"),
                    depth: 0.15,
                },
            ]);
        }
        studio.run(&[launch(1)]);
        let mut engine = Engine::new(SR);
        let mut out = render(&mut engine, &studio.plan(), 36_000);
        studio.run(&[seek(5.0)]);
        out.extend(render(&mut engine, &studio.plan(), 30_000));
        studio.run(&[tempo(90.0)]);
        out.extend(render(&mut engine, &studio.plan(), 40_000));
        left(&out)
    };
    let swayed = scene(CUTOFF, true);
    let song = [
        (12_000, 0.5),
        (30_000, 1.25),
        (50_000, 5.0 + 14.0 / 24.0),
        (64_000, 5.0 + 28.0 / 24.0),
        (80_000, 6.25 + 14.0 / 32.0),
        (100_000, 6.25 + 34.0 / 32.0),
    ];
    for (at, beat) in song {
        // 目盛りは 20 Hz から 20 kHz の対数。
        let place = 0.15 * (TAU * beat / 8.0).sin();
        let still = scene(CUTOFF * 1_000.0_f64.powf(place), false);
        let around = at - 240..at + 240;
        let off = decibels(power(&swayed[around.clone()])) - decibels(power(&still[around]));
        assert!(off.abs() < 0.15, "beat {beat}: {off} dB");
    }
}

/// 1 度だけの計画も、書き出しも、ワープの写しを残さない。
#[test]
fn one_off_plans_and_exports_let_go_of_the_map() {
    let mut studio = with_clip(mono(drums(12_000, 8)), 16.0);
    studio.run(&[source_tempo(90.0), launch(1)]);
    let clip = studio.session.project().tracks[1].clips[0].clone();
    let audio = clip.as_ref().and_then(|clip| clip.audio());
    let markers = audio.and_then(|it| it.warp.clone()).expect("warp").markers;
    let before = markers.holders();
    for _ in 0..100 {
        let plan = studio.plan();
        let mut engine = Engine::new(SR);
        let _ = render(&mut engine, &plan, 200);
        drop(engine);
    }
    assert_eq!(markers.holders(), before, "計画");
    let sounds = &studio.session.project().assets;
    let sounds = sounds.iter().map(|asset| SoundKey::from(&asset.source));
    let lent = studio.shelf.lend(sounds);
    let export = aoto_engine::Export {
        samples: &lent,
        ..aoto_engine::Export::PLAIN
    };
    let (project, runtime) = (studio.session.project(), studio.session.runtime());
    let mut loud = false;
    let write = |block: &[f32]| {
        loud |= block.iter().any(|x| x.abs() > 0.1);
        Ok::<_, std::convert::Infallible>(())
    };
    let done = aoto_engine::render_blocks(project, runtime, SR, 20_000, export, write);
    assert!(done.is_ok() && loud);
    assert_eq!(markers.holders(), before, "書き出し");
}

/// 移調しても、ループの外の音は、1 フレームも鳴らない。
#[test]
fn a_transposed_loop_never_reads_past_its_end() {
    let mut samples = vec![0.7; 12_000];
    samples[..3_000].fill(0.0);
    for semitones in [0.0, 12.0, 48.0] {
        let mut studio = with_clip(mono(samples.clone()), 64.0);
        studio.run(&[
            source_tempo(180.0),
            sound_of(ClipParam::Transpose, semitones),
        ]);
        studio.run(&around(0, 3_000));
        studio.run(&[launch(1)]);
        let out = left(&play(&studio, 48_000));
        let most = out.iter().fold(0.0_f64, |most, x| most.max(x.abs()));
        assert!(most < 1e-9, "{semitones}: {most}");
    }
}

/// 高くして読んでも、打音は、拍の上で 1 度だけ。
#[test]
fn a_transposed_hit_never_sounds_before_its_beat() {
    let mut samples = vec![0.0; 48_000];
    (1..16).for_each(|hit| samples[hit * 3_000] = 0.8);
    let up = sound_of(ClipParam::Transpose, 12.0);
    let out = stretched(&samples, 1.5, &[up]);
    let heard: Vec<usize> = (0..out.len()).filter(|n| out[*n].abs() > 0.3).collect();
    let expected: Vec<usize> = (1..16).map(|hit| hit * 4_500).collect();
    assert_eq!(heard, expected);
}

/// 打音へ移っている途中でテンポが変わっても、打音は、新しいテンポの拍の上。
#[test]
fn a_hit_keeps_its_beat_when_the_tempo_changes_just_before_it() {
    let mut samples = vec![0.0; 24_000];
    samples[6_000] = 0.8;
    let beat = 6_000.0 * 159.6 / 60.0 / RATE;
    for (left_over, bpm) in [(24, 60.0), (47, 20.0), (40, 119.0), (30, 999.0), (1, 60.0)] {
        let mut studio = with_clip(mono(samples.clone()), 64.0);
        studio.run(&[source_tempo(159.6), launch(1)]);
        let mut engine = Engine::new(SR);
        let planned = whole(beat * 24_000.0);
        let before = planned - left_over;
        let mut out = render(&mut engine, &studio.plan(), before);
        studio.run(&[tempo(bpm)]);
        out.extend(render(&mut engine, &studio.plan(), 4_000));
        let out = left(&out);
        let rest = beat - before as f64 / 24_000.0;
        let expected = before as f64 + rest * 60.0 / bpm * RATE;
        let heard: Vec<usize> = (0..out.len()).filter(|n| out[*n].abs() > 0.4).collect();
        assert_eq!(heard.len(), 1, "{left_over} {bpm}: {heard:?}");
        assert!(
            (heard[0] as f64 - expected).abs() <= 1.0,
            "{left_over} {bpm}: {heard:?} {expected}"
        );
    }
}

/// 打音へ移っている途中でテンポが変わっても、伸びている音は、跳ねず、止まったままにもならない。
#[test]
fn a_change_of_tempo_just_before_a_hit_leaves_the_sound_before_it_whole() {
    for (hz, source, bpm, left_over) in [
        (800.0, 159.6, 20.0, 46),
        (800.0, 170.0, 20.0, 40),
        (200.0, 159.6, 20.0, 24),
        (200.0, 150.0, 100.0, 24),
        (200.0, 90.0, 130.0, 30),
    ] {
        let mut samples = tone(hz, 0.5, 24_000);
        samples[6_000] = 5.0;
        let mut studio = with_clip(mono(samples), 64.0);
        studio.run(&[source_tempo(source), launch(1)]);
        let beat = 6_000.0 * source / 60.0 / RATE;
        let before = whole(beat * 24_000.0) - left_over;
        let mut engine = Engine::new(SR);
        let mut out = render(&mut engine, &studio.plan(), before);
        studio.run(&[tempo(bpm)]);
        out.extend(render(&mut engine, &studio.plan(), 2_000));
        let out = left(&out);
        let hit = loudest(&out, before + 300, 600);
        assert!(hit >= before, "{source} {bpm}: {hit}");
        // 打音の手前の 8 フレームは、打音の補間の裾。
        let part = &out[before - 40..hit - 8];
        let steps: Vec<f64> = part.windows(2).map(|x| x[1] - x[0]).collect();
        // 音そのものの傾きと、1 ms で 2 つの音のあいだを移る傾き。
        let most = steps
            .iter()
            .fold(0.0_f64, |most, step| most.max(step.abs()));
        let slope = 0.5 * TAU * hz / RATE;
        assert!(most < slope + 1.0 / 48.0 + 0.01, "{source} {bpm}: {most}");
        // 打音へ移り直す 1 ms の手前の 1 周期では、もとの音のまま進んでいる。
        if hz > 500.0 {
            let moving = power(&steps[steps.len() - 102..steps.len() - 42]).sqrt();
            assert!(moving > 0.65 * slope, "{source} {bpm}: {moving}");
        }
    }
}

/// 隣のフレームとの差の、いちばん大きいもの。`hits` のそれぞれの前後 `near` フレームは見ない。
fn steepest(out: &[f64], hits: &[usize], near: usize) -> f64 {
    let steps = out.windows(2).enumerate();
    let steps = steps.filter(|(n, _)| hits.iter().all(|hit| n.abs_diff(*hit) > near));
    steps.fold(0.0, |most, (_, pair)| most.max((pair[1] - pair[0]).abs()))
}

/// ほとんどずれないので、つなぐ理由が「読める音が尽きる」だけのときも、次の打音まで途切れない。
#[test]
fn a_sound_that_runs_out_before_the_next_hit_is_carried_on() {
    let mut samples = tone(500.0, 0.5, 96_000);
    (1..8).for_each(|hit| samples[hit * 12_000] = 5.0);
    let up = sound_of(ClipParam::Fine, 30.0);
    let out = stretched(&samples, 1.0, &[up]);
    for hit in (1..8).map(|hit| hit * 12_000) {
        // 尽きるのは、手前の 200 フレームほど。
        for from in [hit - 250, hit - 155] {
            let level = decibels(power(&out[from..from + 95]) / 0.125);
            assert!(level.abs() < 1.5, "{hit}: {from}: {level}");
        }
    }
}

/// 高く読んで、つなぎ直す間もなく音が尽きるときは、切れずに 1 ms で消える。
#[test]
fn a_sound_too_short_to_join_fades_before_the_next_hit() {
    let mut samples = tone(5.0, 0.5, 48_000);
    let hits: Vec<usize> = (1..18).map(|hit| hit * 2_600).collect();
    for hit in &hits {
        samples[*hit] = 40.0;
    }
    let up = sound_of(ClipParam::Transpose, 48.0);
    let out = stretched(&samples, 1.0, &[up]);
    let most = steepest(&out, &hits, 12);
    assert!(most < 0.5 / 48.0 * 2.5, "{most}");
}

/// 重ねる音がないループは、折り返しの前に閉じ、あとで開く。
#[test]
fn a_loop_with_nothing_to_cross_with_closes_and_opens() {
    let mut studio = with_clip(mono(vec![0.5; 48_000]), 64.0);
    studio.run(&[source_tempo(90.0), sound_of(ClipParam::LoopFadeMs, 10.0)]);
    studio.run(&around(0, 48_000));
    studio.run(&[launch(1)]);
    let out = left(&play(&studio, 150_000));
    let most = steepest(&out[100..], &[], 0);
    assert!(most < 0.5 / 48.0 * 1.5, "{most}");
    let turn = whole(48_000.0 * 0.75);
    assert!(out[turn].abs() < 0.03 && out[turn + 100] > 0.49);
}

/// `limit` を超えて鳴ったところの、かたまりごとの (頭のフレーム、いちばん大きい音)。
fn sounded(out: &[f64], limit: f64) -> Vec<(usize, f64)> {
    let mut found: Vec<(usize, f64)> = Vec::new();
    let mut last = 0;
    for (n, x) in out.iter().enumerate().filter(|(_, x)| x.abs() > limit) {
        match found.last_mut() {
            Some((_, most)) if n - last < 6 => *most = most.max(x.abs()),
            _ => found.push((n, x.abs())),
        }
        last = n;
    }
    found
}

/// 打音へ移っている途中で、鳴らし方が替わっても、打音は 1 度だけ: 消えていく音は、もう打音を鳴らさない。新しい音の打音は、欠けない。
#[test]
fn a_hit_is_heard_once_when_one_voice_takes_over_from_another() {
    let mut samples = vec![0.0; 24_000];
    samples[6_000] = 0.8;
    let source = source_tempo(180.0);
    for (what, begin, edit, before) in [
        ("同じ速さへ", vec![], tempo(180.0), 8_976),
        ("同じ速さへ、1 フレーム前", vec![], tempo(180.0), 8_999),
        ("同じ速さから", vec![tempo(180.0)], tempo(120.0), 5_976),
        ("切る", vec![], enable(false), 8_976),
        ("入れる", vec![enable(false)], enable(true), 5_976),
        ("対応づけ", vec![], source_tempo(200.0), 8_976),
        ("微調整", vec![], sound_of(ClipParam::Fine, 1.0), 8_976),
        ("音量", vec![], sound_of(ClipParam::GainDb, -0.1), 8_990),
    ] {
        let mut studio = with_clip(mono(samples.clone()), 64.0);
        studio.run(std::slice::from_ref(&source));
        studio.run(&begin);
        studio.run(&[launch(1)]);
        let mut engine = Engine::new(SR);
        let mut out = render(&mut engine, &studio.plan(), before);
        studio.run(&[edit]);
        // はじめから、替わったあとの鳴らし方で鳴らしたときの大きさ。
        let whole = sounded(&left(&play(&studio, 20_000)), 0.02);
        out.extend(render(&mut engine, &studio.plan(), 9_000));
        let hits = sounded(&left(&out), 0.02);
        assert_eq!(hits.len(), 1, "{what}: {hits:?}");
        assert!(hits[0].1 > whole[0].1 * 0.95, "{what}: {hits:?} {whole:?}");
    }
}

/// 別の音に替わるとき、替えられる音の打音は、もう鳴らない。
#[test]
fn a_launch_takes_the_planned_hit_away() {
    let mut samples = vec![0.0; 24_000];
    samples[6_000] = 0.8;
    let mut studio = with_clip(mono(samples), 64.0);
    studio.run(&[source_tempo(180.0), launch(1)]);
    let mut engine = Engine::new(SR);
    let mut out = render(&mut engine, &studio.plan(), 8_980);
    studio.run(&[seek(0.0)]);
    out.extend(render(&mut engine, &studio.plan(), 2_000));
    assert_eq!(sounded(&left(&out), 0.02), []);
}

/// 止めたあとは、もう打音を始めない。
#[test]
fn no_hit_begins_after_a_stop() {
    let mut samples = vec![0.03; 24_000];
    samples[3_000] = 0.8;
    for before in [4_300, 4_400, 4_480, 4_499] {
        let mut studio = with_clip(mono(samples.clone()), 64.0);
        let up = sound_of(ClipParam::Transpose, 12.0);
        let now = Command::LaunchSetQuantize {
            quantize: aoto_core::LaunchQuantize::None,
        };
        studio.run(&[now, source_tempo(180.0), up, launch(1)]);
        let mut engine = Engine::new(SR);
        let mut out = render(&mut engine, &studio.plan(), before);
        studio.run(&[Command::TrackStop {
            track: TRACK.into(),
        }]);
        out.extend(render(&mut engine, &studio.plan(), 2_000));
        let out = left(&out);
        assert_eq!(sounded(&out[before - 20..], 0.04), [], "{before}");
        assert!(steepest(&out[100..], &[], 0) < 0.002, "{before}");
        assert!(out[before + 300..].iter().all(|x| *x == 0.0));
    }
}

/// ループの頭より手前の打音は、重ねて折り返しても、毎周は戻らない。
#[test]
fn a_hit_before_the_loop_is_heard_only_the_first_time() {
    for (hit, up) in [(5_600, 12.0), (5_600, 0.0), (5_950, 12.0), (5_100, 0.0)] {
        let mut samples = vec![0.0; 24_000];
        samples[hit] = 0.8;
        samples[12_000] = 0.8;
        let mut studio = with_clip(mono(samples), 64.0);
        studio.run(&[
            source_tempo(180.0),
            sound_of(ClipParam::Transpose, up),
            sound_of(ClipParam::LoopFadeMs, 20.0),
        ]);
        studio.run(&around(6_000, 18_000));
        studio.run(&[launch(1)]);
        let out = left(&play(&studio, 80_000));
        let heard = sounded(&out, 0.1);
        let heard: Vec<usize> = heard.iter().map(|(at, _)| (at + 20) / 100).collect();
        let first = (hit * 3 / 2 + 20) / 100;
        assert_eq!(heard, [first, 180, 360, 540, 720], "{hit} {up}");
    }
}

/// 折り返しの前後でも、伸びている音の大きさは変わらない。200 Hz のループは、両端の位相が合っていても合っていなくても。
#[test]
fn a_crossfaded_turn_keeps_the_level() {
    let sine: &[f64] = &[1.0];
    let level = |samples: &[f64], (from, to): (u64, u64), fade: f32, bpm: f64| {
        let mut studio = with_clip(mono(samples.to_vec()), 64.0);
        studio.run(&[source_tempo(bpm), sound_of(ClipParam::LoopFadeMs, fade)]);
        studio.run(&around(from, to));
        studio.run(&[launch(1)]);
        let out = left(&play(&studio, 100_000));
        // 10 ms ごとの大きさを、もとの音の同じ長さの大きさ (うなりがあるので、いちばん小さいところと大きいところ) と比べる。
        let spread = |samples: &[f64]| {
            let parts = samples.windows(480).step_by(48).map(power);
            parts.fold((f64::MAX, 0.0_f64), |(low, high), x| {
                (low.min(x), high.max(x))
            })
        };
        let (low, high) = spread(&samples[1_000..60_000]);
        let (least, most) = spread(&out[1_000..]);
        (decibels(least / low), decibels(most / high))
    };
    for (name, samples, limit) in [
        ("200 Hz", tone(200.0, 0.5, 96_000), 0.7),
        ("333 Hz", tone(333.0, 0.5, 96_000), 0.7),
        ("1 kHz", tone(1_000.0, 0.5, 96_000), 0.7),
        ("和音", chord(&[220.0, 277.18, 329.63, 440.0], sine).0, 1.0),
        ("雑音", noise(3, 96_000), 1.0),
    ] {
        for around in [(6_000, 18_000), (6_000, 18_077), (9_123, 41_000)] {
            for bpm in [180.0, 90.0, 131.0] {
                let (least, most) = level(&samples, around, 40.0, bpm);
                println!("{name} {around:?} {bpm}: {least:.2} .. {most:.2} dB");
                assert!(
                    least > -limit && most < limit,
                    "{name} {around:?} {bpm}: {least} {most}"
                );
            }
        }
    }
}

/// 重ねて折り返している途中でテンポが変わっても、伸びた音は打ち消し合わず、ループの頭の打音は、新しいテンポの拍に鳴る。
#[test]
fn a_change_of_tempo_while_the_loop_turns_keeps_the_level_and_the_hit() {
    let turn = 27_000;
    let after = |samples: Vec<f64>, before: usize, bpm: f64| {
        let mut studio = with_clip(mono(samples), 64.0);
        let fade = sound_of(ClipParam::LoopFadeMs, 40.0);
        studio.run(&[source_tempo(180.0), fade]);
        studio.run(&around(6_000, 18_000));
        studio.run(&[launch(1)]);
        let mut engine = Engine::new(SR);
        let mut out = render(&mut engine, &studio.plan(), before);
        studio.run(&[tempo(bpm)]);
        out.extend(render(&mut engine, &studio.plan(), 6_000));
        left(&out)
    };
    for before in [turn - 1_500, turn - 1_000, turn - 500, turn - 100] {
        for bpm in [70.0, 100.0, 150.0, 220.0] {
            for hz in [200.0, 233.0, 700.0] {
                let out = after(tone(hz, 0.5, 96_000), before, bpm);
                let parts = out[1_000..].windows(480).step_by(24);
                let least = parts.map(power).fold(f64::MAX, f64::min);
                let least = decibels(least / 0.125);
                assert!(least > -1.0, "{before} {bpm} {hz}: {least}");
            }
            let mut samples = vec![0.0; 24_000];
            samples[6_000] = 0.8;
            let out = after(samples, before, bpm);
            let due = before as f64 + (turn - before) as f64 * SONG / bpm;
            let hits = sounded(&out[before..], 0.3);
            assert_eq!(hits.len(), 1, "{before} {bpm}: {hits:?}");
            let at = before + hits[0].0;
            assert!(at.abs_diff(whole(due)) <= 1, "{before} {bpm}: {at} {due}");
        }
    }
}

/// 計画の写しは、もとの計画より長く残っても、ワープの写しを残さない。
#[test]
fn copies_of_a_plan_let_go_of_the_map() {
    let mut studio = with_clip(mono(drums(12_000, 8)), 16.0);
    studio.run(&[source_tempo(90.0), launch(1)]);
    let clip = studio.session.project().tracks[1].clips[0].clone();
    let audio = clip.as_ref().and_then(|clip| clip.audio());
    let markers = audio.and_then(|it| it.warp.clone()).expect("warp").markers;
    let before = markers.holders();
    for _ in 0..100 {
        let plan = studio.plan();
        let copy = plan.clone();
        drop(plan);
        let mut engine = Engine::new(SR);
        let _ = render(&mut engine, &copy, 200);
        drop(engine);
        drop(copy);
    }
    assert_eq!(markers.holders(), before);
}

/// ループの終わりより後ろで、ゆっくり立ち上がる音 (打音とみなされない) も、移調しても、漏れない。
#[test]
fn a_slow_rise_after_the_loop_is_never_heard() {
    let mut samples = vec![0.0; 24_000];
    for (n, x) in samples[3_000..].iter_mut().enumerate() {
        *x = (n as f64 / 3_000.0).min(1.0) * 0.7;
    }
    for (semitones, fade) in [(0.0, 0.0), (12.0, 0.0), (12.0, 10.0), (36.0, 0.0)] {
        let mut studio = with_clip(mono(samples.clone()), 64.0);
        studio.run(&[
            source_tempo(180.0),
            sound_of(ClipParam::Transpose, semitones),
            sound_of(ClipParam::LoopFadeMs, fade),
        ]);
        studio.run(&around(0, 3_000));
        studio.run(&[launch(1)]);
        let out = left(&play(&studio, 48_000));
        let most = out.iter().fold(0.0_f64, |most, x| most.max(x.abs()));
        assert!(most < 1e-9, "{semitones} {fade}: {most}");
    }
}

/// 鳴り始めや折り返しと同じフレームに丸まる頭も、飛ばさない: 飛ばすと、そこから先を読めず、次の頭まで無音になる。
#[test]
fn a_hit_in_the_same_frame_as_the_start_or_the_turn_is_not_a_wall() {
    let quiet = |out: &[f64]| {
        let part = out.windows(480).step_by(48);
        part.filter(|part| power(part) < 0.02).count()
    };
    // 正弦波の頭は、ファイルの 2 つめのフレーム。頭から鳴らしても、離れたところへ動かしても、鳴る。
    let mut studio = with_clip(mono(tone(200.0, 0.5, 96_000)), 1_000.0);
    studio.run(&[source_tempo(60.0), launch(1)]);
    for bpm in [20.0, 60.0, 130.0, 300.0, 900.0] {
        for beat in [0.0, 0.002, 0.1, 0.9] {
            studio.run(&[tempo(bpm), seek(beat)]);
            let out = left(&play(&studio, 3_000));
            assert_eq!(quiet(&out[300..]), 0, "{bpm} {beat}");
        }
    }
    // 無音のあとの頭の、すぐ手前へ折り返す。
    let mut samples = vec![0.0; 96_000];
    for (sample, x) in samples[6_100..].iter_mut().zip(tone(200.0, 0.5, 80_000)) {
        *sample = x;
    }
    for bpm in [60.0, 130.0, 300.0, 900.0] {
        for turn in [6_100, 6_099, 6_098] {
            let mut studio = with_clip(mono(samples.clone()), 1_000.0);
            studio.run(&[source_tempo(60.0), tempo(bpm)]);
            studio.run(&around(turn, 30_000));
            studio.run(&[launch(1)]);
            let out = left(&play(&studio, 60_000));
            let first = whole(6_100.0 * 60.0 / bpm) + 100;
            assert_eq!(quiet(&out[first..]), 0, "{bpm} {turn}");
        }
    }
}

/// 高く読んでも、打音と打音のあいだは、つながった音で埋まる (無音は 5 ms まで): 120 BPM の 16 分でも、50 ms おきでも。
#[test]
fn the_sound_between_dense_hits_stays_filled() {
    let filled = |source: f64, semitones: f32, gap: f64| {
        let own = whole(gap * 120.0 / source);
        let mut samples = vec![0.1; own * 12 + 2_000];
        for n in 1..11 {
            samples[n * own] = 0.8;
        }
        let mut studio = with_clip(mono(samples), 64.0);
        let up = sound_of(ClipParam::Transpose, semitones);
        studio.run(&[source_tempo(source), up, launch(1)]);
        let out = left(&play(&studio, whole(gap * 9.5)));
        let (mut run, mut most) = (0, 0);
        for x in &out[whole(gap) - 200..] {
            run = if x.abs() < 0.01 { run + 1 } else { 0 };
            most = most.max(run);
        }
        most
    };
    for source in [60.0, 90.0, 120.0, 180.0] {
        for (semitones, gap) in [
            (12.0, 6_000.0),
            (24.0, 6_000.0),
            (36.0, 2_640.0),
            (42.0, 3_000.0),
        ] {
            let most = filled(source, semitones, gap);
            assert!(most < 240, "{source} {semitones} {gap}: {most}");
        }
    }
}

/// 打音のすぐそばで、テンポが何倍にも変わって音が替わっても、打音は 1 度: 頭のフレームへの丸めは、テンポごとに違う。
#[test]
fn a_hit_is_heard_once_when_the_tempo_jumps_right_beside_it() {
    let jumps = [
        (120.0, 990.0),
        (90.0, 700.0),
        (120.0, 25.0),
        (900.0, 60.0),
        // もとの速さの音から、また、もとの速さの音へ。
        (180.0, 990.0),
        (180.0, 25.0),
        (990.0, 180.0),
    ];
    for (hit, (from, to)) in [6_000, 6_002, 6_005]
        .into_iter()
        .flat_map(|hit| jumps.map(|jump| (hit, jump)))
    {
        let mut samples = vec![0.0; 24_000];
        samples[hit] = 0.8;
        let due = whole((hit as f64 * 180.0 / from).round());
        for before in due - 7..due + 7 {
            let mut studio = with_clip(mono(samples.clone()), 64.0);
            studio.run(&[source_tempo(180.0), tempo(from), launch(1)]);
            let mut engine = Engine::new(SR);
            let mut out = render(&mut engine, &studio.plan(), before);
            studio.run(&[sound_of(ClipParam::GainDb, -0.1), tempo(to)]);
            out.extend(render(&mut engine, &studio.plan(), 1_000));
            // となりのフレームでも、2 度は 2 度。
            let loud = left(&out).iter().filter(|x| x.abs() > 0.3).count();
            assert_eq!(loud, 1, "{hit} {from} {to} {before}");
        }
    }
}

/// 混ぜている途中でテンポが変わっても、混ぜ終わって鳴り出す音は、曲と合っている。
#[test]
fn a_change_of_tempo_while_voices_mix_keeps_the_time() {
    let mut samples = vec![0.0; 24_000];
    samples[12_000] = 0.8;
    for own in [120.0, 100.0] {
        let mut studio = with_clip(mono(samples.clone()), 64.0);
        studio.run(&[source_tempo(own), launch(1)]);
        let mut engine = Engine::new(SR);
        let mut out = render(&mut engine, &studio.plan(), 4_800);
        // 0.2 拍: 次の音に替わり始めて、10 フレームめで、テンポと音量が変わる。
        studio.run(&[sound_of(ClipParam::GainDb, -0.1)]);
        out.extend(render(&mut engine, &studio.plan(), 10));
        studio.run(&[tempo(240.0), sound_of(ClipParam::GainDb, -0.2)]);
        out.extend(render(&mut engine, &studio.plan(), 12_000));
        let beat = 12_000.0 / RATE * own / 60.0;
        let due = 4_810.0 + (beat - 4_810.0 / 24_000.0) * 12_000.0;
        let hits = sounded(&left(&out), 0.4);
        assert_eq!(hits.len(), 1, "{own}: {hits:?}");
        assert!(hits[0].0.abs_diff(whole(due)) <= 1, "{own}: {hits:?} {due}");
    }
}

/// 出力だけを見る、でたらめな試験の 1 場面。
#[derive(Debug, Clone)]
struct Scene {
    /// 打音のあいだの長さ (フレーム)。
    gaps: Vec<usize>,
    source_bpm: f64,
    semitones: f32,
    cents: f32,
    /// 鳴らす区間とループの、全体に対する割合。
    region: (f64, f64),
    looped: Option<(f64, f64)>,
    /// ループの重なり (ミリ秒)。
    fade: f32,
    /// (次に変えるまでのフレーム数、テンポ、ほかの操作)。
    steps: Vec<(usize, f64, Option<Turn>)>,
    /// 区切りの番号ごとに、`Some(n)` なら、長さのかわりに、次の打音の `n` フレームあとで変える (打音がなければ、長さのまま)。
    snap: Vec<Option<usize>>,
    blocks: Vec<usize>,
}

/// テンポのほかに、音を別の音に替える操作。
#[derive(Debug, Clone)]
enum Turn {
    Gain(f32),
    /// 微調整に足す (セント)。
    Fine(f32),
    /// 曲の、この拍へ。
    Seek(f64),
    Stop,
}

fn turn() -> impl Strategy<Value = Turn> {
    prop_oneof![
        2 => (-1.0f32..0.0).prop_map(Turn::Gain),
        2 => (-20.0f32..20.0).prop_map(Turn::Fine),
        3 => (0.0f64..6.0).prop_map(Turn::Seek),
        1 => Just(Turn::Stop),
    ]
}

fn scene() -> impl Strategy<Value = Scene> {
    let bpm = || prop_oneof![3 => 60.0f64..240.0, 1 => 20.0f64..999.0];
    let part = || (0.0f64..1.0, 0.0f64..1.0).prop_map(|(a, b)| (a.min(b), a.max(b)));
    (
        prop::collection::vec(2_600usize..14_000, 1..9),
        bpm(),
        prop_oneof![2 => Just(0.0f32), 3 => -48.0f32..48.0, 1 => Just(48.0f32), 1 => Just(12.0f32)],
        -100.0f32..100.0,
        prop_oneof![1 => Just((0.0, 1.0)), 1 => part()],
        prop::option::of(part()),
        prop_oneof![1 => Just(0.0f32), 2 => 0.0f32..60.0],
        prop::collection::vec(
            // 2 つめが `None` なら、クリップと同じテンポ: もとの速さの音と、伸び縮みする音が、入れ替わる。
            (
                1usize..9_000,
                prop::option::weighted(0.8, bpm()),
                prop::option::weighted(0.4, turn()),
                // 打音の鳴るフレームちょうどと、その次は、でたらめな長さでは、まず当たらない。
                prop::option::weighted(0.25, 0usize..2),
            ),
            1..8,
        ),
        prop::collection::vec(1usize..700, 1..5),
    )
        .prop_map(
            |(gaps, source_bpm, semitones, cents, region, looped, fade, steps, blocks)| Scene {
                gaps,
                source_bpm,
                semitones,
                cents,
                region,
                looped,
                fade,
                snap: steps.iter().map(|step| step.3).collect(),
                steps: steps
                    .into_iter()
                    .map(|(frames, bpm, turn, _)| (frames, bpm.unwrap_or(source_bpm), turn))
                    .collect(),
                blocks,
            },
        )
}

/// 打音へ移る長さで、その手前で待てる長さ (1 ms)。
const HOLD: usize = 48;

/// 決まりをゆるめて見た数。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Tally {
    /// 詰まりすぎていて ([`Scene::resolved`])、数えずに、鳴っていることだけを見た打音。
    crowded: usize,
    /// テンポが遅くなって、登りかけた山が手前で待った打音。
    held: usize,
    /// 頭出しの直後の打音: 立ち上げの重みを割り戻して、時刻と大きさを見た数。
    risen: usize,
    /// 登りかけたところで別の音に替わった、低い打音: 混ぜ終わったあとの裾の形で、時刻を見た数。
    blended: usize,
    /// 見られなかった数: 重みがまだ小さい。
    faint: usize,
    /// 見られなかった数: ほかの音も消えていくところか、重みが別の変更で決まる。
    covered: usize,
}

/// 頭出しから `n` フレームめの、新しい音の重み。決まり (docs/architecture.md の「交代」): 1 ms (48 フレーム) で混ぜ、`t` ms で
/// `1 − (1 − t)²`。はじめのフレームも 0 ではなく、49 フレームめでちょうど 1。
fn risen(n: usize) -> f64 {
    let left = 1.0 - ((n + 1) as f64 / 49.0).min(1.0);
    1.0 - left * left
}

/// 割り戻してよい、いちばん小さい重み。許す漏れ (1e-4) は 10 倍になっても、打音の 1/1000。頭出しから 2 フレームめまでの打音は、見ない。
const LEAST_WEIGHT: f64 = 0.1;

/// 打音が鳴るはずのフレーム。
#[derive(Debug, Clone)]
struct Due {
    expected: Vec<usize>,
    /// 次の区切りで変わらなければ来るはずだったフレームと、その区切り。
    nearly: Vec<(usize, usize)>,
    /// 移った直後で、まだ混ぜている途中のもの。
    mixed: Vec<usize>,
    /// 頭出しのフレームのうち、打音のすぐ後ろへ移ったもの: 裾が聞こえるだけで、鳴るはずの打音ではない (`mixed` にも入る)。
    gone: Vec<usize>,
    /// 頭出しのフレームと、そのときのクリップの音量 (倍) と微調整 (セント)。
    seeks: Vec<(usize, (f64, f32))>,
    /// 音量か微調整の変わった (別の音に替わった) フレームと、そこからの音量と微調整。
    changes: Vec<(usize, (f64, f32))>,
    /// そのほかも含めた、区切りのフレーム (昇順)。
    steps: Vec<usize>,
    /// それまでの音を、もとの速さで鳴らしていた区切り。
    left_plainly: Vec<usize>,
    /// もとの速さの区間が、ループか区間の終わりを読むフレーム: ワープを切ったときと同じで、外の音の、補間の裾だけが聞こえる。
    seams: Vec<usize>,
}

/// 立ち上げの重みを割り戻したもの ([`Scene::lift`])。
struct Risen {
    flat: Vec<f64>,
    /// 割り戻せた打音と、その音量と微調整。
    hits: Vec<(usize, (f64, f32))>,
    /// 時刻を見ない打音。
    unseen: Vec<usize>,
    faint: usize,
    covered: usize,
}

/// 始まりと終わりのフレーム。
type Part = (usize, usize);

/// 区間とループの外に置く、大きな音。1 フレームでも読めば、聞こえる。
const OUTSIDE: f64 = 40.0;
const HIT: f64 = 1.0;

fn height(out: &[f64]) -> f64 {
    out.iter().fold(0.0, |most, x| most.max(x.abs()))
}

/// 止めた音が消えるまでのフレーム (5 ms) と、その手前で混ぜ終わるまで。
const RELEASED: usize = 300;

/// `beat` から `frames` フレーム (と、補間の裾のぶん) のうちに読む、終わりのフレーム。終わりは、`first` 拍と、そのあと `around` 拍ごと。
fn ends_within(
    (first, around): (f64, Option<f64>),
    beat: f64,
    (frames, stride): (usize, f64),
) -> impl Iterator<Item = usize> {
    let ends = std::iter::successors(Some(first), move |end| Some(end + around?));
    let until = beat + (frames as f64 + 60.0) * stride;
    let near = ends.take_while(move |end| *end < until);
    let near = near.filter(move |end| *end > beat - 2.0 * stride);
    near.map(move |end| whole(((end - beat) / stride).max(0.0)))
}

impl Scene {
    /// 打音のあるクリップを、鳴らすところまで。返すのは、打音のフレームと、区間と、ループも。
    fn stage(&self) -> (Studio, Vec<usize>, Part, Option<Part>) {
        let total = self.gaps.iter().sum::<usize>() + 5_000;
        let place =
            |part: f64, (start, end): (usize, usize)| start + whole((end - start) as f64 * part);
        let own = |(a, b): (f64, f64), inside: (usize, usize)| {
            let start = place(a, inside).min(inside.1 - 2_500);
            (start, place(b, inside).max(start + 2_500))
        };
        let span = own(self.region, (0, total));
        let looped = self.looped.map(|part| own(part, span));
        let last = looped.map_or(span.1, |(_, end)| end);
        let mut samples = vec![OUTSIDE; total];
        samples[span.0..last].fill(0.0);
        let mut hits = Vec::new();
        // 終わりの 1 ms の消え際は、いちばん速いテンポでは、ファイルのこれだけの長さになる。
        let fastest = self
            .steps
            .iter()
            .map(|(_, bpm, _)| *bpm)
            .fold(0.0, f64::max);
        let edge = 200 + whole(60.0 * fastest / self.source_bpm);
        // もとの速さの区間の折り返しは、ワープを切ったときと同じで、打音があっても設定の長さだけ重ねる: 消えていくところの打音は小さくなる。
        // 打音は終わりから 200 フレームより離してあるので、重ねるのを、それより短くする。ループの手前も、重ねるときに読む: そこの打音は
        // 折り返しのたびに鳴るので、置かない (#616)。
        let plays = self
            .cents_heard()
            .any(|(bpm, cents)| self.runs_plainly(span.0, last, (bpm, cents)));
        let fade = if plays { self.fade.min(4.0) } else { self.fade };
        let speed = (f64::from(self.semitones) / 12.0).exp2().max(1.0);
        let lead = if plays { whole(250.0 * speed) } else { 0 };
        let mut hit = 0;
        for gap in &self.gaps {
            hit += gap;
            // 端のすぐそばの打音は、つなぎの重みで小さくなるので、置かない。区間の手前の大きな音の直後も、頭とみなされない。
            let clear = |from: usize, to: usize| hit >= from + 200 && hit + edge < to;
            let inside = clear(span.0 + 2_600, last)
                && looped.is_none_or(|(start, end)| clear(start, end) || hit + lead < start);
            if inside {
                samples[hit] = HIT;
                hits.push(hit);
            }
        }
        let mut studio = with_clip(mono(samples), 1_000.0);
        let [start, end] = [span.0, span.1].map(|at| at as u64);
        studio.run(&[
            region(start, end),
            Command::ClipSetStart {
                track: TRACK.into(),
                scene: at(1),
                frame: start,
            },
            source_tempo(self.source_bpm),
            sound_of(ClipParam::Transpose, self.semitones),
            sound_of(ClipParam::Fine, self.cents),
            sound_of(ClipParam::LoopFadeMs, fade),
            Command::LaunchSetQuantize {
                quantize: aoto_core::LaunchQuantize::None,
            },
        ]);
        if let Some((start, end)) = looped {
            studio.run(&around(start as u64, end as u64));
        }
        studio.run(&[launch(1)]);
        (studio, hits, span, looped)
    }

    /// 鳴らした音と、打音が鳴るはずのフレームと、テンポが変わって先へ延びた打音の、もとのフレームと、移った直後で、
    /// まだ混ぜている途中の打音のフレーム。
    fn play(&self) -> (Vec<f64>, Due, usize) {
        let (mut studio, hits, span, looped) = self.stage();
        let mut engine = Engine::new(SR);
        let (mut out, mut expected, mut nearly) = (Vec::new(), Vec::new(), Vec::new());
        let (mut mixed, mut seeks, mut steps) = (Vec::new(), Vec::new(), Vec::new());
        let mut seams = Vec::new();
        let last_frame = looped.map_or(span.1, |(_, end)| end);
        let beats = |frames: usize| frames as f64 / RATE * self.source_bpm / 60.0;
        // 打音の拍: 区間の頭から。ループなら、折り返すたびに。
        let from = |beat: f64| {
            let due = hits.iter().map(|hit| {
                let first = beats(hit - span.0);
                let again = looped.filter(|(start, _)| hit >= start);
                let again = again.map(|(start, end)| beats(end - start));
                let passed = |around: f64| ((beat - first) / around).ceil().max(0.0) * around;
                match again {
                    Some(around) => (first + passed(around), again),
                    None if first < beat => (f64::INFINITY, None),
                    None => (first, None),
                }
            });
            due.collect::<Vec<(f64, Option<f64>)>>()
        };
        let mut due = from(0.0);
        let mut blocks = self.blocks.iter().copied().cycle();
        let mut beat = 0.0;
        let mut cents = self.cents;
        let mut stopped = false;
        let mut before = (self.source_bpm, self.cents);
        let mut gain = 0.0_f32;
        let (mut changes, mut gone) = (Vec::new(), Vec::new());
        // 移ったあとでテンポが変わっても、1 フレームまで。
        let slack = 1;
        for (at_step, (frames, bpm, turn)) in self.steps.iter().enumerate() {
            studio.run(&[tempo(*bpm)]);
            steps.push(out.len());
            let last = at_step + 1 == self.steps.len();
            // 移った直後は、前の音と混ぜている途中。次の区切りをまたいでも続く。
            let sought = seeks
                .last()
                .map_or(0, |(at, _): &(usize, (f64, f32))| at + 300);
            let mut fresh = sought.saturating_sub(out.len());
            let mut moved = false;
            match turn {
                Some(Turn::Gain(db)) => {
                    gain = *db;
                    studio.run(&[sound_of(ClipParam::GainDb, *db)]);
                }
                Some(Turn::Fine(more)) => {
                    cents = (cents + more).clamp(-100.0, 100.0);
                    studio.run(&[sound_of(ClipParam::Fine, cents)]);
                }
                Some(Turn::Seek(to)) => {
                    studio.run(&[seek(*to)]);
                    seeks.push((out.len(), (10.0_f64.powf(f64::from(gain) / 20.0), cents)));
                    beat = *to;
                    // すぐ手前の打音も、裾は聞こえる。
                    let near = beat - self.skirt() as f64 * bpm / 60.0 / RATE;
                    due = if stopped { Vec::new() } else { from(near) };
                    (fresh, moved) = (300, true);
                }
                Some(Turn::Stop) => {
                    studio.run(&[Command::TrackStop {
                        track: TRACK.into(),
                    }]);
                    due.clear();
                    stopped = true;
                }
                None => {}
            }
            if matches!(turn, Some(Turn::Gain(_) | Turn::Fine(_))) {
                changes.push((out.len(), (10.0_f64.powf(f64::from(gain) / 20.0), cents)));
            }
            let plan = studio.plan();
            let stride = bpm / 60.0 / RATE;
            // 打音の直後で替わった音は、その裾を、新しいテンポで読み直す。
            let just = from(beat - self.skirt() as f64 * stride);
            if !stopped && just.iter().any(|(at, _)| *at < beat) {
                nearly.push((out.len(), 0));
            }
            let snap = self.snap.get(at_step).copied().flatten();
            let nexts = due.iter().map(|(next, _)| ((next - beat) / stride).round());
            let hit = nexts
                .filter(|n| (1.0..12_000.0).contains(n))
                .fold(f64::INFINITY, f64::min);
            let frames = &snap
                .filter(|_| hit.is_finite())
                .map_or(*frames, |more| whole(hit) + more);
            for (next, again) in &mut due {
                // いちばん近いフレーム。区切りちょうどに来るものは、次の区切りで数える。
                loop {
                    let n = ((*next - beat) / stride).round();
                    if n >= *frames as f64 {
                        // 出力のすぐあとに来るものは、1 フレーム早く鳴れば、いちばん終わりに聞こえる。次の区切りは、もう数えない。
                        if last && n < (*frames + slack) as f64 {
                            expected.push(out.len() + whole(n));
                        }
                        // テンポが変わらなければ、すぐに来るはずだったもの。
                        if n < (*frames + 700) as f64 {
                            nearly.push((out.len() + whole(n), out.len() + frames));
                        }
                        break;
                    }
                    // 区切りの直前の拍は、丸めると区切りのフレーム。遅いテンポで数え直すと負になるが、鳴るのはそこ。
                    let past = moved && n < 0.0;
                    let n = whole(n.max(0.0));
                    if past && n < fresh {
                        gone.push(out.len());
                    }
                    if n < fresh {
                        mixed.push(out.len() + n);
                    } else {
                        expected.push(out.len() + n);
                    }
                    match again {
                        Some(around) => *next += *around,
                        None => *next = f64::INFINITY,
                    }
                }
            }
            // 止めた音は、消えるまで、それまでの速さで読む (#616)。
            let (own, run) = match turn {
                Some(Turn::Stop) => (before, RELEASED),
                _ if stopped => (before, 0),
                _ => ((*bpm, cents), *frames),
            };
            let ends = self.ends_near((span.0, last_frame), looped, (beat, run), own);
            seams.extend(ends.into_iter().map(|end| out.len() + end));
            before = own;
            let mut left_over = *frames;
            while left_over > 0 {
                let run = blocks.next().unwrap_or(1).min(left_over);
                out.extend(left(&render(&mut engine, &plan, run)));
                left_over -= run;
            }
            beat += *frames as f64 * stride;
        }
        expected.sort_unstable();
        let ran = self
            .cents_heard()
            .map(|own| self.runs_plainly(span.0, last_frame, own));
        let left = steps.iter().skip(1).zip(ran);
        let left_plainly = left.filter_map(|(at, ran)| ran.then_some(*at)).collect();
        (
            out,
            Due {
                expected,
                nearly,
                mixed,
                gone,
                seeks,
                changes,
                steps,
                left_plainly,
                seams,
            },
            slack,
        )
    }

    /// 区切りごとの、テンポと微調整。
    fn cents_heard(&self) -> impl Iterator<Item = (f64, f32)> + '_ {
        self.steps.iter().scan(self.cents, |cents, (_, bpm, turn)| {
            if let Some(Turn::Fine(more)) = turn {
                *cents = (*cents + more).clamp(-100.0, 100.0);
            }
            Some((*bpm, *cents))
        })
    }

    /// テンポ `bpm` で、`start` から `end` までを通して、もとの速さの音が曲から 1 フレームも離れないか: 離れなければ、伸び縮みさせない。
    fn runs_plainly(&self, start: usize, end: usize, (bpm, cents): (f64, f32)) -> bool {
        let speed = (f64::from(self.semitones + cents / 100.0) / 12.0).exp2();
        let long = (end - start) as f64;
        (long * self.source_bpm / bpm - long / speed).abs() < 1.001
    }

    /// `beat` から `run` フレームのうちに、もとの速さの区間が読む、終わりのフレーム。もとの速さで鳴らないなら、ない。
    fn ends_near(
        &self,
        (start, last): (usize, usize),
        looped: Option<Part>,
        (beat, run): (f64, usize),
        (bpm, cents): (f64, f32),
    ) -> Vec<usize> {
        if run == 0 || !self.runs_plainly(start, last, (bpm, cents)) {
            return Vec::new();
        }
        let beats = |frames: usize| frames as f64 * self.source_bpm / 60.0 / RATE;
        let around = looped.map(|(start, end)| beats(end - start));
        let stride = bpm / 60.0 / RATE;
        ends_within((beats(last - start), around), beat, (run, stride)).collect()
    }

    /// ワープを切った音が、外の音 ([`OUTSIDE`]) の手前 `n` フレームで、補間に拾う大きさ。読む位置と刻みのずれは、どれもありうるので、
    /// 少しずつずらした縁を並べて、いちばん大きいものを取る。
    fn let_through(&self) -> Vec<f64> {
        const WIDE: usize = 200;
        let samples = (0..240 * WIDE).map(|n| if n / WIDE % 2 == 0 { 0.0 } else { OUTSIDE });
        let samples: Vec<f64> = samples.collect();
        let long = samples.len();
        // 1 より速いか遅いかで、補間の表が替わる: 同じ側でずらす。
        let side = if self.cents > 0.0 { 1.0 } else { -1.0 };
        let away = if self.cents.abs() > 99.0 { -0.37 } else { 0.37 };
        let cents = self.cents + side * away;
        let mut studio = with_clip(mono(samples), 1_000.0);
        studio.run(&[
            sound_of(ClipParam::Transpose, self.semitones),
            sound_of(ClipParam::Fine, cents),
            launch(1),
        ]);
        let speed = (f64::from(self.semitones + cents / 100.0) / 12.0).exp2();
        let frames = whole((long - 2 * WIDE) as f64 / speed);
        let out = left(&render(&mut Engine::new(SR), &studio.plan(), frames));
        let mut most = vec![0.0_f64; 46];
        for (n, x) in out.iter().enumerate() {
            let place = n as f64 * speed;
            let block = whole((place / WIDE as f64).floor());
            let far = (((block + 1) * WIDE) as f64 - place) / speed;
            if block % 2 == 0 && far < 42.0 {
                // `allowed` が、終わりを 2 フレーム先から数える。そのぶんと、もう 2 フレームのずれ。
                let own = whole(far.floor());
                for most in &mut most[own..=own + 4] {
                    *most = most.max(x.abs());
                }
            }
        }
        most
    }

    /// 打音のまわりの、補間の裾と、拍を待つ 1 ms が聞こえうる長さ。低く読めば、そのぶん広い。
    fn skirt(&self) -> usize {
        let speed = f64::from(self.semitones + self.cents / 100.0) / 12.0;
        whole((40.0 / speed.exp2()).max(40.0)) + 60
    }

    /// 山として見分けられる、打音と打音のあいだの、いちばん短い長さ。打音 1 つの山は、カーネルの sinc が 0 になるまで: 読む速さが
    /// `v` なら、両側に `1 / v` フレーム (高く読むときは 1 フレーム)。山が重ならないのは、その 2 倍から。
    fn resolved(&self, slack: usize) -> usize {
        let speed = f64::from(self.semitones + self.cents / 100.0) / 12.0;
        whole((2.0 / speed.exp2()).ceil().max(2.0)) + 2 * slack
    }

    /// この移調の打音 1 つの、鳴った時刻から後ろの形: ワープも立ち上げもなしで、頭のフレームに置いて鳴らす。
    fn own_shape(&self, cents: f32) -> Vec<f64> {
        let mut samples = vec![0.0; 2_000];
        samples[0] = HIT;
        let mut studio = with_clip(mono(samples), 4.0);
        studio.run(&[
            sound_of(ClipParam::Transpose, self.semitones),
            sound_of(ClipParam::Fine, cents),
            launch(1),
        ]);
        left(&render(&mut Engine::new(SR), &studio.plan(), self.skirt()))
    }

    fn check(&self) -> Result<Tally, TestCaseError> {
        let (out, lists, slack) = self.play();
        self.judge(&out, &lists, slack)
    }

    /// 頭出しの直後の打音の、立ち上げの重みを割り戻す。
    fn lift(&self, out: &[f64], lists: &Due, (lobe, slack): (usize, usize)) -> Risen {
        let Due {
            expected,
            nearly,
            mixed,
            gone,
            seeks,
            steps,
            ..
        } = lists;
        let far = self.skirt();
        let mut flat = out.to_vec();
        let (mut risen_hits, mut unseen) = (Vec::new(), Vec::new());
        let (mut faint, mut covered) = (0, 0);
        for at in mixed {
            let Some((from, gain)) = seeks.iter().rfind(|(from, _)| from <= at) else {
                continue;
            };
            if at - from >= 48 + lobe + slack {
                continue;
            }
            // 重みがこの頭出しだけで決まるのは、前の区切りから混ぜ終わっていて、打音が鳴り終わるまで次の区切りがないとき。
            let around = from.saturating_sub(48)..=at + lobe + slack;
            let alone = steps
                .iter()
                .all(|step| step == from || !around.contains(step));
            let others = expected.iter().chain(mixed).filter(|other| *other != at);
            let mut others = others.chain(nearly.iter().map(|(at, _)| at));
            let under = others.any(|other| other + far > *from && *other < at + far);
            if at - from < slack || risen(at - from - slack) < LEAST_WEIGHT {
                faint += usize::from(!gone.contains(at));
                unseen.push(*at);
            } else if !alone || under || at + lobe + slack >= out.len() {
                covered += 1;
                unseen.push(*at);
            } else {
                for n in *from..(from + 48).min(out.len()) {
                    let weight = risen(n - from);
                    if weight >= LEAST_WEIGHT {
                        flat[n] = out[n] / weight;
                    }
                }
                risen_hits.push((*at, *gain));
            }
        }
        Risen {
            flat,
            hits: risen_hits,
            unseen,
            faint,
            covered,
        }
    }

    /// フレームごとの、許す大きさの上限と、手前で待った打音の数。
    fn allowed(
        &self,
        lists: &Due,
        frames: usize,
        (near, lobe, slack): (usize, usize, usize),
    ) -> (Vec<f64>, usize) {
        let Due {
            expected,
            nearly,
            mixed,
            seeks,
            left_plainly,
            seams,
            ..
        } = lists;
        let speed = f64::from(self.semitones + self.cents / 100.0) / 12.0;
        let level = HIT / speed.exp2().max(1.0);
        let far = self.skirt();
        // 打音から離れたところは、まったくの無音 (補間の裾と、拍を待つ 1 ms のほかは): 小さな漏れも、見逃さない。
        let mut quiet = vec![1e-4; frames];
        let mut loud = |at: usize, reach: usize, most: f64| {
            let end = quiet.len();
            for quiet in &mut quiet[at.saturating_sub(reach).min(end)..(at + reach + 1).min(end)] {
                *quiet = f64::max(*quiet, most);
            }
        };
        // 読む位置が刻みの間なら、終わりの手前の補間に、外の音の裾が入る: ワープを切ったときに入るだけ。読むところは 1 フレームまで、
        // 終わりの丸めも 1 フレームまでずれる。
        let past = if seams.is_empty() {
            Vec::new()
        } else {
            self.let_through()
        };
        for at in seams {
            for (far, most) in past.iter().enumerate() {
                loud((at + 2).saturating_sub(far), 0, most * 1.05 + 1e-4);
            }
        }
        // 山 (`lobe`) は、カーネルが初めて 0 になるまで。
        for at in expected.iter().chain(mixed) {
            loud(*at, far, 0.1);
        }
        // 直前でテンポが変わると、もう始まっていた補間の裾は残る。低く読めば打音の幅が広いので、山の途中まで聞こえていることもある。
        for (at, _) in nearly {
            loud(*at, far, if speed < 0.0 { 0.35 } else { 0.2 });
            loud(
                *at,
                lobe + slack,
                if speed < 0.0 { HIT * 1.05 } else { 0.2 },
            );
        }
        // 頭出しの 1 ms の途中でまた替わったら、立ち上げ終わるまで待つ (docs/architecture.md の「交代」)。それまでに来る打音は、
        // 待たせている音のもので、立ち上げの重みで聞こえる。
        for (at, change) in nearly {
            let rising = seeks.iter().rfind(|(from, _)| from < change);
            if let Some((from, _)) = rising.filter(|(from, _)| *at < from + 48) {
                loud(*at, lobe + slack, risen(at - from + slack) * 1.05);
            }
        }
        // もとの速さの音は、ワープを切ったときと同じで、次の音へ替わる 1 ms のあいだも、打音ごと、薄れながら鳴り続ける (#616)。
        for (at, change) in nearly
            .iter()
            .filter(|(_, change)| left_plainly.contains(change))
        {
            let gone = risen((at - change).saturating_sub(slack));
            loud(*at, lobe + slack, (1.0 - gone) * 1.05);
        }
        // ちょうど替わるところの打音は、時刻のずれ (`slack`) のぶん早く、替わる前に鳴り終えていることがある (#616)。
        for (at, _) in nearly.iter().filter(|(at, change)| at == change && *at > 0) {
            loud(at - 1, slack - 1, level * 1.05);
        }
        for at in mixed {
            loud(*at, near + slack, 2.0);
        }
        // 山の先に残るのは、副極 (山の 22 %) だけ: 2 度めの打音なら、もっと大きい。
        for at in expected {
            loud(*at, near + slack, 0.35 * level);
            loud(*at, lobe + slack, 2.0);
        }
        // 終わりまで見る: このあとに来るはずだった打音の裾は、`nearly` に入っている。
        // 低く読むと、山を登りかけたところでテンポが遅くなることがある。決まり (docs/architecture.md の「ワープ」、テンポの変化):
        // 打音へ移っている 1 ms の途中で変わっても、打音は新しい拍の上に来る。それまでは、手前で待つ。待つのは、移る長さ (1 ms)
        // まで。それより先になるなら、もとの音へ戻る。だから、許すのは、区切りから 1 ms 以内に来るはずだった打音が、もとの時刻から
        // 1 ms 以内の新しい時刻に鳴るときの、そのあいだだけ。
        let mut held = 0;
        for (at, before) in nearly.iter().filter(|_| speed < 0.0) {
            let due = expected.iter().chain(mixed);
            let due = due
                .filter(|due| (*at..=at + HOLD + slack).contains(due))
                .min();
            if let Some(due) = due.filter(|_| *before > 0 && *at <= before + HOLD + slack) {
                held += usize::from(due - at > slack);
                let end = quiet.len();
                quiet[(*before).min(end)..(due + 1).min(end)].fill(HIT * 1.05);
            }
        }
        (quiet, held)
    }

    fn judge(&self, out: &[f64], lists: &Due, slack: usize) -> Result<Tally, TestCaseError> {
        let Due {
            expected,
            nearly,
            mixed,
            changes,
            steps,
            ..
        } = lists;
        // 高く読めば、打音は、読む速さで割った大きさ (折り返しを消すカーネル) になる。
        let speed = f64::from(self.semitones + self.cents / 100.0) / 12.0;
        let level = HIT / speed.exp2().max(1.0);
        let most = out.iter().fold(0.0_f64, |most, x| most.max(x.abs()));
        prop_assert!(most <= HIT * 1.05, "外の音: {}", most);
        // 山: まわり (カーネルの長さ) でいちばん大きいところ。
        let near = whole((10.0 / speed.exp2()).max(10.0));
        // 低く読んで速く縮めると、打音の間がそれより狭いことがある。となりの山を、同じ打音と数えない。
        let mut due: Vec<usize> = expected.iter().chain(mixed).copied().collect();
        due.sort_unstable();
        let nearest = |at: usize| {
            let others = due.iter().map(|other| other.abs_diff(at));
            others.filter(|far| *far > 0).min().unwrap_or(usize::MAX)
        };
        let least = self.resolved(slack);
        let clear = expected.iter().map(|at| nearest(*at));
        let clear = clear.filter(|gap| *gap >= least);
        let wide = clear.fold(near, |wide, gap| wide.min(gap - 1 - slack));
        // 頭出しの直後は、立ち上げの重みが掛かっている。低い打音は幅が広いので、いちばん大きいところが、鳴った時刻から後ろへずれる。
        // 重みは決まっているので、割り戻してから、同じ 1 フレームの幅で見る。
        let lobe = whole((1.0 / speed.exp2()).max(1.0).ceil());
        let far = self.skirt();
        let Risen {
            flat,
            hits: risen_hits,
            unseen,
            faint,
            mut covered,
        } = self.lift(out, lists, (lobe, slack));
        for (at, gain) in &risen_hits {
            let around = at.saturating_sub(lobe)..=at + lobe;
            let top = around.max_by(|a, b| flat[*a].abs().total_cmp(&flat[*b].abs()));
            let top = top.unwrap_or(0);
            prop_assert!(top.abs_diff(*at) <= slack, "立ち上げの中: {} ({})", top, at);
            let size = flat[top].abs() / self.own_shape(gain.1)[0] / gain.0;
            prop_assert!(
                (0.97..1.03).contains(&size),
                "立ち上げの中: {} ({})",
                size,
                at
            );
        }
        let mut heard = Vec::new();
        for n in 0..out.len() {
            let around = &flat[n.saturating_sub(wide)..(n + wide + 1).min(out.len())];
            let top = around.iter().fold(0.0_f64, |most, x| most.max(x.abs()));
            let apart = heard.last().is_none_or(|last| n - last > wide);
            // 終わりから 200 フレームのうちに、打音はない ([`Self::stage`])。外の音の裾を、打音と数えない。
            let apart = apart && !lists.seams.iter().any(|seam| (n..n + 46).contains(seam));
            if apart && flat[n].abs() >= level * 0.45 && flat[n].abs() >= top {
                heard.push(n);
            }
        }
        let (quiet, held) = self.allowed(lists, out.len(), (near, lobe, slack));
        for n in 0..out.len() {
            prop_assert!(
                out[n].abs() <= quiet[n],
                "{}: {} ({:?})",
                n,
                out[n],
                expected
            );
        }
        // 山の全体が、出力の中にあるもの。
        let inside = |n: &&usize| **n >= lobe + slack && **n + lobe + slack < out.len();
        for n in heard.iter().filter(inside) {
            let mut hits = expected.iter().chain(mixed);
            // 低く読む打音は幅が広い: 鳴る手前で別の音に替わっても、立ち上がりは聞こえている。
            let cut = nearly.iter().any(|(at, _)| at.abs_diff(*n) <= near);
            // 重みを割り戻せなかった打音は、時刻を見ない (数えて、試験の終わりに出す)。
            let cut = cut || unseen.iter().any(|at| at.abs_diff(*n) <= lobe + slack);
            let hit = cut || hits.any(|at| at.abs_diff(*n) <= slack);
            prop_assert!(hit, "余分な打音: {} (あるはず: {:?})", n, expected);
        }
        let (mut crowded, mut blended) = (0, 0);
        for n in expected.iter().filter(inside) {
            let gap = nearest(*n);
            if gap < least {
                crowded += 1;
                let top = height(&out[n - slack..=n + slack]);
                prop_assert!(top >= level * 0.45, "鳴らない: {} ({})", n, top);
                continue;
            }
            // 登りかけた低い打音の途中で別の音に替わると、1 ms のあいだ、消えていく前の音の山と、新しい音の山が重なり、いちばん
            // 大きいところは、その間に来る。混ぜ終われば、新しい音の裾だけが残る: その形は、鳴った時刻だけで決まる。
            let begun = |(old, from): &&(usize, usize)| {
                *from > 0 && old - from <= lobe + slack && (*from..from + 48).contains(n)
            };
            if let Some((_, from)) = nearly.iter().filter(|_| speed < 0.0).find(begun) {
                let from = *from + 48;
                let end = (n + far).min(out.len());
                let still = steps.iter().all(|step| !(from - 47..end).contains(step));
                // ほかの区切りで消えて鳴らなかった打音も、立ち上がりは聞こえている (#616)。この区切りのものは、この打音の、もとの場所。
                let risen = nearly.iter().filter(|(_, change)| change + 48 != from);
                let risen = risen.map(|(at, _)| at);
                let single = due
                    .iter()
                    .chain(risen)
                    .all(|other| other == n || *other >= n + 2 * far || other + 2 * far <= *n);
                let handed = changes.iter().any(|(at, _)| at + 48 == from);
                if handed {
                    if !still || !single || end < from + lobe {
                        covered += 1;
                        continue;
                    }
                    blended += 1;
                    let gain = changes.iter().rfind(|(at, _)| at + 48 == from);
                    let gain = gain.map_or((1.0, 0.0), |(_, gain)| *gain);
                    let shape = self.own_shape(gain.1);
                    // ちょうど替わるところの打音は、前の音がもう鳴らしていることがある。次の音はそのすぐ後ろから読むので、混ぜ終われば
                    // 裾ごと消える (#616)。そのときは、前の音で聞こえている。
                    let after = out.get(from.max(n + slack)..end - slack);
                    let gone = after.is_some_and(|all| all.iter().all(|x| x.abs() <= 0.01));
                    if gone && n + 48 <= from + slack {
                        let top = height(&out[n - slack..=n + slack]);
                        prop_assert!(
                            top >= level * 0.45,
                            "替わるところで鳴らない: {} ({})",
                            n,
                            top
                        );
                        continue;
                    }
                    let tail = out.iter().enumerate().take(end - slack);
                    for (k, x) in tail.skip(from.max(n + slack)) {
                        let near = shape.get(k - n - slack..=k - n + slack).unwrap_or_default();
                        let low = near.iter().fold(f64::INFINITY, |low, x| low.min(*x));
                        let high = near.iter().fold(f64::NEG_INFINITY, |high, x| high.max(*x));
                        let x = x / gain.0;
                        let fits = near.is_empty() || (low - 0.01..=high + 0.01).contains(&x);
                        prop_assert!(fits, "裾 {}: {} ({}〜{}、{})", k, x, low, high, n);
                    }
                    continue;
                }
            }
            let times = heard.iter().filter(|at| at.abs_diff(*n) <= slack).count();
            prop_assert!(times == 1, "{} 回: {} (聞こえた: {:?})", times, n, heard);
            // 山の幅の中で 2 度鳴れば、山は 1 つに見える。面積 (打音 1 つなら、大きさ ÷ 読む速さ) は、2 つぶんになる。
            let half = far.min(gap / 2);
            let cut = nearly.iter().map(|(at, _)| at).chain(mixed);
            if n + half < out.len()
                && *n >= half
                && !cut.into_iter().any(|at| at.abs_diff(*n) <= 2 * far)
            {
                let area = out[n - half..=n + half].iter().sum::<f64>() * speed.exp2() / HIT;
                prop_assert!((0.3..1.3).contains(&area), "面積 {}: {}", area, n);
            }
        }
        Ok(Tally {
            crowded,
            held,
            risen: risen_hits.len(),
            blended,
            faint,
            covered,
        })
    }
}

/// 鳴り終わる間際に替わった音は、そのあとテンポが遅くなっても、生き返らない。
#[test]
fn a_sound_that_has_ended_stays_ended_when_the_tempo_drops() {
    let steps = vec![
        (897, 741.629_572_498_179_8, None),
        (1, 217.007_063_040_041_77, Some(Turn::Gain(-0.97))),
        (1, 81.896_352_643_768_18, None),
        (400, 60.0, None),
    ];
    let scene = Scene {
        gaps: vec![6_520, 3_822, 12_456, 3_751, 9_809, 8_128, 9_627, 13_238],
        source_bpm: 49.192_439_345_236_9,
        semitones: 0.0,
        cents: 0.0,
        region: (0.202_387_657_713_717_37, 0.389_306_444_889_375_44),
        looped: None,
        fade: 0.0,
        steps,
        snap: vec![],
        blocks: vec![1],
    };
    scene.check().expect("ended");
}

/// 頭出しの次のフレームで、また頭出しする。はじめの頭出しの立ち上げが終わるまで待つので、そのあいだの打音は、立ち上げの重みで鳴る。
/// 2 度めが来なかったときの音と、立ち上げ終わるまで、1 ビットも違わない。
#[test]
fn a_hit_while_a_second_seek_waits_has_the_weight_of_the_first() {
    let first = (1, 60.0, Some(Turn::Seek(2.686_214_987_699_085_7)));
    let again = (300, 170.510_978_866_592_9, Some(Turn::Seek(0.0)));
    let scene = Scene {
        gaps: vec![9_674, 4_468, 2_682, 13_464, 9_888, 5_199],
        source_bpm: 170.510_978_866_592_9,
        semitones: 0.0,
        cents: 0.0,
        region: (0.0, 1.0),
        looped: None,
        fade: 0.0,
        steps: vec![first.clone(), again],
        snap: vec![],
        blocks: vec![1],
    };
    scene.check().expect("one hit, still rising");
    let (out, ..) = scene.play();
    let alone = Scene {
        steps: vec![(301, first.1, first.2)],
        ..scene
    };
    let (alone, ..) = alone.play();
    assert!((out[11] - risen(11)).abs() < 1e-6, "{}", out[11]);
    assert_eq!(out[..48], alone[..48]);
}

/// 打音が 110 フレームおきに 3 つ鳴る場面: 26 倍に縮めたループ。低く読むと、山の裾は、となりの打音まで届く。
fn dense(semitones: f32) -> Scene {
    Scene {
        gaps: vec![6_183, 4_847, 2_689, 3_017],
        source_bpm: 29.175_289_274_607_334,
        semitones,
        cents: 0.0,
        region: (0.325_962_600_073_609_55, 0.711_404_254_816_325_2),
        looped: Some((0.339_617_767_101_199_95, 0.680_810_199_477_228_5)),
        fade: 0.0,
        steps: vec![(402, 757.460_351_327_492_4, None)],
        snap: vec![],
        blocks: vec![1],
    }
}

/// 頭出しのあとでテンポが遅くなっても、打音は拍から 1 フレーム以内。前の 1 フレームに満たない半端は、テンポの比だけ大きくならない。
#[test]
fn a_hit_stays_on_its_beat_when_the_tempo_drops_after_a_seek() {
    for (from, to) in [
        (100.0, 30.0),
        (900.0, 900.0),
        (900.0, 225.0),
        (900.0, 90.0),
        (900.0, 30.0),
    ] {
        for step in 0..40 {
            let mut samples = vec![0.0; 40_000];
            samples[30_000] = HIT;
            let mut studio = with_clip(mono(samples), 64.0);
            studio.run(&[source_tempo(100.0), tempo(from), launch(1)]);
            let mut engine = Engine::new(SR);
            let _ = render(&mut engine, &studio.plan(), 50);
            let place = 0.7 + 0.000_037 * f64::from(step);
            studio.run(&[seek(place)]);
            let mut out = render(&mut engine, &studio.plan(), 1);
            studio.run(&[tempo(to)]);
            out.extend(render(&mut engine, &studio.plan(), 40_000));
            let left_over = 30_000.0 / RATE * 100.0 / 60.0 - place - from / 60.0 / RATE;
            let due = 1.0 + left_over / (to / 60.0 / RATE);
            let off = loudest(&left(&out), whole(due), 200) as f64 - due;
            assert!(off.abs() <= 1.0, "{from} -> {to}, {place}: {off}");
        }
    }
}

/// 混ぜ終わるのを待つあいだにテンポが変わっても、打音は拍から 1 フレーム以内。
#[test]
fn a_hit_stays_on_its_beat_when_the_tempo_changes_twice_while_mixing() {
    let own = 84.822_933_254_325_79;
    let scene = Scene {
        gaps: vec![8_589, 4_718, 9_958, 4_073],
        source_bpm: own,
        semitones: 0.0,
        cents: 0.0,
        region: (0.0, 1.0),
        looped: Some((0.0, 0.761_943_426_550_895_8)),
        fade: 0.0,
        steps: vec![
            (48, own, Some(Turn::Seek(3.876_770_822_677_490_6))),
            (1, 975.879_677_030_231_7, None),
            (700, own, None),
        ],
        snap: vec![],
        blocks: vec![1],
    };
    assert_eq!(scene.check().expect("on the beat"), Tally::default());
}

/// 音とテンポが、打音の鳴るフレームで一緒に変わっても、打音はそのフレームで鳴り、そのあとの打音も拍から 1 フレーム以内。
#[test]
fn a_hit_on_the_frame_of_a_change_sounds_and_the_next_ones_stay_on_their_beats() {
    // もとのテンポへ変わるときも同じ (そのままの速さで読める)。
    for to in [60.0, 98.0] {
        for step in 0..20 {
            let from = 984.0 + 0.07 * f64::from(step);
            let scene = Scene {
                gaps: vec![9_027, 9_577, 9_248, 9_161, 5_622, 9_362],
                source_bpm: 98.0,
                semitones: 0.0,
                cents: 0.0,
                region: (0.0, 1.0),
                looped: None,
                fade: 0.0,
                steps: vec![
                    (whole(9_027.0 * 98.0 / from), from, None),
                    (30_000, to, Some(Turn::Gain(-0.3))),
                ],
                snap: vec![],
                blocks: vec![1],
            };
            assert_eq!(scene.check().expect("on the beat"), Tally::default());
        }
    }
}

/// 頭出しの直後の低い打音は、立ち上げの途中で鳴る。重みを割り戻すと、拍の上で、もとの大きさ。2 フレームずれれば、落ちる。
#[test]
fn a_low_hit_inside_the_rise_after_a_seek_is_on_its_beat() {
    let scene = Scene {
        gaps: vec![3_957, 8_576, 2_835, 12_313],
        source_bpm: 506.556_854_036_923_7,
        semitones: -39.004_284,
        cents: 0.0,
        region: (0.0, 1.0),
        looped: None,
        fade: 0.0,
        steps: vec![(
            400,
            185.956_737_677_569_83,
            Some(Turn::Seek(4.868_044_506_534_296)),
        )],
        snap: vec![],
        blocks: vec![1],
    };
    let (out, lists, slack) = scene.play();
    let found = scene.judge(&out, &lists, slack).expect("as it is");
    let once = Tally {
        risen: 1,
        ..Tally::default()
    };
    assert_eq!(found, once);
    // 重みはそのままで、中の打音だけを 2 フレーム動かす。
    let within = |n: usize| out[n] / risen(n);
    let late = |n: usize| if n < 2 { 0.0 } else { within(n - 2) * risen(n) };
    let early = |n: usize| {
        if n + 2 < out.len() {
            within(n + 2) * risen(n)
        } else {
            0.0
        }
    };
    let late: Vec<f64> = (0..out.len()).map(late).collect();
    let early: Vec<f64> = (0..out.len()).map(early).collect();
    assert!(scene.judge(&late, &lists, slack).is_err(), "late");
    assert!(scene.judge(&early, &lists, slack).is_err(), "early");
}

/// 出力の終わりの 1 フレームあとに来る打音は、1 フレーム早く、いちばん終わりに鳴ってよい。拍は 7,664.5006 フレームめで、四捨五入した
/// フレームは、もう出力の外。終わりがどこでも、そこまでの音は同じで、続きを見れば、打音は 1 度だけ。
#[test]
fn a_hit_due_right_after_the_end_may_be_heard_on_the_last_frame() {
    let long = |more: usize| Scene {
        gaps: vec![5_606],
        source_bpm: 188.589_757_091_525_8,
        semitones: 7.897_479,
        cents: 0.0,
        region: (0.0, 1.0),
        looped: Some((0.492_612_675_798_840_7, 0.685_720_491_897_272_1)),
        fade: 0.0,
        steps: vec![
            (
                1,
                91.099_514_022_927_98,
                Some(Turn::Seek(4.902_883_140_276_094)),
            ),
            (1, 76.693_893_610_424_94, None),
        ],
        snap: vec![Some(1), Some(more)],
        blocks: vec![1],
    };
    let scene = long(0);
    let (out, due, slack) = scene.play();
    assert_eq!((out.len(), due.expected.last()), (7_665, Some(&7_665)));
    assert!(out[7_664] > 0.5, "{}", out[7_664]);
    scene.judge(&out, &due, slack).expect("one frame early");
    let (further, ..) = long(1_000).play();
    assert_eq!(out, further[..out.len()]);
    long(1_000).check().expect("once");
    // 終わりの山は、山の幅 (1 フレーム) のぶんだけ、ゆるく見る。それより早ければ、落ちる。
    let mut early = out[..2_000].to_vec();
    early.extend(&further[2_002..out.len() + 2]);
    assert!(scene.judge(&early, &due, slack).is_err(), "early");
}

/// 打音のところで速いテンポへ替わり、しばらくして遅くなっても、あとの打音は拍から 1 フレーム以内: 替わるときに 2 度鳴らさない
/// ための半フレームを、時計に残さない。
#[test]
fn later_hits_stay_on_their_beats_when_a_change_near_a_hit_is_fast_and_the_next_is_slow() {
    for more in [0, 1] {
        for step in 0..40 {
            let scene = Scene {
                gaps: vec![5_000, 9_577, 9_248, 9_161],
                source_bpm: 98.0,
                semitones: 0.0,
                cents: 0.0,
                region: (0.0, 1.0),
                looped: None,
                fade: 0.0,
                steps: vec![
                    (9_000, 200.0 + 0.37 * f64::from(step), None),
                    (300, 900.0, Some(Turn::Gain(-0.3))),
                    (30_000, 30.0, None),
                ],
                snap: vec![Some(more)],
                blocks: vec![1],
            };
            let found = scene.check();
            assert!(found.is_ok(), "{more}, {step}: {found:?}");
        }
    }
}

/// 登りかけた低い打音の途中で、音量とテンポが一緒に変わっても、新しい音は拍の上で鳴る。裾が 2 フレームずれれば、落ちる。
#[test]
fn a_rising_low_hit_that_changes_hands_strikes_on_its_new_beat() {
    let scene = Scene {
        gaps: vec![2_892],
        source_bpm: 599.212_296_321_807,
        semitones: -47.257_908,
        cents: 0.0,
        region: (0.0, 1.0),
        looped: None,
        fade: 0.0,
        steps: vec![
            (1, 236.471_459_512_204_75, None),
            (900, 60.0, Some(Turn::Gain(-0.723_062_9))),
        ],
        snap: vec![Some(0)],
        blocks: vec![1],
    };
    let (out, lists, slack) = scene.play();
    let found = scene.judge(&out, &lists, slack).expect("as it is");
    let once = Tally {
        blended: 1,
        ..Tally::default()
    };
    assert_eq!((found.blended, found.covered), (once.blended, once.covered));
    let hit = lists.expected[0];
    for off in [-2_isize, 2] {
        let mut moved = out.clone();
        for n in hit + 20..out.len() - 2 {
            moved[n] = out[n.saturating_add_signed(-off)];
        }
        assert!(scene.judge(&moved, &lists, slack).is_err(), "{off}");
    }
}

/// 打音を鳴らす、ちょうどそのフレームでテンポが遅くなっても、打音の上では待たない: 新しい拍まで、何も鳴らない。
#[test]
fn a_hit_about_to_sound_waits_silently_when_the_tempo_drops() {
    for step in 0..40 {
        let scene = Scene {
            gaps: vec![3_507, 13_516, 5_864, 8_887],
            source_bpm: 71.676_758_258_629_36,
            semitones: 0.0,
            cents: 0.0,
            region: (0.0, 1.0),
            looped: None,
            fade: 0.0,
            steps: vec![
                (
                    1,
                    606.944_104_704_120_8,
                    Some(Turn::Seek(0.662 + 0.000_013 * f64::from(step))),
                ),
                (400, 60.0, None),
            ],
            snap: vec![Some(0)],
            blocks: vec![1],
        };
        let found = scene.check();
        assert!(found.is_ok(), "{step}: {found:?}");
    }
}

/// 登りかけた低い打音の途中でテンポが遅くなると、1 ms までは手前で待ち、新しい拍の上で鳴る。それより長く待てば、落ちる。
#[test]
fn a_rising_low_hit_waits_for_its_new_beat_and_no_longer() {
    let scene = Scene {
        gaps: vec![9_661, 12_433, 13_639, 11_311, 6_473],
        source_bpm: 168.011_247_936_917_44,
        semitones: -30.488_634,
        cents: 0.0,
        region: (0.208_247_313_919_661_1, 0.570_101_073_769_629_5),
        looped: Some((0.288_076_866_363_376_1, 0.935_873_373_832_386)),
        fade: 0.0,
        steps: vec![
            (7_564, 200.085_821_568_048_7, None),
            (2_266, 65.470_940_291_809_5, None),
            (7_116, 971.516_536_662_167_9, None),
            (400, 168.011_247_936_917_44, None),
        ],
        snap: vec![],
        blocks: vec![1],
    };
    let (out, lists, slack) = scene.play();
    let found = scene.judge(&out, &lists, slack).expect("as it is");
    assert_eq!((found.crowded, found.held), (0, 1));
    let change = 7_564 + 2_266 + 7_116;
    // 待っている値のまま、2 フレーム、2 ms (合わせて 3 ms) 長く。
    for more in [2, 96] {
        let mut late = out.clone();
        late.splice(change..change, vec![out[change]; more]);
        late.truncate(out.len());
        assert!(scene.judge(&late, &lists, slack).is_err(), "+{more}");
    }
    // 新しい拍が 1 ms より先なら、待たずに、もとの音へ戻り、移り直す。
    let mut slower = scene;
    slower.steps[3].1 = 40.0;
    assert_eq!(slower.check().expect("slower"), Tally::default());
}

/// 境界で起動したクリップも同じ: 境界は、フレームの頭ちょうどとは限らない。クリップの頭の打音も、1 度だけ鳴る。
#[test]
fn a_hit_stays_on_its_beat_when_the_tempo_drops_after_a_launch_on_the_grid() {
    for (from, to) in [(150.0, 150.0), (150.0, 50.0), (900.0, 90.0), (900.0, 30.0)] {
        for step in 0..30 {
            let from = from + 0.137 * f64::from(step);
            let mut samples = vec![0.0; 40_000];
            samples[0] = HIT;
            samples[30_000] = HIT;
            let mut studio = with_clip(mono(samples), 64.0);
            studio.run(&[
                source_tempo(100.0),
                tempo(from),
                Command::LaunchSetQuantize {
                    quantize: aoto_core::LaunchQuantize::Quarter,
                },
                Command::TransportStart,
            ]);
            let mut engine = Engine::new(SR);
            let mut out = render(&mut engine, &studio.plan(), 100);
            studio.run(&[launch(1)]);
            let grid = 60.0 / from * RATE;
            let change = whole(grid) + 6;
            out.extend(render(&mut engine, &studio.plan(), change - 100));
            studio.run(&[tempo(to)]);
            out.extend(render(&mut engine, &studio.plan(), 130_000));
            let gone = (change as f64 - grid) * from / 60.0 / RATE;
            let beat = 30_000.0 / RATE * 100.0 / 60.0;
            let due = change as f64 + (beat - gone) / (to / 60.0 / RATE);
            let out = left(&out);
            let loud = out.iter().enumerate().filter(|(_, x)| x.abs() > 0.5);
            let loud: Vec<f64> = loud.map(|(at, _)| at as f64).collect();
            assert_eq!(loud.len(), 2, "{from} -> {to}: {loud:?}");
            for (at, due) in loud.iter().zip([grid, due]) {
                assert!((at - due).abs() <= 1.0, "{from} -> {to}: {at} ({due})");
            }
        }
    }
}

/// 山の裾が届くほど詰まっていても、どれも拍の上で、1 度だけ鳴る。
#[test]
fn hits_closer_than_their_own_skirts_are_all_heard() {
    let found = dense(-45.253_788).check().expect("every hit");
    assert_eq!(found, Tally::default(), "数えられる場面のはず");
}

proptest! {
    #![proptest_config(aoto_cases::usual(256))]

    /// 鳴り続ける音 (直流) は、打音のあいだのどこで、テンポや移調を変えても、途切れず、跳ねない。
    #[test]
    fn a_steady_sound_never_drops_out(
        gaps in prop::collection::vec(5_000usize..14_000, 3..8),
        source in 60.0f64..240.0,
        tempos in prop::collection::vec(
            (1usize..6_000, 60.0f64..240.0, prop::option::of(-24.0f32..12.0)),
            1..8,
        ),
    ) {
        let mut samples = vec![0.5; gaps.iter().sum::<usize>() + 200_000];
        let mut hits = Vec::new();
        let mut at = 0;
        for gap in &gaps {
            at += gap;
            samples[at] = 5.0;
            hits.push(at as f64 / RATE * source / 60.0);
        }
        let mut studio = with_clip(mono(samples), 1_000.0);
        studio.run(&[source_tempo(source), launch(1)]);
        let mut engine = Engine::new(SR);
        let (mut out, mut beat) = (Vec::new(), 0.0);
        let mut loud = Vec::new();
        for (frames, bpm, semitones) in tempos {
            studio.run(&[tempo(bpm)]);
            let up = semitones.map(|value| sound_of(ClipParam::Transpose, value));
            studio.run(up.as_slice());
            let stride = bpm / 60.0 / RATE;
            // 打音と、次の区切りで変わらなければ来るはずだった打音の、まわり。
            let near = hits.iter().map(|hit| (hit - beat) / stride);
            let near = near.filter(|n| *n > -400.0 && *n < frames as f64 + 400.0);
            loud.extend(near.map(|n| out.len() as f64 + n));
            out.extend(left(&render(&mut engine, &studio.plan(), frames)));
            beat += frames as f64 * stride;
        }
        for (n, x) in out.iter().enumerate().skip(100) {
            let clear = loud.iter().all(|hit| (n as f64 - hit).abs() > 140.0);
            prop_assert!(!clear || (x - 0.5).abs() < 0.04, "{}: {}", n, x);
        }
    }

    /// 伸びた音 (正弦波) をどこで折り返しても、大きさは変わらない。
    #[test]
    fn a_looped_tone_keeps_its_level(
        hz in 100.0f32..1_200.0,
        source in 60.0f64..240.0,
        semitones in prop_oneof![Just(0.0f32), -12.0f32..12.0],
        (start, long) in (3_000u64..12_000, 8_000u64..40_000),
        more in 5.0f32..40.0,
        tempos in prop::collection::vec((1usize..20_000, 60.0f64..240.0), 1..5),
    ) {
        // 重ねる長さには、2 周期は入る。
        let fade = 2_000.0 / (hz * (semitones / 12.0).exp2()) + more;
        let hz = f64::from(hz);
        let mut studio = with_clip(mono(tone(hz, 0.5, 96_000)), 1_000.0);
        studio.run(&[
            source_tempo(source),
            sound_of(ClipParam::Transpose, semitones),
            sound_of(ClipParam::LoopFadeMs, fade),
        ]);
        studio.run(&around(start, start + long));
        studio.run(&[launch(1)]);
        let mut engine = Engine::new(SR);
        let mut out = Vec::new();
        let mut changes = Vec::new();
        for (frames, bpm) in tempos {
            changes.push(out.len());
            studio.run(&[tempo(bpm)]);
            out.extend(left(&render(&mut engine, &studio.plan(), frames)));
        }
        // ちょうど周期の数倍の窓。
        let period = RATE / (hz * f64::from(semitones / 12.0).exp2());
        let window = whole(period * (480.0 / period).ceil());
        for (n, part) in out.windows(window).enumerate().skip(100).step_by(16) {
            let level = decibels(power(part) / 0.125);
            // 折り返す直前にテンポが変わると、合わせ直す間がなく、重ねるあいだだけ小さくなることがある。
            let hurried = changes.iter().skip(1).any(|at| (*at..at + 6_000).contains(&(n + window)));
            // 1.5 dB は、この範囲から無作為に選んだ、テンポの変わらない 80,000 件のいちばん悪いもの (−1.30 dB、+0.98 dB) から
            // 決めた。0.1 % が −0.52 dB より下。
            let (least, most) = if hurried { (-15.0, 5.0) } else { (-1.5, 1.5) };
            prop_assert!(level > least && level < most, "{}: {} dB", n, level);
        }
    }

}

/// 周期が、似た場所を探す刻みのちょうど 3 倍か 2 倍の音でも、折り返しで打ち消し合わない: 刻みのどこに当たっても逆向きなら、
/// あいだも見る (前は、1143 Hz で 1.9 dB 下がった)。
#[test]
fn a_tone_in_step_with_the_search_keeps_its_level_at_the_loop() {
    let (source, semitones, long) = (100.648, 2.115_713_1_f32, 11_809);
    // 1 フレームに読む数と、粗い刻み (0.25 ms ぶん)。
    let up = f64::from(semitones / 12.0).exp2();
    let step = (up * RATE / 4_000.0).ceil();
    for steps in [2.0, 3.0] {
        let hz = RATE / (steps * step);
        for start in (0..42).map(|n| 3_900 + n) {
            let mut studio = with_clip(mono(tone(hz, 0.5, 96_000)), 1_000.0);
            studio.run(&[
                source_tempo(source),
                sound_of(ClipParam::Transpose, semitones),
                sound_of(ClipParam::LoopFadeMs, 25.0),
            ]);
            studio.run(&around(start, start + long));
            studio.run(&[launch(1), tempo(236.737)]);
            let out = left(&render(&mut Engine::new(SR), &studio.plan(), 6_000));
            let period = RATE / (hz * up);
            let window = whole(period * (480.0 / period).ceil());
            for (n, part) in out.windows(window).enumerate().skip(100).step_by(16) {
                let level = decibels(power(part) / 0.125);
                assert!(level.abs() < 1.0, "{hz:.0} Hz, {start}, {n}: {level:.2} dB");
            }
        }
    }
}

/// 数え方が見逃さないこと: 正しい出力に、2 度めの打音を足しても、打音を 1 つ消しても、落ちる。
#[test]
fn the_count_sees_a_doubled_and_a_missing_hit() {
    for semitones in [-45.253_788, -24.0, 0.0, 12.0, 30.0] {
        let scene = dense(semitones);
        let (out, lists, slack) = scene.play();
        assert_eq!(
            scene.judge(&out, &lists, slack).expect("as it is"),
            Tally::default()
        );
        let hits = lists.expected.clone();
        assert_eq!(hits.len(), 3, "{semitones}: {hits:?}");
        let (at, width) = (hits[1], 54);
        for later in [2, 23] {
            // 2 つの音が、どちらも鳴らす。
            let mut both = out.clone();
            for (n, x) in both.iter_mut().enumerate() {
                if (at + later - width..=at + later + width).contains(&n) {
                    *x += out[n - later];
                }
            }
            let found = scene.judge(&both, &lists, slack);
            assert!(found.is_err(), "both {semitones} +{later}");
            // 前の音が切れて、次の音が、打音から鳴らし直す。山が何フレームも続く低い読み方では、2 フレームの鳴らし直しは、
            // 山が 1 割ほど広がるだけなので、2 度とは数えない。
            if later == 2 && semitones < 0.0 {
                continue;
            }
            let mut again = out.clone();
            again[at + later..=at + later + width].copy_from_slice(&out[at..=at + width]);
            let found = scene.judge(&again, &lists, slack);
            assert!(found.is_err(), "again {semitones} +{later}");
        }
        for gone in &hits {
            let mut silent = out.clone();
            let end = silent.len();
            silent[gone - width..(gone + width).min(end)].fill(0.0);
            let found = scene.judge(&silent, &lists, slack);
            assert!(found.is_err(), "gone {semitones} {gone}");
        }
    }
}

/// どんな移調・伸び縮み・ループでも、どこでテンポを変えても: 打音は、どれも 1 度だけ、拍から 1 フレーム以内に鳴り、区間とループの
/// 外の音は聞こえない。1 万場面で試すとき: `AOTO_CASES_TIMES=40 cargo test --release -p aoto-engine --test warp every_hit`
#[test]
fn every_hit_sounds_once_on_its_beat_and_nothing_else() {
    let seen = std::cell::Cell::new((0_usize, 0_usize, Tally::default()));
    let mut runner = proptest::test_runner::TestRunner::new(aoto_cases::usual(256));
    let result = runner.run(&scene(), |scene| {
        let found = scene.check()?;
        let (all, sought, sum) = seen.get();
        let seeks = |step: &(usize, f64, Option<Turn>)| matches!(step.2, Some(Turn::Seek(_)));
        let sought = sought + usize::from(scene.steps.iter().any(seeks));
        let sum = Tally {
            crowded: sum.crowded + usize::from(found.crowded > 0),
            held: sum.held + usize::from(found.held > 0),
            risen: sum.risen + usize::from(found.risen > 0),
            blended: sum.blended + usize::from(found.blended > 0),
            faint: sum.faint + usize::from(found.faint > 0),
            covered: sum.covered + usize::from(found.covered > 0),
        };
        seen.set((all + 1, sought, sum));
        Ok(())
    });
    if let Err(error) = result {
        panic!("{error}\n{runner}");
    }
    let (all, sought, sum) = seen.get();
    let Tally { crowded, held, .. } = sum;
    println!("{all} 場面のうち: 詰まりすぎて数えられない打音 {crowded}、手前で待った打音 {held}");
    println!("登りかけで替わり、裾で時刻を見た打音 {}", sum.blended);
    println!(
        "頭出しのある {sought} 場面のうち: 立ち上げの中で見た打音 {}、重みが小さくて見ない打音 {}、ほかの音か変更が重なって見ない打音 {}",
        sum.risen, sum.faint, sum.covered
    );
    // ゆるめて見た場面ばかりになったら、この試験は何も見ていない。
    assert!((crowded + held) * 20 <= all, "{crowded} + {held} / {all}");
}

/// 鳴らしている途中の操作。
fn deed() -> impl Strategy<Value = Command> {
    let frame = || 0u64..40_000;
    prop_oneof![
        2 => Just(launch(1)),
        1 => Just(Command::TrackStop { track: TRACK.into() }),
        1 => Just(Command::TransportStart),
        3 => (0.0f64..8.0).prop_map(seek),
        3 => (20.0f64..999.0).prop_map(tempo),
        2 => (20.0f64..999.0).prop_map(source_tempo),
        1 => prop::sample::select(vec![WarpScale::Double, WarpScale::Halve]).prop_map(|by| {
            Command::ClipScaleWarp { track: TRACK.into(), scene: at(1), by }
        }),
        1 => any::<bool>().prop_map(enable),
        2 => (frame(), 0.0f64..4.0).prop_map(|(frame, beat)| marker(frame, beat)),
        1 => (1usize..4, frame(), 0.0f64..4.0).prop_map(|(n, frame, beat)| shift(n, frame, beat)),
        1 => (0.02f64..6.0).prop_map(length),
        2 => (frame(), frame()).prop_map(|(a, b)| region(a.min(b), a.max(b) + 1)),
        2 => (0u64..30_000, 1u64..10_000).prop_map(|(a, long)| around(a, a + long)[0].clone()),
        1 => any::<bool>().prop_map(|enabled| Command::ClipSetLoopEnabled {
            track: TRACK.into(),
            scene: at(1),
            enabled,
        }),
        3 => (prop::sample::select(&ClipParam::ALL[..]), 0.0f32..1.0).prop_map(|(param, x)| {
            let own = param.descriptor();
            sound_of(param, own.min + (own.max - own.min) * x)
        }),
        1 => Just(Command::Undo),
    ]
}

proptest! {
    #![proptest_config(aoto_cases::usual(64))]

    /// ブロックの切り方でも、同じ中身の (写しは別に借りた) 計画への取り替えでも、1 ビットも変わらない。止めれば必ず静かになる。
    #[test]
    fn blocks_and_equal_plans_change_nothing(
        steps in prop::collection::vec((deed(), 1usize..9_000), 1..14),
        cuts in prop::collection::vec(1usize..700, 1..6),
    ) {
        let samples = [drums(4_000, 8), noise(8, 40_000)];
        let mut studio = with_clip(sound(44_100, &samples), 2.0);
        studio.run(&[source_tempo(100.0), launch(1)]);
        let (mut whole, mut parts) = (Engine::new(SR), Engine::new(SR));
        let mut cuts = cuts.iter().copied().cycle();
        for (command, frames) in steps {
            let _ = studio.session.dispatch(&command);
            let plan = studio.plan();
            let expected = render(&mut whole, &plan, frames);
            let mut heard = Vec::new();
            while heard.len() < frames {
                let run = cuts.next().unwrap_or(1).min(frames - heard.len());
                heard.extend(render(&mut parts, &studio.plan(), run));
            }
            prop_assert_eq!(&heard, &expected);
            prop_assert!(expected.iter().flatten().all(|x| x.is_finite()));
        }
        studio.run(&[Command::TransportStop]);
        let _ = render(&mut whole, &studio.plan(), 1_000);
        let rest = render(&mut whole, &studio.plan(), 1_000);
        prop_assert!(rest.iter().all(|frame| *frame == [0.0; 2]));
    }
}

/// 1 セントより小さくずれた音は、もとの速さで鳴らすほうに入る。そのときのループの終わりは、ワープを切ったときと同じに鳴る (#551)。
#[test]
fn a_loop_end_read_plainly_lets_no_more_through_than_without_the_warp() {
    let first = Scene {
        gaps: vec![3270, 9307, 11147, 11660, 9938],
        source_bpm: 77.874_554_288_083_16,
        semitones: 0.0,
        cents: -35.900_455,
        region: (0.570_138_066_413_905_2, 0.654_399_999_363_187_5),
        looped: Some((0.118_511_022_765_503_54, 0.345_732_311_533_996_03)),
        fade: 17.859_707,
        steps: vec![
            (362, 218.144_614_256_477_4, Some(Turn::Fine(18.583_338))),
            (5490, 60.0, None),
            (247, 77.874_554_288_083_16, Some(Turn::Fine(17.820_301))),
        ],
        snap: vec![None, None, None],
        blocks: vec![1],
    };
    let second = Scene {
        gaps: vec![2687],
        source_bpm: 60.0,
        semitones: 0.0,
        cents: -0.350_459_5,
        region: (0.0, 1.0),
        looped: Some((0.0, 0.0)),
        fade: 3.245_078_8,
        steps: vec![(2_600, 60.0, None)],
        snap: vec![None],
        blocks: vec![1],
    };
    // 設定の重なりの中に来る打音。
    let third = Scene {
        gaps: vec![4786, 12993, 11303, 7443, 7626],
        source_bpm: 862.654_684_770_795_9,
        semitones: 0.0,
        cents: -0.214_776_38,
        region: (0.836_432_324_582_465_1, 0.913_251_494_881_077_8),
        looped: Some((0.833_858_915_586_632_4, 0.861_870_207_516_974_6)),
        fade: 52.576_706,
        steps: vec![
            (1, 862.654_684_770_795_9, None),
            (3, 862.654_684_770_795_9, None),
        ],
        snap: vec![Some(1), None],
        blocks: vec![1],
    };
    // わずかに高い音: 補間の表が、低い音とは違う。
    let fourth = Scene {
        gaps: vec![5912],
        cents: 0.261_397_12,
        region: (0.0, 0.321_445_784_002_054_65),
        fade: 42.399_426,
        steps: vec![(2_487, 60.0, None)],
        ..second.clone()
    };
    let fifth = Scene {
        gaps: vec![2_600],
        cents: 0.123_221_88,
        fade: 4.396_269,
        steps: vec![(603, 60.0, Some(Turn::Seek(5.351_758_638_526_424)))],
        ..second.clone()
    };
    for scene in [first, second, third, fourth, fifth] {
        if let Err(error) = scene.check() {
            panic!("{error}: {scene:?}");
        }
    }
}

/// まれに落ちた 6 つの場面 (#616)。1 つめは、低い打音の裾の上に、頭出しで消えた次の打音の立ち上がりが重なる。2 つめは、もとの速さで鳴って
/// いる音が、打音の 26 フレーム手前の頭出しで、薄れながら打音を鳴らす。3 つめは、ループの重なりのあるクリップのテンポが、打音の
/// ちょうどのフレームで変わる: 前の音が打音を鳴らし、次の音はそのすぐ後ろから読む。4 つめは、頭出しと
/// 同じフレームの打音が、1 フレーム早く鳴り終えている。5 つめは、もとの速さで鳴っている音が、止めたあとも同じ速さで読み、ループの
/// 終わりの外の音を、ワープを切ったときと同じだけ拾う。6 つめは、もとの速さで鳴るループの 1 フレーム手前に打音があり、重ねるときに
/// 読まれていた。7 つめは、遅くした低い音の、ループの終わりの手前の打音で、つなぎ直しが打音の頭から始まっていた。
#[test]
fn a_hit_that_a_seek_cuts_off_is_still_heard_coming() {
    let low = Scene {
        gaps: vec![5_811, 4_003, 2_840, 11_986],
        source_bpm: 77.977_870_081_506_47,
        semitones: -42.568_928,
        cents: 57.851_963,
        region: (0.0, 1.0),
        looped: Some((0.0, 0.735_933_140_934_296_5)),
        fade: 0.0,
        steps: vec![
            (
                1,
                77.977_870_081_506_47,
                Some(Turn::Seek(3.755_492_005_471_628_3)),
            ),
            (1, 406.642_913_644_222_35, Some(Turn::Gain(0.0))),
            (1, 77.977_870_081_506_47, Some(Turn::Seek(0.0))),
        ],
        snap: vec![Some(0), Some(0), None],
        blocks: vec![1],
    };
    let plain = Scene {
        gaps: vec![12_189, 2_893, 6_437, 13_423],
        source_bpm: 165.012_848_211_910_32,
        semitones: 0.0,
        cents: 0.0,
        looped: None,
        steps: vec![
            (6_819, 165.012_848_211_910_32, None),
            (8_237, 165.012_848_211_910_32, None),
            (27, 165.012_848_211_910_32, Some(Turn::Seek(0.0))),
        ],
        snap: vec![None, None, None],
        ..low.clone()
    };
    let handed = Scene {
        gaps: vec![7_718, 3_890],
        source_bpm: 94.004_540_105_469_87,
        semitones: -37.280_388,
        cents: 0.0,
        looped: Some((0.051_437_097_690_108_936, 0.589_104_074_546_996_8)),
        fade: 51.995_3,
        steps: vec![
            (1, 94.004_540_105_469_87, None),
            (57, 98.664_024_040_894_59, Some(Turn::Gain(0.0))),
        ],
        snap: vec![Some(0), None],
        ..low.clone()
    };
    let early = Scene {
        gaps: vec![7_748],
        source_bpm: 175.920_559_396_786_6,
        steps: vec![
            (
                145,
                199.583_295_117_689_12,
                Some(Turn::Seek(0.376_941_226_561_859_6)),
            ),
            (1, 213.765_318_430_158_06, None),
            (1, 175.920_559_396_786_6, Some(Turn::Seek(0.0))),
        ],
        snap: vec![None, Some(0), None],
        ..plain.clone()
    };
    let stopped = Scene {
        gaps: vec![3_150],
        source_bpm: 60.826_484_370_771_57,
        semitones: 48.0,
        cents: -40.711_746,
        looped: Some((0.0, 0.586_457_537_659_3)),
        fade: 2.266_226_5,
        steps: vec![
            (1, 958.409_169_234_412_8, Some(Turn::Fine(15.832_283))),
            (102, 60.826_484_370_771_57, Some(Turn::Stop)),
        ],
        snap: vec![Some(0), None],
        ..low.clone()
    };
    let before_the_loop = Scene {
        gaps: vec![5_416, 12_026, 7_125, 4_933],
        source_bpm: 60.0,
        semitones: 0.0,
        cents: -19.416_483,
        region: (0.410_946_913_640_250_3, 0.634_425_279_135_425_3),
        looped: Some((0.423_493_611_375_320_1, 0.550_465_101_357_909_8)),
        fade: 4.204_898,
        steps: vec![
            (1_457, 110.898_954_793_199_21, Some(Turn::Fine(19.450_415))),
            (3_076, 60.0, None),
        ],
        snap: vec![None, None],
        ..low.clone()
    };
    let slowed = Scene {
        gaps: vec![3_126, 3_913],
        source_bpm: 158.571_427_663_404_4,
        semitones: -39.422_84,
        cents: -74.430_305,
        region: (0.124_419_726_202_038_84, 0.794_857_597_954_610_8),
        looped: Some((0.589_019_868_212_924_5, 0.765_491_828_098_052_2)),
        fade: 17.985_043,
        steps: vec![
            (1, 158.571_427_663_404_4, None),
            (59, 135.204_110_489_002_32, Some(Turn::Gain(0.0))),
        ],
        snap: vec![Some(0), None],
        ..low.clone()
    };
    for scene in [low, plain, handed, early, stopped, before_the_loop, slowed] {
        if let Err(error) = scene.check() {
            panic!("{error}: {scene:?}");
        }
    }
}
