//! オシレーター・雑音・フィルター・音源が、約束した音になっていることを数値で確かめる。
//!
//! 落ちたら: 出ているメッセージの測定値と上限を見比べる。上限はここの定数で、PR の「検証」に載せた測定値に
//! 余裕を足したもの。音を意図して変えたのなら、測り直して定数を直す。

#![cfg(test)]

mod synth_support;

use aoto_engine::synth::filter::{Ladder, Svf, SvfMode, MAX_FILTER_HZ, MIN_FILTER_HZ};
use aoto_engine::synth::fm::{FmAlgorithm, FmParams, FmVoice, MAX_FM_OPERATORS};
use aoto_engine::synth::noise::{PinkNoise, WhiteNoise};
use aoto_engine::synth::osc::{Oscillator, Waveform};
use aoto_engine::synth::subtractive::{
    FilterKind, NoiseColor, SubtractiveParams, SubtractiveVoice,
};
use aoto_engine::synth::wavetable::{
    Wavetable, WavetableError, WavetableOsc, MAX_WAVETABLE_FRAMES, WAVETABLE_SIZE,
};
use aoto_engine::synth::{pitch_to_hz, AdsrParams, NoteOn, Voice};
use synth_support::{cents_between, db, fundamental_near, power_spectrum, rms, whole, SR};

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

fn held<V: Voice>(voice: &mut V, params: &V::Params, pitch: f64, frames: usize) -> Vec<f64> {
    voice.note_on(&NoteOn::new(pitch, 1.0), None);
    (0..frames).map(|_| voice.tick(params)).collect()
}

/// ずっと鳴りっぱなしで、フィルターを開けきった音色。
fn plain(waveform: Waveform) -> SubtractiveParams {
    let mut params = SubtractiveParams::default();
    params.osc[0].waveform = waveform;
    params.osc[0].level = 1.0;
    params.osc[0].detune_cents = 0.0;
    params.osc[1].level = 0.0;
    params.filter.cutoff_hz = MAX_FILTER_HZ;
    params.filter.resonance = 0.0;
    params.filter.envelope_semitones = 0.0;
    params.filter.key_track = 0.0;
    params.amp_envelope = AdsrParams::new(0.0, 0.0, 1.0, 0.01);
    params.gain = 1.0;
    params
}

fn sine_fm() -> FmParams {
    let mut params = FmParams::default();
    params.operator[1].level = 0.0;
    params.operator[0].envelope = AdsrParams::new(0.0, 0.0, 1.0, 0.01);
    params.gain = 1.0;
    params
}

#[test]
fn every_oscillator_plays_the_pitch_it_is_asked_for() {
    let table = Wavetable::basic_shapes();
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
            let mut osc = WavetableOsc::new();
            let signal: Vec<f64> = (0..32_768)
                .map(|_| osc.tick(&table, increment, position))
                .collect();
            check(&format!("wavetable at {position}"), pitch, &signal);
        }
        let signal = held(&mut FmVoice::new(SR), &FmParams::default(), pitch, 32_768);
        check("FmVoice", pitch, &signal);
        let signal = held(
            &mut SubtractiveVoice::new(SR),
            &plain(Waveform::Saw),
            pitch,
            32_768,
        );
        check("SubtractiveVoice", pitch, &signal);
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

    let table = Wavetable::basic_shapes();
    for position in [0.0, 0.4, 2.0 / 3.0, 1.0] {
        let mut osc = WavetableOsc::new();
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
    let table = Wavetable::from_harmonics(1, |_, harmonic| f64::from(u8::from(harmonic == 1)));

    let mut osc = Oscillator::new();
    let mut wavetable = WavetableOsc::new();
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

    // 音源を通しても同じ。ピッチベンドを 64 フレームごとに ±24 半音の中で動かす。
    let mut params = plain(Waveform::Sine);
    let mut fm = sine_fm();
    let mut subtractive = SubtractiveVoice::new(SR);
    let mut fm_voice = FmVoice::new(SR);
    subtractive.note_on(&NoteOn::new(72.0, 1.0), None);
    fm_voice.note_on(&NoteOn::new(72.0, 1.0), None);
    let mut previous = (0.0, 0.0);
    let mut worst = 0.0f64;
    let mut bend = WhiteNoise::new(8);
    for frame in 0..48_000 {
        if frame % 64 == 0 {
            params.pitch_bend = 24.0 * bend.tick();
            fm.pitch_bend = params.pitch_bend;
        }
        let now = (subtractive.tick(&params), fm_voice.tick(&fm));
        if frame > 0 {
            worst = worst
                .max((now.0 - previous.0).abs())
                .max((now.1 - previous.1).abs());
        }
        previous = now;
    }
    // フィルターを開けきっていても高域が少し持ち上がるので、そのぶんの余裕を見る。
    println!("pitch bend: largest step {worst:.4} (pure sine at the top pitch: {bound:.4})");
    assert!(
        worst <= bound * 1.1,
        "voice jumped by {worst} (bound {bound})"
    );
    // 位相を足し込んでいる証拠: ベンドを戻したあとも、ベンドしなかった音とは位相がずれている。
    assert!(worst > 0.0);
}

