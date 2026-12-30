//! オシレーター・雑音・フィルターが、約束した音になっていることを数値で確かめる。
//!
//! 落ちたら: 出ているメッセージの測定値と上限を見比べる。上限はここの定数で、PR の「検証」に載せた測定値に
//! 余裕を足したもの。音を意図して変えたのなら、測り直して定数を直す。

#![cfg(test)]

mod synth_support;

use aoto_engine::synth::group::{Feed, Group, Memory, Shape, MAX_FILTER_HZ, MIN_FILTER_HZ};
use aoto_engine::synth::noise::WhiteNoise;
use aoto_engine::synth::osc::{Oscillator, Waveform};
use aoto_engine::synth::pitch_to_hz;
use aoto_engine::synth::wavetable::{
    Steps, Wavetable, WavetableError, MAX_WAVETABLE_FRAMES, WAVETABLE_SIZE,
};
use synth_support::{cents_between, db, fundamental_near, power_spectrum, rms, whole, SR};

/// 表を、位相を足し込みながら読む。
#[derive(Default)]
struct WavetableOsc {
    phase: f64,
}

impl WavetableOsc {
    fn tick(&mut self, table: &Wavetable, increment: f64, position: f64) -> f64 {
        let out = table
            .reader(Steps::of(increment))
            .read(position, self.phase, 0.0);
        self.phase = (self.phase + increment).fract();
        out
    }
}

/// `amplitude(frame, harmonic)` をサイン成分の振幅にした表。
fn of_harmonics(frames: usize, amplitude: impl Fn(usize, usize) -> f64) -> Wavetable {
    let mut waves = vec![0.0; frames * WAVETABLE_SIZE];
    for (frame, wave) in waves.chunks_mut(WAVETABLE_SIZE).enumerate() {
        for k in 1..WAVETABLE_SIZE / 2 {
            let own = amplitude(frame, k);
            for (at, value) in wave.iter_mut().enumerate().filter(|_| own != 0.0) {
                let phase = (k * at % WAVETABLE_SIZE) as f64 / WAVETABLE_SIZE as f64;
                *value += own * (std::f64::consts::TAU * phase).sin();
            }
        }
    }
    Wavetable::from_frames(&waves).expect("waves")
}

/// サイン → 三角 → ノコギリ → 矩形。どの波形も、基音の向きがそろっている。
fn basic_shapes() -> Wavetable {
    of_harmonics(4, |frame, harmonic| {
        let k = harmonic as f64;
        let odd = harmonic % 2 == 1;
        match frame {
            0 => f64::from(u8::from(harmonic == 1)),
            1 if odd => {
                let sign = if harmonic % 4 == 1 { 1.0 } else { -1.0 };
                sign * 8.0 / (std::f64::consts::PI * k).powi(2)
            }
            2 => std::f64::consts::FRAC_2_PI / k,
            3 if odd => 2.0 * std::f64::consts::FRAC_2_PI / k,
            _ => 0.0,
        }
    })
}

const SHAPES: [Waveform; 4] = [
    Waveform::Sine,
    Waveform::Saw,
    Waveform::Square,
    Waveform::Triangle,
];

/// 測った基音と、鳴らした音程のずれの上限 (セント)。
const PITCH_TOLERANCE_CENTS: f64 = 0.1;
const PITCHES: [f64; 5] = [21.0, 45.0, 69.0, 93.0, 108.0];

/// 折り返し雑音を測る長さと、基音の bin。bin が奇数なので、折り返した成分は倍音の bin に重ならない。
const ALIAS_FRAMES: usize = 16_384;
/// 4004.9 Hz (ピアノの最高音のあたり)。
const ALIAS_BIN: usize = 1367;

/// `PolyBLEP` のオシレーター (パルス幅 0.5) を 4 kHz で鳴らしたときの、折り返した成分の上限 (基音比 dB)。
/// 1 つめは全帯域でいちばん強い成分、2 つめは基音より低い (音程として聞こえやすい) 成分。
const BLEP_ALIAS_DB: [(Waveform, f64, f64); 3] = [
    (Waveform::Saw, -20.0, -55.0),
    (Waveform::Square, -24.0, -55.0),
    (Waveform::Triangle, -40.0, -80.0),
];
/// 段差をならさないノコギリ波と比べて、いちばん強い折り返しが何 dB 下がるか。
const BLEP_GAIN_OVER_NAIVE_DB: f64 = 6.0;
/// ウェーブテーブルを 4 kHz で鳴らしたときの、折り返した成分の上限 (基音比 dB)。
const WAVETABLE_ALIAS_DB: f64 = -90.0;

