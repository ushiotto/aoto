//! どんな音からでも波形を切る ([`Cutter`])。確かめる側は、正弦波の和だけを使い、切る側の FFT は使わない。

#![cfg(test)]

use std::f64::consts::TAU;
use std::ops::Range;

use aoto_core::SampleRate;
use aoto_pcm::table::WAVETABLE_SIZE;
use aoto_pcm::{CutError, Cutter, Cutting, CycleLength, Loader, OwnCycle, Pcm};
use proptest::prelude::*;

const RATE: u32 = 44_100;
/// 2 秒。
const FRAMES: usize = 88_200;

fn sound_at(rate: u32, samples: &[f64]) -> Pcm {
    let rate = SampleRate::new(rate).expect("rate");
    let mut loader = Loader::new(samples.len() as u64, 1, rate).expect("room");
    loader.push(samples);
    loader.finish().expect("complete")
}

fn sound(samples: &[f64]) -> Pcm {
    sound_at(RATE, samples)
}

const fn by(length: CycleLength, waves: usize, fade: f64) -> Cutting {
    Cutting {
        length,
        waves,
        fade,
    }
}

const fn pitch(waves: usize) -> Cutting {
    by(CycleLength::Pitch, waves, Cutting::FADE)
}

fn cut(sound: &Pcm, cutting: Cutting) -> Vec<OwnCycle> {
    let cutter = Cutter::new(sound, 0..sound.frames(), cutting).expect("a sound to cut");
    cutter.collect()
}

/// 毎回同じ乱数 (0 以上 1 未満)。
fn random(seed: u64) -> impl FnMut() -> f64 {
    let mut state = seed;
    move || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        f64::from(u32::try_from(state >> 40).expect("24 bits")) / f64::from(1_u32 << 24)
    }
}

fn noise() -> Vec<f64> {
    let mut random = random(0x9E37_79B9_7F4A_7C15);
    // 12 個の和は、ほとんど正規分布。
    let mut one = move || (0..12).map(|_| random()).sum::<f64>() - 6.0;
    (0..FRAMES).map(|_| 0.3 * one()).collect()
}

/// 倍音ごとの、大きさと位相。
type Wave = Vec<(f64, f64)>;

fn waves(count: usize) -> Vec<Wave> {
    let mut random = random(77);
    let mut wave = || {
        let harmonics = 1..=20_u32;
        harmonics
            .map(|n| ((0.2 + 0.8 * random()) / f64::from(n), TAU * random()))
            .collect()
    };
    (0..count).map(|_| wave()).collect()
}

fn value(wave: &Wave, phase: f64) -> f64 {
    let harmonics = wave.iter().enumerate();
    harmonics
        .map(|(n, (size, at))| size * (TAU * (n + 1) as f64 * phase + at).sin())
        .sum()
}

/// 位置 `place` (0〜1) の、隣り合う波形を混ぜたもの。
fn mixed(table: &[Wave], place: f64, phase: f64) -> f64 {
    let along = place * (table.len() - 1) as f64;
    let first = (0..table.len() - 1).rfind(|at| *at as f64 <= along);
    let first = first.expect("a place in the table");
    let share = along - first as f64;
    value(&table[first], phase) * (1.0 - share) + value(&table[first + 1], phase) * share
}

/// 表を、頭から終わりまで位置を動かしながら、高さ `hz(秒)` で鳴らしたもの。
fn played(table: &[Wave], hz: impl Fn(f64) -> f64) -> Vec<f64> {
    let mut phase = 0.0;
    let one = |at: usize| {
        let heard = mixed(table, at as f64 / FRAMES as f64, phase);
        phase += hz(at as f64 / f64::from(RATE)) / f64::from(RATE);
        heard
    };
    (0..FRAMES).map(one).collect()
}

fn kick() -> Vec<f64> {
    let mut phase = 0.0;
    let one = |at: usize| {
        let time = at as f64 / f64::from(RATE);
        phase += (45.0 + 105.0 * (-12.0 * time).exp()) / f64::from(RATE);
        (TAU * phase).sin() * (-4.0 * time).exp()
    };
    (0..FRAMES).map(one).collect()
}