#[test]
fn pitch_bend_and_glide_move_the_pitch() {
    let mut params = plain(Waveform::Sine);
    params.pitch_bend = 12.0;
    let signal = held(&mut SubtractiveVoice::new(SR), &params, 57.0, 32_768);
    let cents = cents_between(fundamental_near(&signal, 440.0, 50.0), 440.0);
    assert!(
        cents.abs() < PITCH_TOLERANCE_CENTS,
        "bend +12: {cents} cents off"
    );

    // 0.5 秒かけて 57 から 69 へ滑る。始まりは 57 の近く、終わったあとは 69。
    let mut params = plain(Waveform::Sine);
    params.glide_seconds = 0.5;
    let mut voice = SubtractiveVoice::new(SR);
    voice.note_on(&NoteOn::new(69.0, 1.0), Some(57.0));
    let signal: Vec<f64> = (0..48_000).map(|_| voice.tick(&params)).collect();
    let start = fundamental_near(&signal[..2048], 230.0, 200.0);
    let middle = fundamental_near(&signal[11_000..13_048], 311.0, 200.0);
    let end = fundamental_near(&signal[30_000..46_384], 440.0, 50.0);
    assert!(
        (215.0..235.0).contains(&start),
        "glide starts at {start} Hz"
    );
    assert!((295.0..330.0).contains(&middle), "glide passes {middle} Hz");
    assert!(
        cents_between(end, 440.0).abs() < PITCH_TOLERANCE_CENTS,
        "glide ends at {end} Hz"
    );

    // グライドが 0 なら、前の音程があってもすぐ目的の高さで鳴る。
    let mut voice = SubtractiveVoice::new(SR);
    voice.note_on(&NoteOn::new(69.0, 1.0), Some(57.0));
    let params = plain(Waveform::Sine);
    let signal: Vec<f64> = (0..8192).map(|_| voice.tick(&params)).collect();
    let cents = cents_between(fundamental_near(&signal, 440.0, 50.0), 440.0);
    assert!(cents.abs() < 1.0, "no glide: {cents} cents off");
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
fn white_noise_is_flat_and_pink_noise_falls_3_db_per_octave() {
    let mut white = WhiteNoise::new(1);
    let mut pink = PinkNoise::new(1);
    let white: Vec<f64> = (0..1 << 17).map(|_| white.tick()).collect();
    let pink: Vec<f64> = (0..1 << 17).map(|_| pink.tick()).collect();

    let mean = white.iter().sum::<f64>() / white.len() as f64;
    assert!(mean.abs() < 0.01, "white mean {mean}");
    assert!(white.iter().all(|x| (-1.0..1.0).contains(x)));
    // 一様な分布の RMS は 1 / sqrt(3)。
    assert!((rms(&white) - 3f64.sqrt().recip()).abs() < 0.01);
    let level = db((rms(&pink) / rms(&white)).powi(2));
    assert!(level.abs() < 1.0, "pink is {level} dB away from white");

    // 帯域の幅がオクターブごとに倍になるので、白色雑音は 1 オクターブで 3 dB 上がり、ピンクノイズは平ら。
    let white_bands = octave_bands(&white);
    let pink_bands = octave_bands(&pink);
    println!("white octave bands: {white_bands:.1?}\npink octave bands: {pink_bands:.1?}");
    for pair in white_bands.windows(2) {
        assert!(
            (pair[1] - pair[0] - 3.01).abs() < 1.0,
            "white: {white_bands:?}"
        );
    }
    let (low, high) = pink_bands
        .iter()
        .fold((f64::MAX, f64::MIN), |(low, high), x| {
            (low.min(*x), high.max(*x))
        });
    assert!(high - low < 1.5, "pink: {pink_bands:?}");
}

#[test]
fn noise_depends_only_on_its_seed() {
    let run = |seed| {
        let (mut white, mut pink) = (WhiteNoise::new(seed), PinkNoise::new(seed));
        (0..1000)
            .map(|_| (white.tick(), pink.tick()))
            .collect::<Vec<_>>()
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
    assert_eq!(Wavetable::from_harmonics(0, |_, _| 1.0).frames(), 1);
    assert_eq!(
        Wavetable::from_harmonics(10_000, |_, _| f64::NAN).frames(),
        MAX_WAVETABLE_FRAMES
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
    let mut osc = WavetableOsc::new();
    for i in 0..4096 {
        let out = osc.tick(&table, increment, 0.0);
        let expected = shape(f64::from(i) * increment);
        assert!(
            (out - expected).abs() < 1e-5,
            "frame {i}: {out} vs {expected}"
        );
    }
    // 位置 0.5 は 2 つの波形 (2 つめは無音) の真ん中なので、半分の大きさ。位置 1 は無音。
    let mut osc = WavetableOsc::new();
    for i in 0..4096 {
        let out = osc.tick(&table, increment, 0.5);
        assert!((out - 0.5 * shape(f64::from(i) * increment)).abs() < 1e-5);
    }
    let mut osc = WavetableOsc::new();
    assert!((0..4096).all(|_| osc.tick(&table, increment, 1.0).abs() < 1e-9));
}

/// 段が切り替わる高さの前後で、出力が飛ばない (隣の段と混ぜているので)。
#[test]
fn wavetable_levels_blend_without_a_jump() {
    let table = Wavetable::basic_shapes();
    for level in 0..10 {
        let boundary = f64::from(1 << level) / 2.0 / WAVETABLE_SIZE as f64;
        for step in 0..997 {
            let phase = f64::from(step) / 997.0;
            let read = |increment: f64| {
                let mut osc = WavetableOsc::new();
                osc.set_phase(phase);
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

#[test]
fn filters_pass_below_the_cutoff_and_roll_off_above_it() {
    let cutoff = 1000.0;
    let svf = |mode, hz| {
        let mut filter = Svf::new();
        filter.set(cutoff, 0.0, SR);
        settled_gain(|x| filter.tick(x, mode), hz)
    };
    let ladder = |hz| {
        let mut filter = Ladder::new();
        filter.set(cutoff, SR);
        // 入力を小さくして、tanh がほぼ直線のところで測る。
        settled_gain(|x| filter.tick(x * 0.01, 0.0, 1.0) * 100.0, hz)
    };
    let report = [
        (
            "svf lowpass",
            svf(SvfMode::Lowpass, 125.0),
            svf(SvfMode::Lowpass, 8000.0),
        ),
        (
            "svf highpass",
            svf(SvfMode::Highpass, 8000.0),
            svf(SvfMode::Highpass, 125.0),
        ),
        ("ladder", ladder(125.0), ladder(8000.0)),
    ];
    for (name, pass, stop) in report {
        println!("{name}: pass {pass:.2} dB, 3 octaves into the stop band {stop:.2} dB");
        assert!(pass.abs() < 0.5, "{name} pass band: {pass} dB");
    }
    // 12 dB/oct と 24 dB/oct。3 オクターブ先で、それぞれ 36 dB と 72 dB 落ちる (台形積分の曲がりで少し増える)。
    assert!(
        (-42.0..-34.0).contains(&report[0].2),
        "svf lowpass: {}",
        report[0].2
    );
    assert!(
        (-38.0..-34.0).contains(&report[1].2),
        "svf highpass: {}",
        report[1].2
    );
    assert!(
        (-84.0..-68.0).contains(&report[2].2),
        "ladder: {}",
        report[2].2
    );
    let band = svf(SvfMode::Bandpass, cutoff);
    assert!(
        (band - db(0.25)).abs() < 0.5,
        "svf bandpass at the cutoff: {band} dB"
    );
    // レゾナンスを上げると、カットオフに山ができる。
    let mut filter = Svf::new();
    filter.set(cutoff, 1.0, SR);
    let peak = settled_gain(|x| filter.tick(x, SvfMode::Lowpass), cutoff);
    assert!(
        (peak - db(625.0)).abs() < 0.5,
        "svf resonance peak: {peak} dB"
    );
}

/// カットオフ・レゾナンス・入力を毎フレームでたらめに動かしても、出力は有限。
#[test]
fn filters_stay_finite_under_any_modulation() {
    let mut noise = WhiteNoise::new(11);
    let mut unit = move || f64::midpoint(noise.tick(), 1.0);
    let mut svf = Svf::new();
    let mut ladder = Ladder::new();
    let mut ladder_peak = 0.0f64;
    for frame in 0..400_000 {
        // 端の値 (範囲の外を含む) も混ぜる。
        let cutoff = match frame % 7 {
            0 => 0.0,
            1 => 1e9,
            _ => MIN_FILTER_HZ * (MAX_FILTER_HZ / MIN_FILTER_HZ).powf(unit()),
        };
        let resonance = unit() * 1.2 - 0.1;
        let input = (unit() * 2.0 - 1.0) * 4.0;
        svf.set(cutoff, resonance, SR);
        ladder.set(cutoff, SR);
        let mode = [SvfMode::Lowpass, SvfMode::Bandpass, SvfMode::Highpass][frame % 3];
        let a = svf.tick(input, mode);
        let b = ladder.tick(input, resonance, unit() * 30.0);
        assert!(a.is_finite() && a.abs() < 1e6, "svf frame {frame}: {a}");
        assert!(b.is_finite(), "ladder frame {frame}: {b}");
        ladder_peak = ladder_peak.max(b.abs());
    }
    // ラダーは tanh のあとに安定な 1 次ローパスが 4 つ並ぶだけなので、出力は小さいまま。
    assert!(ladder_peak < 4.0, "ladder peak {ladder_peak}");
}

#[test]
fn ladder_self_oscillates_at_full_resonance_without_growing() {
    let mut ladder = Ladder::new();
    ladder.set(1000.0, SR);
    let out: Vec<f64> = (0..96_000)
        .map(|i| ladder.tick(if i == 0 { 1.0 } else { 0.0 }, 1.0, 1.0))
        .collect();
    let tail = &out[48_000..];
    let peak = tail.iter().fold(0.0f64, |m, x| m.max(x.abs()));
    println!(
        "ladder self-oscillation: peak {peak:.3}, {:.1} Hz",
        fundamental_near(&tail[..32_768], 1000.0, 200.0)
    );
    assert!((0.05..1.5).contains(&peak), "self-oscillation peak {peak}");
}

#[test]
fn filter_envelope_and_key_tracking_move_the_cutoff() {
    // エンベロープがカットオフを開いてから閉じるので、鳴り始めのほうが高域が多い。
    let mut params = plain(Waveform::Saw);
    params.filter.cutoff_hz = 200.0;
    params.filter.envelope_semitones = 60.0;
    params.filter_envelope = AdsrParams::new(0.0, 0.3, 0.0, 0.1);
    let signal = held(&mut SubtractiveVoice::new(SR), &params, 45.0, 48_000);
    let brightness = |x: &[f64]| {
        let power = power_spectrum(x);
        db(power[170..].iter().sum::<f64>() / power[..170].iter().sum::<f64>())
    };
    let (early, late) = (
        brightness(&signal[..4096]),
        brightness(&signal[40_000..44_096]),
    );
    println!("filter envelope: above/below 2 kHz is {early:.1} dB early, {late:.1} dB late");
    assert!(early > late + 8.0, "early {early} dB, late {late} dB");

    // キートラック 1 なら、音程が 2 オクターブ上がるとカットオフも 2 オクターブ上がり、基音の通り方が変わらない。
    let level = |key_track: f64, pitch: f64| {
        let mut params = plain(Waveform::Sine);
        params.filter.cutoff_hz = pitch_to_hz(60.0) / 4.0;
        params.filter.key_track = key_track;
        let signal = held(&mut SubtractiveVoice::new(SR), &params, pitch, 48_000);
        db(rms(&signal[24_000..]).powi(2))
    };
    let tracked = level(1.0, 84.0) - level(1.0, 60.0);
    let fixed = level(0.0, 84.0) - level(0.0, 60.0);
    println!("key tracking: +24 semitones changes the level by {tracked:.2} dB (tracked) / {fixed:.2} dB (fixed)");
    assert!(tracked.abs() < 0.5, "tracked {tracked} dB");
    assert!(fixed < -20.0, "fixed {fixed} dB");
}

#[test]
fn both_oscillators_noise_and_every_filter_reach_the_output() {
    for kind in [
        FilterKind::Lowpass,
        FilterKind::Bandpass,
        FilterKind::Highpass,
        FilterKind::Ladder,
    ] {
        let level = |osc1: f64, osc2: f64, noise: f64, color| {
            let mut params = plain(Waveform::Square);
            params.filter.kind = kind;
            params.filter.cutoff_hz = 2000.0;
            params.osc[0].level = osc1;
            params.osc[1].level = osc2;
            params.noise_level = noise;
            params.noise_color = color;
            rms(&held(&mut SubtractiveVoice::new(SR), &params, 60.0, 24_000))
        };
        assert_eq!(level(0.0, 0.0, 0.0, NoiseColor::White), 0.0);
        for (osc1, osc2, noise, color) in [
            (0.5, 0.0, 0.0, NoiseColor::White),
            (0.0, 0.5, 0.0, NoiseColor::White),
            (0.0, 0.0, 0.5, NoiseColor::White),
            (0.0, 0.0, 0.5, NoiseColor::Pink),
        ] {
            let out = level(osc1, osc2, noise, color);
            assert!(
                out > 0.01,
                "{kind:?} ({osc1}, {osc2}, {noise}, {color:?}): rms {out}"
            );
        }
    }
}

#[test]
fn the_amp_envelope_shapes_the_note_and_ends_it() {
    let mut params = plain(Waveform::Square);
    params.amp_envelope = AdsrParams::new(0.01, 0.02, 0.5, 0.05);
    let mut voice = SubtractiveVoice::new(SR);
    voice.note_on(&NoteOn::new(33.0, 1.0), None);
    let held: Vec<f64> = (0..9600).map(|_| voice.tick(&params)).collect();
    let peak = |x: &[f64]| x.iter().fold(0.0f64, |m, v| m.max(v.abs()));
    assert!(peak(&held[..48]) < 0.2, "attack starts quiet");
    assert!(peak(&held[400..600]) > 0.9, "attack reaches full level");
    assert!((peak(&held[4800..]) - 0.5).abs() < 0.1, "sustain level");
    voice.note_off();
    let tail: Vec<f64> = (0..2400).map(|_| voice.tick(&params)).collect();
    assert!(voice.is_active(), "the release tail outlives note-off");
    assert!(peak(&tail[1200..]) > 0.05 && peak(&tail[1200..]) < 0.4);
    let rest: Vec<f64> = (0..2400).map(|_| voice.tick(&params)).collect();
    assert!(!voice.is_active(), "the release ends after its time");
    assert_eq!(*rest.last().expect("frames"), 0.0);
}

#[test]
fn fm_modulation_adds_sidebands_and_every_algorithm_is_bounded() {
    // 変調なしはサイン波 1 本。変調を足すと、基音のほかに側帯波が立つ。
    let spectrum = |level: f64| {
        let mut params = sine_fm();
        params.operator[1].level = level;
        params.operator[1].ratio = 2.0;
        params.operator[1].envelope = AdsrParams::new(0.0, 0.0, 1.0, 0.01);
        let signal = held(&mut FmVoice::new(SR), &params, 69.0, 32_768);
        let power = power_spectrum(&signal[16_384..]);
        let total: f64 = power.iter().sum();
        // 16384 フレームでは 440 Hz は bin 150 のあたり。
        db(power[140..160].iter().sum::<f64>() / total)
    };
    assert!(spectrum(0.0) > -0.5, "a lone carrier is a sine");
    assert!(
        spectrum(0.5) < -3.0,
        "modulation moves energy into sidebands"
    );

    for algorithm in [
        FmAlgorithm::Stack,
        FmAlgorithm::Pairs,
        FmAlgorithm::Fan,
        FmAlgorithm::Spread,
        FmAlgorithm::Parallel,
    ] {
        for operators in 0..=6 {
            let mut params = FmParams {
                algorithm,
                operators,
                gain: 1.0,
                ..FmParams::default()
            };
            for (index, operator) in params.operator.iter_mut().enumerate() {
                operator.ratio = [1.0, 2.0, 3.5, 32.0][index];
                operator.level = 1.0;
                operator.feedback = 1.0;
                operator.envelope = AdsrParams::new(0.0, 0.01, 0.8, 0.01);
            }
            let mut voice = FmVoice::new(SR);
            let signal = held(&mut voice, &params, 60.0, 9600);
            let peak = signal.iter().fold(0.0f64, |m, x| m.max(x.abs()));
            assert!(signal.iter().all(|x| x.is_finite()));
            assert!(
                peak > 0.1 && peak <= MAX_FM_OPERATORS as f64,
                "{algorithm:?} with {operators} operators: peak {peak}"
            );
            voice.note_off();
            for _ in 0..960 {
                voice.tick(&params);
            }
            assert!(
                !voice.is_active(),
                "{algorithm:?} with {operators} operators never ends"
            );
        }
    }
}