#[test]
fn every_oscillator_plays_the_pitch_it_is_asked_for() {
    let table = basic_shapes();
    let mut worst = 0.0f64;
    let mut check = |name: &str, pitch: f64, signal: &[f64]| {
        let hz = pitch_to_hz(pitch);
        let cents = cents_between(fundamental_near(signal, hz, 50.0), hz);
        worst = worst.max(cents.abs());
        assert!(
            cents.abs() <= PITCH_TOLERANCE_CENTS,
            "{name} at pitch {pitch} is {cents} cents off"
        );
    };
    for pitch in PITCHES {
        let increment = pitch_to_hz(pitch) / SR;
        for shape in SHAPES {
            let mut osc = Oscillator::new();
            let signal: Vec<f64> = (0..32_768)
                .map(|_| osc.tick(shape, increment, 0.3))
                .collect();
            check(&format!("{shape:?}"), pitch, &signal);
        }
        for position in [0.0, 0.5, 1.0] {
            let mut osc = WavetableOsc::default();
            let signal: Vec<f64> = (0..32_768)
                .map(|_| osc.tick(&table, increment, position))
                .collect();
            check(&format!("wavetable at {position}"), pitch, &signal);
        }
    }
    println!("pitch: worst error {worst:.6} cents");
}

/// 倍音でない成分のうち、いちばん強いもの (全帯域 / 基音より下) の基音比 (dB)。
fn alias_db(signal: &[f64]) -> (f64, f64) {
    let power = power_spectrum(signal);
    let fundamental = power[ALIAS_BIN];
    let strongest = |bins: &[f64]| {
        bins.iter()
            .enumerate()
            .filter(|(k, _)| k % ALIAS_BIN != 0)
            .fold(0.0f64, |m, (_, p)| m.max(*p))
    };
    (
        db(strongest(&power) / fundamental),
        db(strongest(&power[..ALIAS_BIN]) / fundamental),
    )
}

#[test]
fn aliasing_at_a_high_pitch_stays_below_the_stated_bound() {
    let increment = ALIAS_BIN as f64 / ALIAS_FRAMES as f64;
    let mut phase = 0.0f64;
    let naive: Vec<f64> = (0..ALIAS_FRAMES)
        .map(|_| {
            let out = 2.0 * phase - 1.0;
            phase = (phase + increment).fract();
            out
        })
        .collect();
    let (naive_all, naive_below) = alias_db(&naive);
    println!(
        "alias at {:.1} Hz, naive saw: {naive_all:.1} dB / below f0 {naive_below:.1} dB",
        increment * SR
    );

    for (shape, bound_all, bound_below) in BLEP_ALIAS_DB {
        let mut osc = Oscillator::new();
        let signal: Vec<f64> = (0..ALIAS_FRAMES)
            .map(|_| osc.tick(shape, increment, 0.5))
            .collect();
        let (all, below) = alias_db(&signal);
        println!("alias {shape:?}: {all:.1} dB / below f0 {below:.1} dB");
        assert!(all <= bound_all, "{shape:?}: {all} dB > {bound_all} dB");
        assert!(
            below <= bound_below,
            "{shape:?} below the fundamental: {below} dB > {bound_below} dB"
        );
        if shape == Waveform::Saw {
            assert!(
                all <= naive_all - BLEP_GAIN_OVER_NAIVE_DB,
                "PolyBLEP saw ({all} dB) is not clearly better than the naive saw ({naive_all} dB)"
            );
        }
    }

    let table = basic_shapes();
    for position in [0.0, 0.4, 2.0 / 3.0, 1.0] {
        let mut osc = WavetableOsc::default();
        let signal: Vec<f64> = (0..ALIAS_FRAMES)
            .map(|_| osc.tick(&table, increment, position))
            .collect();
        let (all, _) = alias_db(&signal);
        println!("alias wavetable at {position:.2}: {all:.1} dB");
        assert!(
            all <= WAVETABLE_ALIAS_DB,
            "wavetable at {position}: {all} dB > {WAVETABLE_ALIAS_DB} dB"
        );
    }
}

