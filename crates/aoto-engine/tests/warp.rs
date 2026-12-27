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

#[expect(dead_code, reason = "ここでは、サンプラーの音源は鳴らさない")]
mod sampler_support;

use std::f64::consts::TAU;

use aoto_core::{ClipParam, ClipRef, Command, SongPosition, WarpScale};
use aoto_engine::plan::RenderPlan;
use aoto_engine::Engine;
use aoto_pcm::Pcm;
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

#[test]
fn a_chord_keeps_its_level_and_most_of_its_purity() {
    let partials = [220.0, 277.18, 329.63, 440.0];
    let mut chord = vec![0.0; 192_000];
    for hz in partials {
        for (sum, x) in chord.iter_mut().zip(tone(hz, 0.2, 192_000)) {
            *sum += x;
        }
    }
    let (_, original) = beside(&chord, &partials);
    for ratio in RATIOS {
        let (rest, heard) = beside(&stretched(&chord, ratio, &[]), &partials);
        let level = decibels(heard / original);
        println!("chord {ratio}: level {level:.2} dB, beside {rest:.1} dB");
        assert!(level.abs() <= 0.3, "{ratio}: {level:.2} dB");
        assert!(rest <= -24.0, "{ratio}: まわり {rest:.1} dB");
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
        assert!(
            most < 1e-3 || (out[0] > 0.4 && most < 0.51),
            "{bpm}: {most}"
        );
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
        scene: at(1),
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
    #![proptest_config(ProptestConfig::with_cases(64))]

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
