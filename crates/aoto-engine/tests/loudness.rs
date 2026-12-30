//! 大きさ (LUFS)・大きさの幅・True Peak が、規格の試験信号で、規格の許す幅に入る。
//!
//! 信号は EBU Tech 3341 (2023) の表 1 と Tech 3342 (2023) の表 1 から、ここで作る (実際の番組を使うものと、5.0 チャンネルのものは除く)。

#![cfg(test)]
#![expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss,
    reason = "試験信号の数式: サンプルの番号と時間を行き来する。どれも小さい正の数"
)]

use std::f64::consts::TAU;

use aoto_engine::loudness::{Gated, Loudness, LoudnessMeter};
use proptest::prelude::*;

const RATES: [u32; 5] = [44_100, 48_000, 88_200, 96_000, 192_000];

fn measure(rate: u32, samples: &[f32]) -> Loudness {
    let mut meter = LoudnessMeter::new(rate);
    meter.add(samples);
    meter.finish()
}

/// ピークは見ずに、大きさだけ (長い信号でも速い)。
fn gated(rate: u32, samples: &[f32]) -> Gated {
    let mut own = Gated::new(rate);
    own.add(samples);
    own
}

fn stereo(mono: impl IntoIterator<Item = f64>) -> Vec<f32> {
    mono.into_iter().flat_map(|x| [x as f32; 2]).collect()
}

/// 1 kHz の正弦波を、(秒, dBFS) の順につなぐ。
fn tones(rate: u32, parts: &[(f64, f64)]) -> Vec<f32> {
    let mut at = 0_u32;
    let mut own = Vec::new();
    for (seconds, db) in parts {
        let high = 10.0_f64.powf(db / 20.0);
        for _ in 0..(seconds * f64::from(rate)).round() as usize {
            own.push(high * (TAU * 1_000.0 * f64::from(at) / f64::from(rate)).sin());
            at += 1;
        }
    }
    stereo(own)
}

fn near(own: Option<f64>, told: f64, low: f64, high: f64) -> bool {
    own.is_some_and(|own| own >= told - low && own <= told + high)
}

/// Tech 3341 の 1〜5。
#[test]
fn the_integrated_loudness_of_the_ebu_signals() {
    let cases: [(&[(f64, f64)], f64); 5] = [
        (&[(20.0, -23.0)], -23.0),
        (&[(20.0, -33.0)], -33.0),
        (&[(10.0, -36.0), (60.0, -23.0), (10.0, -36.0)], -23.0),
        (
            &[
                (10.0, -72.0),
                (10.0, -36.0),
                (60.0, -23.0),
                (10.0, -36.0),
                (10.0, -72.0),
            ],
            -23.0,
        ),
        (&[(20.0, -26.0), (20.1, -20.0), (20.0, -26.0)], -23.0),
    ];
    for rate in RATES {
        for (parts, told) in cases {
            let own = gated(rate, &tones(rate, parts)).lufs();
            assert!(near(own, told, 0.1, 0.1), "{rate} {parts:?}: {own:?}");
        }
    }
}

/// Tech 3342 の 1〜4。くり返しても変わらない。
#[test]
fn the_loudness_range_of_the_ebu_signals() {
    let cases: [(&[f64], f64); 4] = [
        (&[-20.0, -30.0], 10.0),
        (&[-20.0, -15.0], 5.0),
        (&[-40.0, -20.0], 20.0),
        (&[-50.0, -35.0, -20.0, -35.0, -50.0], 15.0),
    ];
    for rate in [44_100, 48_000, 96_000] {
        for (levels, told) in cases {
            for times in [1, 2] {
                let parts: Vec<_> = levels.repeat(times).iter().map(|db| (20.0, *db)).collect();
                let own = gated(rate, &tones(rate, &parts)).range_lu();
                assert!(near(own, told, 1.0, 1.0), "{rate} {levels:?}: {own:?}");
            }
        }
    }
}

/// 端を 10 ms でなだらかにした正弦波。`share` はサンプルレートに対する高さ、`phase` は度。
fn tapered(rate: u32, share: f64, high: f64, phase: f64) -> Vec<f32> {
    let edge = f64::from(rate) / 100.0;
    let frames = rate / 2;
    stereo((0..frames).map(|at| {
        let at = f64::from(at);
        let fade = (at / edge).min((f64::from(frames) - at) / edge).min(1.0);
        fade * high * (TAU * share * at + phase.to_radians()).sin()
    }))
}