#[test]
fn a_narrow_pulse_and_a_skewed_triangle_stay_bounded_and_centred() {
    for pitch in [21.0, 69.0, 120.0] {
        let increment = pitch_to_hz(pitch) / SR;
        for width in [0.0, 0.01, 0.25, 0.5, 0.9, 0.99, 1.0] {
            for shape in [Waveform::Square, Waveform::Triangle] {
                let mut osc = Oscillator::new();
                let signal: Vec<f64> = (0..48_000)
                    .map(|_| osc.tick(shape, increment, width))
                    .collect();
                let peak = signal.iter().fold(0.0f64, |m, x| m.max(x.abs()));
                let mean = signal.iter().sum::<f64>() / signal.len() as f64;
                assert!(
                    peak <= 2.5,
                    "{shape:?} width {width} pitch {pitch}: peak {peak}"
                );
                assert!(
                    mean.abs() < 0.02,
                    "{shape:?} width {width} pitch {pitch}: mean {mean}"
                );
            }
        }
    }
}

/// 音程を毎フレームでたらめに動かしても、サイン波の隣り合うサンプルの差は「いちばん速い位相の進み」ぶんを超えない
/// (位相が飛ばない)。経過時間から位相を計算し直す方式だと、音程が変わった瞬間に波形が飛ぶ。
#[test]
fn phase_stays_continuous_while_the_pitch_moves() {
    let max_increment = pitch_to_hz(96.0) / SR;
    let bound = std::f64::consts::TAU * max_increment * 1.001;
    let mut noise = WhiteNoise::new(7);
    let mut pitch = || 60.0 + 36.0 * noise.tick();
    let table = of_harmonics(1, |_, harmonic| f64::from(u8::from(harmonic == 1)));

    let mut osc = Oscillator::new();
    let mut wavetable = WavetableOsc::default();
    let mut previous = (0.0, 0.0);
    let mut worst = 0.0f64;
    for _ in 0..48_000 {
        let increment = pitch_to_hz(pitch()) / SR;
        let now = (
            osc.tick(Waveform::Sine, increment, 0.5),
            wavetable.tick(&table, increment, 0.0),
        );
        worst = worst
            .max((now.0 - previous.0).abs())
            .max((now.1 - previous.1).abs());
        previous = now;
    }
    assert!(
        worst <= bound,
        "oscillator jumped by {worst} (bound {bound})"
    );
}

/// 1 オクターブごとの帯域のパワー (dB)。100 Hz から 12.8 kHz まで。
fn octave_bands(signal: &[f64]) -> Vec<f64> {
    let power = power_spectrum(signal);
    let hz_per_bin = SR / signal.len() as f64;
    (0..7)
        .map(|octave| {
            let low = 100.0 * f64::from(1 << octave);
            let (a, b) = (whole(low / hz_per_bin), whole(2.0 * low / hz_per_bin));
            db(power[a..b].iter().sum())
        })
        .collect()
}

#[test]
fn white_noise_is_flat() {
    let mut white = WhiteNoise::new(1);
    let white: Vec<f64> = (0..1 << 17).map(|_| white.tick()).collect();

    let mean = white.iter().sum::<f64>() / white.len() as f64;
    assert!(mean.abs() < 0.01, "white mean {mean}");
    assert!(white.iter().all(|x| (-1.0..1.0).contains(x)));
    // 一様な分布の RMS は 1 / sqrt(3)。
    assert!((rms(&white) - 3f64.sqrt().recip()).abs() < 0.01);
    // 帯域の幅がオクターブごとに倍になるので、白色雑音は 1 オクターブで 3 dB 上がる。
    let white_bands = octave_bands(&white);
    println!("white octave bands: {white_bands:.1?}");
    for pair in white_bands.windows(2) {
        assert!(
            (pair[1] - pair[0] - 3.01).abs() < 1.0,
            "white: {white_bands:?}"
        );
    }
}

#[test]
fn noise_depends_only_on_its_seed() {
    let run = |seed| {
        let mut white = WhiteNoise::new(seed);
        (0..1000).map(|_| white.tick()).collect::<Vec<_>>()
    };
    assert_eq!(run(3), run(3));
    assert_ne!(run(3), run(4));
}

#[test]
fn wavetable_rejects_malformed_frames() {
    assert_eq!(Wavetable::from_frames(&[]), Err(WavetableError::Empty));
    assert_eq!(
        Wavetable::from_frames(&vec![0.0; WAVETABLE_SIZE + 1]),
        Err(WavetableError::PartialFrame {
            len: WAVETABLE_SIZE + 1
        })
    );
    assert_eq!(
        Wavetable::from_frames(&vec![0.0; WAVETABLE_SIZE * (MAX_WAVETABLE_FRAMES + 1)]),
        Err(WavetableError::TooManyFrames {
            frames: MAX_WAVETABLE_FRAMES + 1
        })
    );
    let mut frame = vec![0.0; WAVETABLE_SIZE];
    frame[5] = f64::NAN;
    assert_eq!(
        Wavetable::from_frames(&frame),
        Err(WavetableError::NotFinite)
    );
}