/// 波形の `harmonic` 番めの倍音 (cos と sin の大きさ)。
fn harmonic(wave: &[f32], harmonic: usize) -> [f64; 2] {
    let turn = |at: usize| {
        let phase = (at * harmonic % wave.len()) as f64 / wave.len() as f64;
        (TAU * phase).sin_cos()
    };
    let sum = wave.iter().enumerate().fold([0.0; 2], |[re, im], (at, x)| {
        let (sin, cos) = turn(at);
        [re + f64::from(*x) * cos, im + f64::from(*x) * sin]
    });
    sum.map(|part| part * 2.0 / wave.len() as f64)
}

fn power(wave: &[f32]) -> f64 {
    let mean = wave.iter().map(|x| f64::from(*x)).sum::<f64>() / wave.len() as f64;
    let sum = wave.iter().map(|x| (f64::from(*x) - mean).powi(2));
    sum.sum::<f64>() / wave.len() as f64
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "音声ファイルと同じ 32-bit に丸める"
)]
const fn rounded(value: f64) -> f32 {
    value as f32
}

fn db(ratio: f64) -> f64 {
    10.0 * ratio.max(1e-30).log10()
}

fn median(mut values: Vec<f64>) -> f64 {
    values.sort_by(f64::total_cmp);
    values[values.len() / 2]
}

/// `own` と、もとの表の同じ位置の波形との違い (dB)。頭の位置は、いちばん合うところ。
fn error_db(own: &OwnCycle, table: &[Wave]) -> f64 {
    let place = (own.start + own.frames / 2) as f64 / FRAMES as f64;
    let whole: Vec<f64> = (0..256)
        .map(|at| mixed(table, place, f64::from(at) / 256.0))
        .collect();
    let truth: Vec<f32> = whole.iter().map(|x| rounded(*x)).collect();
    let harmonics: Vec<_> = (1..=40)
        .map(|n| (n as f64, harmonic(&own.wave, n), harmonic(&truth, n)))
        .collect();
    let error = |turn: f64| -> f64 {
        let each = harmonics.iter().map(|(n, [re, im], [cos, sin])| {
            let (s, c) = (TAU * n * turn).sin_cos();
            (re - (cos * c + sin * s)).powi(2) + (im - (sin * c - cos * s)).powi(2)
        });
        each.sum()
    };
    let mut best = (0..512)
        .map(|at| f64::from(at) / 512.0)
        .min_by(|a, b| error(*a).total_cmp(&error(*b)))
        .expect("a turn");
    let mut step = 1.0 / 512.0;
    while step > 1e-6 {
        for turn in [best - step, best + step] {
            if error(turn) < error(best) {
                best = turn;
            }
        }
        step *= 0.6;
    }
    let size: f64 = harmonics.iter().map(|(_, _, [c, s])| c * c + s * s).sum();
    db(error(best) / size)
}

#[test]
fn a_sound_made_from_a_table_gives_the_table_back() {
    let table = waves(4);
    // 高いほど、整数でない周期の端数が大きい割合になる。
    for (hz, most, worst) in [
        (55.1, -35.0, -30.0),
        (110.3, -35.0, -30.0),
        (441.7, -30.0, -25.0),
    ] {
        let sound = sound(&played(&table, |_| hz));
        let own = cut(&sound, pitch(24));
        assert_eq!(own.len(), 24);
        for cycle in &own {
            let error = cycle.frames as f64 - f64::from(RATE) / hz;
            assert!(error.abs() <= 1.0, "{hz} Hz: {error}");
        }
        let errors: Vec<f64> = own.iter().map(|own| error_db(own, &table)).collect();
        let last = errors.iter().copied().fold(f64::MIN, f64::max);
        println!(
            "{hz} Hz: {:.1} dB, worst {last:.1} dB",
            median(errors.clone())
        );
        assert!(median(errors) < most && last < worst, "{hz} Hz");
    }
}

/// もう長さの合っている表は、そのまま戻る (直流も、1 を超える値も)。
#[test]
fn a_file_that_is_a_table_already_comes_back_to_the_bit() {
    let samples: Vec<f64> = noise()[..WAVETABLE_SIZE * 5]
        .iter()
        .map(|x| x * 4.0 + 0.5)
        .collect();
    let sound = sound(&samples);
    let own = cut(&sound, by(CycleLength::Frames(WAVETABLE_SIZE), 5, 0.0));
    let starts: Vec<usize> = own.iter().map(|own| own.start / WAVETABLE_SIZE).collect();
    assert_eq!(starts, [0, 1, 2, 3, 4]);
    let back: Vec<u32> = own
        .iter()
        .flat_map(|own| &own.wave)
        .map(|x| x.to_bits())
        .collect();
    let told: Vec<u32> = samples.iter().map(|x| rounded(*x).to_bits()).collect();
    assert!(back.iter().eq(&told), "同じビット");
}