/// Tech 3341 の 15〜19。
#[test]
fn the_true_peak_of_the_ebu_tones() {
    let cases = [
        (4.0, 0.5, 0.0, -6.0),
        (4.0, 0.5, 45.0, -6.0),
        (6.0, 0.5, 60.0, -6.0),
        (8.0, 0.5, 67.5, -6.0),
        (4.0, 1.41, 45.0, 3.0),
    ];
    for rate in RATES {
        for (part, high, phase, told) in cases {
            let own = measure(rate, &tapered(rate, 1.0 / part, high, phase)).true_peak_db;
            assert!(
                near(own, told, 0.4, 0.2),
                "{rate} fs/{part} {phase}: {own:?}"
            );
        }
    }
}

/// `signal` (4 倍のレート) を、`offset` から 4 つに 1 つ取る。その前に、高いところを切る (長い窓つき sinc)。
fn quartered(signal: &[f64], offset: usize) -> Vec<f64> {
    const HALF: isize = 256;
    let weights: Vec<f64> = (-HALF..=HALF)
        .map(|at| {
            let x = at as f64 * 0.25;
            let sinc = if at == 0 {
                1.0
            } else {
                (TAU / 2.0 * x).sin() / (TAU / 2.0 * x)
            };
            let window = 0.5 + 0.5 * (TAU / 2.0 * at as f64 / (HALF + 1) as f64).cos();
            0.25 * sinc * window
        })
        .collect();
    (offset..signal.len())
        .step_by(4)
        .map(|at| {
            let around = weights.iter().enumerate().map(|(k, weight)| {
                let from = (at + k).checked_sub(HALF as usize);
                from.and_then(|from| signal.get(from))
                    .map_or(0.0, |x| x * weight)
            });
            around.sum()
        })
        .collect()
}

/// Tech 3341 の 20〜23: fs/6 の音の途中に、fs/4 で 2 倍の大きさの 1 周期。4 倍のレートで作り、ずらして取る。
#[test]
fn the_true_peak_of_one_louder_period_between_the_samples() {
    // 4 倍のレートで、fs/6 は 24 サンプル、fs/4 は 16 サンプルで 1 周期。
    let slow = |at: usize| 0.5 * (TAU * at as f64 / 24.0).sin();
    let (before, after) = (24 * 200, 24 * 200);
    let signal: Vec<f64> = (0..before)
        .map(slow)
        .chain((0..16).map(|at| (TAU * f64::from(at) / 16.0).sin()))
        .chain((0..after).map(slow))
        .collect();
    let frames = signal.len() as f64;
    let faded: Vec<f64> = signal
        .iter()
        .enumerate()
        .map(|(at, x)| {
            x * (at as f64 / 960.0)
                .min((frames - at as f64) / 960.0)
                .min(1.0)
        })
        .collect();
    for offset in 0..4 {
        let own = measure(48_000, &stereo(quartered(&faded, offset))).true_peak_db;
        assert!(near(own, 0.0, 0.4, 0.2), "{offset}: {own:?}");
    }
}

/// 短すぎる音と無音は「測れない」。ピークは、短くても測る。
#[test]
fn what_is_too_short_or_silent_has_no_loudness() {
    assert_eq!(measure(48_000, &[]), Loudness::default());
    assert_eq!(measure(48_000, &vec![0.0; 960_000]), Loudness::default());
    let short = measure(48_000, &tones(48_000, &[(0.39, -20.0)]));
    assert_eq!((short.lufs, short.range_lu), (None, None));
    assert!(near(short.true_peak_db, -20.0, 0.1, 0.1), "{short:?}");
    let second = measure(48_000, &tones(48_000, &[(1.0, -20.0)]));
    assert!(
        second.lufs.is_some() && second.range_lu.is_none(),
        "{second:?}"
    );
}

/// 最後のサンプルと、最初のサンプルのまわりも見る。
#[test]
fn the_peak_is_seen_at_both_ends() {
    // fs/4 を 45 度ずらしたもの: どのサンプルも、頂点の 0.707 倍。
    let own: Vec<f32> = stereo([1.0, 1.0, -1.0, -1.0, 1.0, 1.0]);
    for silence in [0, 7, 200] {
        let mut late = vec![0.0; silence * 2];
        late.extend(&own);
        let mut early = own.clone();
        early.extend(vec![0.0; silence * 2]);
        let peaks = [&late, &early].map(|own| measure(48_000, own).true_peak_db);
        assert_eq!(peaks[0], peaks[1]);
        assert!(peaks[0].is_some_and(|db| db > 2.0), "{peaks:?}");
    }
}