#[test]
fn wavetable_reproduces_its_frames_and_morphs_between_them() {
    // 時間波形から作った表は、低い音ではその波形そのものを返す (直流は除く)。
    let shape = |phase: f64| {
        (std::f64::consts::TAU * phase).sin() * 0.6
            + (std::f64::consts::TAU * 3.0 * phase).cos() * 0.3
    };
    let frames: Vec<f64> = (0..WAVETABLE_SIZE)
        .map(|i| shape(i as f64 / WAVETABLE_SIZE as f64) + 0.25)
        .chain((0..WAVETABLE_SIZE).map(|_| 0.0))
        .collect();
    let table = Wavetable::from_frames(&frames).expect("two frames");
    assert_eq!(table.frames(), 2);
    let increment = 1.0 / 4096.0;
    let mut osc = WavetableOsc::default();
    for i in 0..4096 {
        let out = osc.tick(&table, increment, 0.0);
        let expected = shape(f64::from(i) * increment);
        assert!(
            (out - expected).abs() < 1e-5,
            "frame {i}: {out} vs {expected}"
        );
    }
    // 位置 0.5 は 2 つの波形 (2 つめは無音) の真ん中なので、半分の大きさ。位置 1 は無音。
    let mut osc = WavetableOsc::default();
    for i in 0..4096 {
        let out = osc.tick(&table, increment, 0.5);
        assert!((out - 0.5 * shape(f64::from(i) * increment)).abs() < 1e-5);
    }
    let mut osc = WavetableOsc::default();
    assert!((0..4096).all(|_| osc.tick(&table, increment, 1.0).abs() < 1e-9));
}

/// 段が切り替わる高さの前後で、出力が飛ばない (隣の段と混ぜているので)。
#[test]
fn wavetable_levels_blend_without_a_jump() {
    let table = basic_shapes();
    for level in 0..10 {
        let boundary = f64::from(1 << level) / 2.0 / WAVETABLE_SIZE as f64;
        for step in 0..997 {
            let phase = f64::from(step) / 997.0;
            let read = |increment: f64| {
                let mut osc = WavetableOsc { phase };
                osc.tick(&table, increment, 2.0 / 3.0)
            };
            let jump = (read(boundary * (1.0 - 1e-9)) - read(boundary * (1.0 + 1e-9))).abs();
            assert!(jump < 1e-6, "level {level} phase {phase}: jump {jump}");
        }
    }
}

fn settled_gain(mut tick: impl FnMut(f64) -> f64, hz: f64) -> f64 {
    let input = |i: usize| (std::f64::consts::TAU * hz * i as f64 / SR).sin();
    let out: Vec<f64> = (0..48_000).map(|i| tick(input(i))).collect();
    db((rms(&out[24_000..]) * 2f64.sqrt()).powi(2))
}

/// 発音 1 つだけを、1 フレームずつ通す。
struct Alone {
    shape: Shape,
    memory: Memory,
}

impl Alone {
    fn new(shape: Shape) -> Self {
        Self {
            shape,
            memory: Memory::default(),
        }
    }

    fn tick(&mut self, wave: f64, (hz, resonance, drive): (f64, f64, f64)) -> f64 {
        let feed = Feed {
            wave,
            warp: (std::f64::consts::PI * hz / SR).tan(),
            resonance,
        };
        let mut group = Group::of(self.shape);
        group.push((self.shape, drive), &self.memory, std::iter::once(feed));
        group.run(1);
        self.memory = group.memory(0);
        let heard = group.heard(0).next();
        heard.expect("a frame")
    }
}