/// 左右は平均する: 表の読み込みと同じ。
#[test]
fn both_sides_of_a_stereo_sound_are_heard() {
    let samples = noise();
    let sides = samples.as_chunks::<2>().0;
    let rate = SampleRate::new(RATE).expect("rate");
    let mut loader = Loader::new(sides.len() as u64, 2, rate).expect("room");
    loader.push(&samples);
    let both = loader.finish().expect("complete");
    let middle: Vec<f64> = sides.iter().map(|[l, r]| f64::midpoint(*l, *r)).collect();
    let cutting = by(CycleLength::Frames(WAVETABLE_SIZE), 4, 0.0);
    for (own, middle) in cut(&both, cutting)
        .iter()
        .zip(cut(&sound(&middle), cutting))
    {
        let pairs = own.wave.iter().zip(&middle.wave);
        assert!(pairs.map(|(a, b)| (a - b).abs()).fold(0.0, f32::max) < 1e-6);
    }
}

#[test]
fn a_length_that_is_shorter_or_longer_keeps_the_values_or_the_harmonics() {
    let samples = noise();
    let sound = sound(&samples);
    // 半分の長さなら、1 つおきに、もとの値 (直流は除く)。
    let own = &cut(&sound, by(CycleLength::Frames(1_024), 3, 0.0))[1];
    let part = &samples[own.start..own.start + 1_024];
    let mean = part.iter().sum::<f64>() / 1_024.0;
    for (at, value) in part.iter().enumerate() {
        let error = f64::from(own.wave[at * 2]) - (value - mean);
        assert!(error.abs() < 1e-5, "{at}: {error}");
    }
    // 長ければ、低い倍音は同じで、入らないものは折り返さない。
    let wave = vec![(1.0, 0.0), (0.5, 1.0)];
    let long: Vec<f64> = (0..8_192)
        .map(|at| {
            value(&wave, f64::from(at) / 8_192.0) + (TAU * 3_000.0 * f64::from(at) / 8_192.0).sin()
        })
        .collect();
    let sound = self::sound(&long);
    let own = &cut(&sound, by(CycleLength::Frames(8_192), 1, 0.0))[0];
    for (at, heard) in own.wave.iter().enumerate() {
        let error = f64::from(*heard) - value(&wave, at as f64 / WAVETABLE_SIZE as f64);
        assert!(error.abs() < 1e-5, "{at}: {error}");
    }
}

/// もとの音にない、高い倍音。閉じると減る。混ぜるところの外は、変わらない。
#[test]
fn a_joint_is_closed_and_the_rest_of_the_cycle_is_left_alone() {
    // 倍音 60 (1.3 kHz) までの、でたらめな音。
    let mut random = random(5);
    let parts: Vec<(f64, f64)> = (0..200)
        .map(|_| (1_300.0 * random(), TAU * random()))
        .collect();
    let one = |at: usize| -> f64 {
        let time = at as f64 / f64::from(RATE);
        parts
            .iter()
            .map(|(hz, at)| (TAU * hz * time + at).sin())
            .sum::<f64>()
            / 20.0
    };
    let samples: Vec<f64> = (0..30_000).map(one).collect();
    let sound = sound(&samples);
    let of = |fade| cut(&sound, by(CycleLength::Frames(WAVETABLE_SIZE), 12, fade));
    let buzz = |own: &[OwnCycle]| {
        let each = own.iter().map(|own| {
            let low: f64 = (1..=64)
                .map(|n| harmonic(&own.wave, n))
                .map(|[c, s]| f64::midpoint(c * c, s * s))
                .sum();
            db((power(&own.wave) - low).max(0.0) / power(&own.wave))
        });
        median(each.collect())
    };
    let (open, closed) = (of(0.0), of(Cutting::FADE));
    println!("open {:.1} dB, closed {:.1} dB", buzz(&open), buzz(&closed));
    assert!(buzz(&closed) < buzz(&open) - 6.0);
    let faded = WAVETABLE_SIZE / 8;
    let (first, rest) = (&closed[0], &closed[1..]);
    // 頭より前に音がないので、頭の側を混ぜる。
    assert_eq!(first.wave[faded..], open[0].wave[faded..]);
    assert_ne!(first.wave[..faded], open[0].wave[..faded]);
    for (own, open) in rest.iter().zip(&open[1..]) {
        let kept = WAVETABLE_SIZE - faded;
        assert_eq!(own.wave[..kept], open.wave[..kept]);
        // 終わりから頭への 1 歩は、もとの音の 1 歩に近い。
        let step = |at: usize| (samples[at] - samples[at - 1]).abs();
        let near = (own.start - 1..own.start + 2).map(step).fold(0.0, f64::max);
        let joint = f64::from(own.wave[0] - own.wave[WAVETABLE_SIZE - 1]).abs();
        assert!(joint <= near + 0.02, "{joint} {near}");
    }
}