/// 乱数の音 (荒く、大きさが途中で変わる)。
fn noise(seed: u64, frames: usize) -> Vec<f32> {
    let mut state = seed | 1;
    let mut own = Vec::with_capacity(frames * 2);
    for at in 0..frames * 2 {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        let x = (state >> 40) as f64 / (1_u64 << 23) as f64 - 1.0;
        let high = [0.9, 0.05, 0.4, 0.0, 0.7][(at / 30_000) % 5];
        own.push((x * high) as f32);
    }
    own
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// どこで切って渡しても、結果は 1 ビットも違わない。
    #[test]
    fn the_pieces_do_not_matter(seed: u64, cuts in prop::collection::vec(1_usize..5_000, 1..40)) {
        let sound = noise(seed, 40_000);
        let mut meter = LoudnessMeter::new(8_000);
        let mut rest = sound.as_slice();
        for cut in cuts.iter().cycle() {
            let (now, later) = rest.split_at((cut * 2).min(rest.len()));
            meter.add(now);
            rest = later;
            if rest.is_empty() {
                break;
            }
        }
        let whole = measure(8_000, &sound);
        prop_assert_eq!(meter.finish(), whole);
        let alone = gated(8_000, &sound);
        prop_assert_eq!((alone.lufs(), alone.range_lu()), (whole.lufs, whole.range_lu));
    }

    /// ゲインを掛けると、どの値もその dB だけ動く (箱の境で数え方が変わりうるので、大きさは箱の幅まで)。
    #[test]
    fn a_gain_moves_the_loudness_and_the_peak_by_itself(seed: u64, gain in -20.0_f64..20.0) {
        let sound = noise(seed, 40_000);
        let factor = 10.0_f64.powf(gain / 20.0);
        let louder: Vec<f32> = sound.iter().map(|x| (f64::from(*x) * factor) as f32).collect();
        let (before, after) = (measure(8_000, &sound), measure(8_000, &louder));
        let moved = |a: Option<f64>, b: Option<f64>| b.unwrap() - a.unwrap();
        prop_assert!((moved(before.lufs, after.lufs) - gain).abs() < 0.02);
        prop_assert!((moved(before.true_peak_db, after.true_peak_db) - gain).abs() < 1e-4);
        prop_assert!(moved(before.range_lu, after.range_lu).abs() < 0.1);
    }
}

/// `sound` (片側) の頂点を、`finer` 倍に細かく、前後 `half` サンプルずつで補って探す。前とあとは無音。
fn fine_peak(sound: &[f64], finer: usize, half: usize) -> f64 {
    let silence = vec![0.0; half * 2];
    let sound = [&silence, sound, &silence].concat();
    let mut peak = sound.iter().fold(0.0_f64, |most, x| most.max(x.abs()));
    for step in 1..finer {
        let share = step as f64 / finer as f64;
        let weights: Vec<f64> = (0..half * 2)
            .map(|at| {
                let x = at as f64 - (half as f64 - 1.0) - share;
                let window = 0.5 + 0.5 * (TAU / 2.0 * x / half as f64).cos();
                window * (TAU / 2.0 * x).sin() / (TAU / 2.0 * x)
            })
            .collect();
        for around in sound.windows(half * 2) {
            let own: f64 = around
                .iter()
                .zip(&weights)
                .map(|(x, weight)| x * weight)
                .sum();
            peak = peak.max(own.abs());
        }
    }
    peak
}

/// 荒い音での True Peak の外れ (docs/architecture.md に書いた数)。はるかに細かい補い (64 倍・前後 512 サンプル) と比べる。
#[test]
fn the_error_of_the_true_peak_on_harsh_sounds_is_small() {
    const FRAMES: usize = 6_000;
    let square = |hz: f64| -> Vec<f64> {
        (0..FRAMES)
            .map(|at| (TAU * hz * at as f64 / 48_000.0 + 0.1).sin().signum())
            .collect()
    };
    let clipped = |seed: u64, drive: f64| -> Vec<f64> {
        let own = noise(seed, FRAMES);
        own.iter()
            .step_by(2)
            .map(|x| (f64::from(*x) * drive).clamp(-1.0, 1.0))
            .collect()
    };
    let mut sounds: Vec<(String, Vec<f64>)> = [55.0, 441.0, 1_234.5, 5_678.9, 11_111.0]
        .map(|hz| (format!("square {hz}"), square(hz)))
        .into();
    for (seed, drive) in [(1, 1.0), (2, 4.0), (3, 30.0), (4, 1_000.0)] {
        sounds.push((format!("noise x{drive}"), clipped(seed, drive)));
    }
    let (mut low, mut high) = (0.0_f64, 0.0_f64);
    for (name, sound) in sounds {
        let told = 20.0 * fine_peak(&sound, 64, 512).log10();
        let own = measure(48_000, &stereo(sound.iter().copied()))
            .true_peak_db
            .unwrap();
        let sample = 20.0
            * sound
                .iter()
                .fold(0.0_f64, |most, x| most.max(x.abs()))
                .log10();
        println!(
            "{name}: sample {sample:.2}, fine {told:.2}, own {own:.2}, off {:+.2}",
            own - told
        );
        (low, high) = (low.min(own - told), high.max(own - told));
    }
    println!("off by {low:+.3} to {high:+.3} dB");
    assert!(low > -1.0 && high < 0.1, "{low} {high}");
}