#[test]
fn filters_pass_below_the_cutoff_and_roll_off_above_it() {
    let cutoff = 1000.0;
    let gain = |shape, resonance, hz| {
        let mut filter = Alone::new(shape);
        // 入力を小さくして、ラダーの曲線がほぼ直線のところで測る。
        settled_gain(
            |x| filter.tick(x * 0.01, (cutoff, resonance, 1.0)) * 100.0,
            hz,
        )
    };
    // 12 dB/oct と 24 dB/oct。3 オクターブ先で、それぞれ 36 dB と 72 dB 落ちる (台形積分の曲がりで少し増える)。
    for (shape, pass, stop, bounds) in [
        (Shape::Lowpass, 125.0, 8000.0, -42.0..-34.0),
        (Shape::Highpass, 8000.0, 125.0, -38.0..-34.0),
        (Shape::Ladder, 125.0, 8000.0, -84.0..-68.0),
    ] {
        let (pass, stop) = (gain(shape, 0.0, pass), gain(shape, 0.0, stop));
        println!("{shape:?}: pass {pass:.2} dB, 3 octaves into the stop band {stop:.2} dB");
        assert!(pass.abs() < 0.5, "{shape:?} pass band: {pass} dB");
        assert!(bounds.contains(&stop), "{shape:?} stop band: {stop} dB");
    }
    let band = gain(Shape::Bandpass, 0.0, cutoff);
    assert!(
        (band - db(0.25)).abs() < 0.5,
        "bandpass at the cutoff: {band} dB"
    );
    // 帰還を遅れなしで解いているので、ラダーのカットオフでの大きさは、どの高さでも式のとおり: 4 段で 1/4、位相は半周。
    for cutoff in [500.0, 4_000.0, 12_000.0] {
        let mut filter = Alone::new(Shape::Ladder);
        let set = (cutoff, 0.4, 1.0);
        let heard = settled_gain(|x| filter.tick(x * 0.01, set) * 100.0, cutoff * 0.999);
        let told = db((0.25_f64 / (1.0 - 4.5 * 0.4 / 4.0)).powi(2));
        assert!(
            (heard - told).abs() < 0.1,
            "{cutoff} Hz: {heard} dB, not {told} dB"
        );
    }
    // レゾナンスを上げると、カットオフに山ができる。
    let peak = gain(Shape::Lowpass, 1.0, cutoff);
    assert!((peak - db(625.0)).abs() < 0.5, "resonance peak: {peak} dB");
}

/// カットオフ・レゾナンス・入力を毎フレームでたらめに動かしても、出力は有限。
#[test]
fn filters_stay_finite_under_any_modulation() {
    let mut noise = WhiteNoise::new(11);
    let mut unit = move || f64::midpoint(noise.tick(), 1.0);
    let shapes = [Shape::Lowpass, Shape::Bandpass, Shape::Highpass];
    let mut others = shapes.map(Alone::new);
    let mut ladder = Alone::new(Shape::Ladder);
    let mut ladder_peak = 0.0f64;
    for frame in 0..400_000 {
        // 端の値も混ぜる。
        let cutoff = match frame % 7 {
            0 => MIN_FILTER_HZ,
            1 => MAX_FILTER_HZ,
            _ => MIN_FILTER_HZ * (MAX_FILTER_HZ / MIN_FILTER_HZ).powf(unit()),
        };
        let set = (cutoff, unit(), 0.1 + unit() * 30.0);
        let input = (unit() * 2.0 - 1.0) * 4.0;
        for own in &mut others {
            let out = own.tick(input, set);
            assert!(
                out.is_finite() && out.abs() < 1e6,
                "{:?} frame {frame}: {out}",
                own.shape
            );
        }
        let out = ladder.tick(input, set);
        assert!(out.is_finite(), "ladder frame {frame}: {out}");
        ladder_peak = ladder_peak.max(out.abs());
    }
    // ラダーは、±1 で頭打ちの曲線のあとに安定な 1 次ローパスが 4 つ並ぶだけなので、出力は小さいまま。
    assert!(ladder_peak < 4.0, "ladder peak {ladder_peak}");
}

#[test]
fn ladder_self_oscillates_at_the_cutoff_without_growing() {
    for cutoff in [1_000.0, 6_000.0] {
        let mut ladder = Alone::new(Shape::Ladder);
        let out: Vec<f64> = (0..96_000)
            .map(|i| ladder.tick(if i == 0 { 1.0 } else { 0.0 }, (cutoff, 1.0, 1.0)))
            .collect();
        let tail = &out[48_000..];
        let peak = tail.iter().fold(0.0f64, |m, x| m.max(x.abs()));
        let hz = fundamental_near(&tail[..32_768], cutoff, cutoff * 0.2);
        println!("ladder at {cutoff} Hz: peak {peak:.3}, {hz:.1} Hz");
        assert!((0.05..1.5).contains(&peak), "peak {peak} at {cutoff} Hz");
        assert!((hz / cutoff - 1.0).abs() < 0.03, "{hz} Hz at {cutoff} Hz");
    }
}