/// 隣の波形との、まん中の大きさ (両方の平均に対する dB)。
fn between(own: &[OwnCycle]) -> Vec<f64> {
    let pairs = own.array_windows::<2>();
    let each = pairs.map(|[a, b]| {
        let middle: Vec<f32> = a
            .wave
            .iter()
            .zip(&b.wave)
            .map(|(a, b)| f32::midpoint(*a, *b))
            .collect();
        db(power(&middle) / f64::midpoint(power(&a.wave), power(&b.wave)))
    });
    each.collect()
}

/// 高さの動く音でも、波形の頭がそろうので、位置を動かしても、途中で打ち消し合わない。
#[test]
fn waves_of_a_gliding_sound_do_not_cancel_between_each_other() {
    let steady = vec![waves(1).remove(0); 2];
    let glide = played(&steady, |time| 60.0 * 4.0_f64.powf(time / 2.0));
    let wobble = played(&steady, |time| {
        220.0 * (1.0 + 0.03 * (TAU * 5.0 * time).sin())
    });
    for (name, samples) in [("glide", glide), ("wobble", wobble), ("kick", kick())] {
        let own = cut(&sound(&samples), pitch(32));
        assert!(own.iter().all(|own| !own.is_unpitched()), "{name}");
        let least = between(&own).into_iter().fold(f64::MAX, f64::min);
        println!("{name}: {least:.2} dB");
        assert!(least > -0.5, "{name}: {least}");
    }
}

#[test]
fn the_period_is_the_shortest_that_fits_and_noise_has_none() {
    // 基音のない音でも、2 倍や半分の長さと取り違えない。
    let hollow = vec![vec![(0.0, 0.0), (1.0, 0.0), (0.7, 1.0), (0.5, 2.0), (0.4, 1.0)]; 2];
    for rate in [RATE, 96_000] {
        let one = |at: u32| value(&hollow[0], f64::from(at) * 150.0 / f64::from(rate));
        let samples: Vec<f64> = (0..rate).map(one).collect();
        for own in cut(&sound_at(rate, &samples), pitch(9)) {
            assert!(
                own.frames.abs_diff(rate as usize / 150) <= 1,
                "{}",
                own.frames
            );
            assert!(own.clearness.is_some_and(|clearness| clearness > 0.99));
        }
    }
    let own = cut(&sound(&noise()), pitch(32));
    assert!(own
        .iter()
        .all(|own| own.is_unpitched() && own.frames == WAVETABLE_SIZE));
    // 長さを決めて頼めば、高さは見ない。
    let own = cut(&sound(&noise()), by(CycleLength::Frames(300), 2, 0.0));
    assert!(own
        .iter()
        .all(|own| own.clearness.is_none() && !own.is_unpitched()));
}

/// 前にも後ろにも音がなければ、つなぎ目は開いたままで、そうと分かる。
#[test]
fn a_joint_that_stays_open_is_told() {
    let samples = noise();
    let of = |frames: usize, fade| {
        let own = cut(
            &sound(&samples[..frames]),
            by(CycleLength::Frames(800), 1, fade),
        );
        own.into_iter().next().expect("one wave")
    };
    let (open, short) = (of(800, 0.0), of(899, Cutting::FADE));
    assert!(!open.closed && !short.closed);
    assert_eq!(short.wave, open.wave, "半端には混ぜない");
    let enough = of(900, Cutting::FADE);
    assert!(enough.closed && enough.wave != open.wave);
}

#[test]
fn what_cannot_be_cut_is_refused_with_its_numbers() {
    let sound = sound(&noise()[..1_000]);
    let fixed = |frames| by(CycleLength::Frames(frames), 4, 0.0);
    let refused = |range: Range<usize>, cutting| Cutter::new(&sound, range, cutting).err();
    let all = 0..1_000;
    assert_eq!(
        refused(all.clone(), pitch(0)),
        Some(CutError::Waves { found: 0 })
    );
    assert_eq!(
        refused(all.clone(), pitch(257)),
        Some(CutError::Waves { found: 257 })
    );
    assert_eq!(
        refused(all.clone(), fixed(1)),
        Some(CutError::Length { found: 1 })
    );
    assert_eq!(
        refused(all.clone(), fixed(8_193)),
        Some(CutError::Length { found: 8_193 })
    );
    let short = CutError::Short {
        frames: 1_000,
        needed: 1_001,
    };
    assert_eq!(refused(0..5_000, fixed(1_001)), Some(short));
    assert_eq!(refused(0..5_000, fixed(1_000)), None);
    let outside = CutError::Short {
        frames: 0,
        needed: 2,
    };
    assert_eq!(refused(3_000..4_000, pitch(1)), Some(outside));
    for fade in [-0.1, 1.1] {
        let own = refused(all.clone(), by(CycleLength::Pitch, 1, fade));
        assert_eq!(own, Some(CutError::Fade { found: fade }));
    }
    assert!(matches!(
        refused(all, by(CycleLength::Pitch, 1, f64::NAN)),
        Some(CutError::Fade { .. })
    ));
    // 直流だけの音は、表では無音。
    let flat = self::sound(&vec![0.5; 3_000]);
    assert_eq!(
        Cutter::new(&flat, 0..3_000, pitch(1)).err(),
        Some(CutError::Silent)
    );
}

fn lengths() -> impl Strategy<Value = CycleLength> {
    prop_oneof![
        Just(CycleLength::Pitch),
        (2..=600_usize).prop_map(CycleLength::Frames),
        Just(CycleLength::Frames(WAVETABLE_SIZE)),
    ]
}

proptest! {
    #![proptest_config(aoto_cases::usual(64))]

    /// 頼んだ数だけ切れて、どれも範囲の中にあり、有限で、もう 1 度切っても同じ。
    #[test]
    fn every_cut_lies_in_the_range_and_is_finite(
        seed in 1..u64::MAX,
        hz in 20.0..3_000.0_f64,
        share in 0.0..1.0_f64,
        frames in 2..6_000_usize,
        ends in (0..=1_000_usize, 0..=1_000_usize),
        length in lengths(),
        waves in 1..40_usize,
        fade in 0.0..=1.0_f64,
    ) {
        let mut random = random(seed);
        let one = |at: usize| {
            let tone = (TAU * hz * at as f64 / f64::from(RATE)).sin();
            tone * share + (random() - 0.5) * (1.0 - share)
        };
        let samples: Vec<f64> = (0..frames).map(one).collect();
        let sound = sound(&samples);
        let at = |share: usize| share * frames / 1_000;
        let range = at(ends.0.min(ends.1))..at(ends.0.max(ends.1));
        let cutting = by(length, waves, fade);
        let Ok(cutter) = Cutter::new(&sound, range.clone(), cutting) else {
            return Ok(());
        };
        prop_assert_eq!(cutter.len(), waves);
        let own: Vec<OwnCycle> = cutter.collect();
        prop_assert_eq!(own.len(), waves);
        for own in &own {
            prop_assert!(own.start >= range.start && own.start + own.frames <= range.end, "{:?} {}+{}", range, own.start, own.frames);
            prop_assert!(own.frames >= 2);
            prop_assert_eq!(own.wave.len(), WAVETABLE_SIZE);
            prop_assert!(own.wave.iter().all(|x| x.is_finite()));
            prop_assert!(own.clearness.is_none_or(|clearness| (0.0..=1.0).contains(&clearness)));
        }
        let again: Vec<OwnCycle> = Cutter::new(&sound, range, cutting).expect("the same").collect();
        prop_assert!(own == again);
    }
}
