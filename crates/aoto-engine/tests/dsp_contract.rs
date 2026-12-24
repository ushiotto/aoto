//! `aoto_engine::dsp` の部品が「約束した音」になっていることを、数値で検査する。
//!
//! 期待値は、式から手で求めた値か、定義そのもの (時定数なら 1 - 1/e)。測った値は `println!` で出す
//! (`cargo test -p aoto-engine --test dsp_contract -- --nocapture`。PR の「検証」に貼る)。
//!
//! 落ちたら、まず部品が契約 (各型のドキュメント) を破っていないかを疑う。契約そのものを変えたのなら、
//! ドキュメントとここの期待値を一緒に直す。部品を足したら、ここにも足す
//! (足し忘れは `aoto-harness` の `tests/dsp_blocks.rs` が知らせる)。

#![cfg(test)]

use std::f64::consts::{E, TAU};

use aoto_core::{Beats, Bpm, FrameRange, SampleRate, TempoMap};
use aoto_engine::dsp::{
    db_to_gain, gain_computer_db, gain_to_db, saturate, Adsr, AdsrStage, Biquad, BiquadKind,
    BiquadParams, Chorus, Coefficients, Compressor, Delay, DelayLine, Detector, EnvelopeFollower,
    Eq, EqBand, Frame, Interpolation, Limiter, Oversampling, Processor, Reverb, Saturator,
    SaturatorShape, Smoother, Smoothing, CHORUS_CENTER_SECONDS, CHORUS_DEPTH_SECONDS, DEFAULT_Q,
    OVERSAMPLING_LATENCY_FRAMES,
};

const SR: f64 = 48_000.0;
/// 周波数を 10 Hz の倍数にすると、この長さの窓に周期がちょうど整数個入る。
const WINDOW: usize = 4800;

fn rate() -> SampleRate {
    SampleRate::new(48_000).expect("sample rate")
}

fn sine(freq: f64, amplitude: f64, frames: usize) -> Vec<f64> {
    (0..frames)
        .map(|n| amplitude * (TAU * freq * n as f64 / SR).sin())
        .collect()
}

/// 同じ信号を左右に入れて、左の出力を集める。
fn run(processor: &mut impl Processor, input: &[f64]) -> Vec<f64> {
    input
        .iter()
        .map(|x| processor.process([*x, *x])[0])
        .collect()
}

/// `signal` の最後の `WINDOW` フレームに含まれる、周波数 `freq` の成分の振幅。
fn amplitude(signal: &[f64], freq: f64) -> f64 {
    let tail = &signal[signal.len() - WINDOW..];
    let (mut re, mut im) = (0.0, 0.0);
    for (n, x) in tail.iter().enumerate() {
        let phase = TAU * freq * n as f64 / SR;
        re += x * phase.cos();
        im += x * phase.sin();
    }
    2.0 * re.hypot(im) / WINDOW as f64
}

/// 周波数 `freq` の正弦波を通したときの、落ち着いたあとのゲイン (dB)。
fn measured_gain_db(processor: &mut impl Processor, freq: f64) -> f64 {
    processor.reset();
    let output = run(processor, &sine(freq, 1.0, 48_000 + WINDOW));
    gain_to_db(amplitude(&output, freq))
}

fn assert_close(actual: f64, expected: f64, tolerance: f64, what: &str) {
    assert!(
        (actual - expected).abs() <= tolerance,
        "{what}: got {actual}, expected {expected} ± {tolerance}"
    );
}

/// 位置だけで決まる雑音 (-1..1)。
fn noise(n: usize) -> f64 {
    let mut z = (n as u64).wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^= z >> 31;
    (z >> 11) as f64 / (1u64 << 52) as f64 - 1.0
}

// ---- Smoother ----

#[test]
fn linear_smoother_arrives_exactly_on_time() {
    let mut smoother = Smoother::new(rate(), Smoothing::Linear, 0.01, 0.0);
    smoother.set_target(1.0);
    let values: Vec<f64> = (0..600).map(|_| smoother.tick()).collect();
    // 10 ms = 480 フレーム。480 回めの tick がちょうど 1 で、それまでは等間隔に上がる。
    assert_eq!(values[479], 1.0);
    assert!(values[478] < 1.0);
    assert!(values[479..].iter().all(|v| *v == 1.0));
    for (n, value) in values[..479].iter().enumerate() {
        assert_close(*value, (n + 1) as f64 / 480.0, 1e-12, "linear ramp");
    }
    assert!(smoother.is_settled());
}

#[test]
fn one_pole_smoother_covers_63_percent_in_its_time() {
    let mut smoother = Smoother::new(rate(), Smoothing::OnePole, 0.01, 0.0);
    smoother.set_target(1.0);
    let values: Vec<f64> = (0..48_000).map(|_| smoother.tick()).collect();
    println!(
        "one-pole smoother after 10 ms: {} (1 - 1/e = {})",
        values[479],
        1.0 - 1.0 / E
    );
    assert_close(values[479], 1.0 - 1.0 / E, 1e-9, "one-pole after its time");
    assert!(values.windows(2).all(|pair| pair[0] <= pair[1]));
    // 近づききったら、ちょうど目標になる (デノーマル数の差を引きずらない)。
    assert_eq!(values[47_999], 1.0);
}

#[test]
fn setting_the_same_target_again_changes_nothing() {
    for kind in [Smoothing::Linear, Smoothing::OnePole] {
        let mut once = Smoother::new(rate(), kind, 0.01, 0.0);
        let mut often = once.clone();
        once.set_target(1.0);
        for _ in 0..600 {
            often.set_target(1.0);
            assert_eq!(once.tick(), often.tick());
        }
    }
}

// ---- Biquad / Eq ----

#[test]
fn biquad_response_matches_the_cookbook() {
    let q = 2.0f64;
    let cases = [
        // (種類, 周波数, Q, ゲイン, 測る周波数, 式から求めた値 dB, 許す差 dB)
        (BiquadKind::Peaking, 1000.0, q, 6.0, 1000.0, 6.0, 0.01),
        (BiquadKind::Peaking, 1000.0, q, -12.0, 1000.0, -12.0, 0.01),
        (BiquadKind::Peaking, 1000.0, q, 12.0, 20.0, 0.0, 0.02),
        (BiquadKind::Peaking, 1000.0, q, 12.0, 20_000.0, 0.0, 0.05),
        // ローパス・ハイパスは、カットオフでちょうど Q 倍 (20 log10 Q)。
        (
            BiquadKind::LowPass,
            2000.0,
            q,
            0.0,
            2000.0,
            20.0 * q.log10(),
            0.01,
        ),
        (BiquadKind::LowPass, 2000.0, q, 0.0, 20.0, 0.0, 0.01),
        (
            BiquadKind::HighPass,
            500.0,
            q,
            0.0,
            500.0,
            20.0 * q.log10(),
            0.01,
        ),
        (BiquadKind::HighPass, 500.0, q, 0.0, 20_000.0, 0.0, 0.01),
        // シェルフは、端で設定したゲイン、折れ目でその半分。
        (
            BiquadKind::LowShelf,
            1000.0,
            DEFAULT_Q,
            9.0,
            10.0,
            9.0,
            0.01,
        ),
        (
            BiquadKind::LowShelf,
            1000.0,
            DEFAULT_Q,
            9.0,
            1000.0,
            4.5,
            0.01,
        ),
        (
            BiquadKind::LowShelf,
            1000.0,
            DEFAULT_Q,
            9.0,
            20_000.0,
            0.0,
            0.02,
        ),
        (
            BiquadKind::HighShelf,
            4000.0,
            DEFAULT_Q,
            -9.0,
            23_000.0,
            -9.0,
            0.01,
        ),
        (
            BiquadKind::HighShelf,
            4000.0,
            DEFAULT_Q,
            -9.0,
            4000.0,
            -4.5,
            0.01,
        ),
        (
            BiquadKind::HighShelf,
            4000.0,
            DEFAULT_Q,
            -9.0,
            20.0,
            0.0,
            0.01,
        ),
        (BiquadKind::Notch, 1000.0, q, 0.0, 100.0, 0.0, 0.02),
    ];
    println!("biquad: kind freq q gain -> at Hz: measured dB (analytic dB, formula dB)");
    for (kind, freq_hz, q, gain_db, at, expected, tolerance) in cases {
        let params = BiquadParams {
            kind,
            freq_hz,
            q,
            gain_db,
        };
        let mut biquad = Biquad::new(rate(), params);
        let measured = measured_gain_db(&mut biquad, at);
        let formula = Coefficients::design(params, rate()).magnitude_db(at, rate());
        println!(
            "  {kind:?} {freq_hz} Hz q={q} {gain_db:+} dB -> {at} Hz: {measured:+.4} ({expected:+.4}, {formula:+.4})"
        );
        assert_close(measured, expected, tolerance, "measured vs analytic");
        assert_close(measured, formula, 0.001, "measured vs magnitude_db");
    }
    // ローパスは 12 dB/oct: カットオフの 8 倍で、およそ -36 dB。
    let mut lowpass = Biquad::new(
        rate(),
        BiquadParams {
            kind: BiquadKind::LowPass,
            freq_hz: 500.0,
            q: DEFAULT_Q,
            gain_db: 0.0,
        },
    );
    let slope = measured_gain_db(&mut lowpass, 4000.0);
    println!("  lowpass 500 Hz at 4000 Hz: {slope:+.2} dB");
    assert!((-40.0..-34.0).contains(&slope));
    // ノッチは中心を消す。
    let mut notch = Biquad::new(
        rate(),
        BiquadParams {
            kind: BiquadKind::Notch,
            freq_hz: 1000.0,
            q,
            gain_db: 0.0,
        },
    );
    let depth = measured_gain_db(&mut notch, 1000.0);
    println!("  notch 1000 Hz at 1000 Hz: {depth:+.1} dB");
    assert!(depth < -80.0);
}

#[test]
fn eq_is_flat_by_default_and_sums_its_bands() {
    // 作りたては、入力をビット単位でそのまま返す。0 dB を超えていても止めない。
    let mut eq = Eq::new(rate());
    for n in 0..10_000 {
        let frame = [noise(n) * 8.0, noise(n + 77_777) * 8.0];
        assert_eq!(eq.process(frame), frame);
    }

    let bands = [
        (EqBand::Low, BiquadKind::LowShelf, 120.0, DEFAULT_Q, 6.0),
        (EqBand::LowMid, BiquadKind::Peaking, 400.0, 1.5, -8.0),
        (EqBand::HighMid, BiquadKind::Peaking, 2500.0, 3.0, 5.0),
        (EqBand::High, BiquadKind::HighShelf, 9000.0, DEFAULT_Q, -4.0),
    ];
    for (band, kind, freq_hz, q, gain_db) in bands {
        eq.set_band(
            band,
            BiquadParams {
                kind,
                freq_hz,
                q,
                gain_db,
            },
        );
    }
    println!("eq: at Hz: measured dB (sum of the bands' formula dB)");
    for at in [10.0, 120.0, 400.0, 1000.0, 2500.0, 9000.0, 23_000.0] {
        let measured = measured_gain_db(&mut eq, at);
        let single: f64 = bands
            .iter()
            .map(|(_, kind, freq_hz, q, gain_db)| {
                Coefficients::design(
                    BiquadParams {
                        kind: *kind,
                        freq_hz: *freq_hz,
                        q: *q,
                        gain_db: *gain_db,
                    },
                    rate(),
                )
                .magnitude_db(at, rate())
            })
            .sum();
        println!("  {at} Hz: {measured:+.4} ({single:+.4})");
        assert_close(measured, single, 0.002, "eq vs sum of bands");
        assert_close(eq.magnitude_db(at), single, 1e-9, "Eq::magnitude_db");
    }
    // 端は、シェルフのゲインそのもの (ほかのバンドは届かない)。
    assert_close(
        measured_gain_db(&mut eq, 10.0),
        6.0,
        0.05,
        "low shelf at 10 Hz",
    );
    assert_close(
        measured_gain_db(&mut eq, 23_000.0),
        -4.0,
        0.05,
        "high shelf at 23 kHz",
    );
}

#[test]
fn changing_a_filter_does_not_click() {
    // 設定を大きく変えても、隣り合うサンプルの差は、入力の差と同じくらいにとどまる。
    let mut biquad = Biquad::new(rate(), BiquadParams::FLAT);
    let input = sine(100.0, 1.0, 9600);
    let mut output = Vec::new();
    for (n, x) in input.iter().enumerate() {
        if n == 4800 {
            biquad.set_params(BiquadParams {
                kind: BiquadKind::LowShelf,
                freq_hz: 500.0,
                q: DEFAULT_Q,
                gain_db: 12.0,
            });
        }
        output.push(biquad.process([*x, *x])[0]);
    }
    let step = |signal: &[f64]| {
        signal
            .windows(2)
            .map(|pair| (pair[1] - pair[0]).abs())
            .fold(0.0, f64::max)
    };
    let (before, after) = (step(&output[..4800]), step(&output[4800..]));
    println!("biquad: largest step before the change {before:.5}, after {after:.5}");
    // +12 dB のシェルフなので、落ち着いたあとの差は約 4 倍。それを大きく超える飛びがない。
    assert!(after < before * 4.5);
}

// ---- DelayLine / Delay ----

#[test]
fn delay_line_returns_what_was_written_at_the_exact_frame() {
    for interpolation in [Interpolation::Linear, Interpolation::Cubic] {
        for delay in [0usize, 1, 2, 17, 999, 1000] {
            let mut line = DelayLine::new(1000);
            for n in 0..3000 {
                line.write(if n == 500 { 1.0 } else { 0.0 });
                let expected = if n == 500 + delay { 1.0 } else { 0.0 };
                assert_eq!(line.tap(delay), expected, "tap {delay} at {n}");
                assert_eq!(line.read(delay as f64, interpolation), expected);
            }
        }
    }
    // 上限を超えた遅れは、上限として読む。
    let mut line = DelayLine::new(10);
    for n in 0..100 {
        line.write(f64::from(n));
    }
    assert_eq!(line.tap(10), 89.0);
    assert_eq!(line.tap(10_000), 89.0);
    assert_eq!(line.read(1e9, Interpolation::Cubic), 89.0);
    assert_eq!(line.read(-5.0, Interpolation::Linear), 99.0);
}

#[test]
fn fractional_delay_error_stays_inside_the_documented_bound() {
    println!("delay line: freq, delay -> largest error (bound)");
    for freq in [100.0, 1000.0, 5000.0] {
        let w = TAU * freq / SR;
        for (interpolation, bound) in [
            (Interpolation::Linear, w * w / 8.0),
            (Interpolation::Cubic, 3.0 * w.powi(4) / 128.0),
        ] {
            let mut worst = 0f64;
            for delay in [1.25, 7.5, 100.1, 255.9, 1000.5] {
                let mut line = DelayLine::new(2000);
                for n in 0..6000 {
                    line.write((w * f64::from(n)).sin());
                    if n > 3000 {
                        let expected = (w * (f64::from(n) - delay)).sin();
                        worst = worst.max((line.read(delay, interpolation) - expected).abs());
                    }
                }
            }
            println!("  {freq} Hz {interpolation:?}: {worst:.3e} ({bound:.3e})");
            assert!(
                worst <= bound * 1.001 + 1e-12,
                "{freq} Hz {interpolation:?}"
            );
        }
    }
}

#[test]
fn delay_echoes_arrive_on_the_frame_and_fade_by_the_feedback() {
    let mut delay = Delay::new(rate(), 48_000);
    delay.set_delay_frames(1000.0);
    delay.set_feedback(0.5);
    delay.reset();
    // 0 dB を超えるインパルス。止めずにそのまま返ってくる。
    let mut input = vec![0.0; 5000];
    input[0] = 4.0;
    let output = run(&mut delay, &input);
    for (n, y) in output.iter().enumerate() {
        let expected = match n {
            1000 => 4.0,
            2000 => 2.0,
            3000 => 1.0,
            4000 => 0.5,
            _ => 0.0,
        };
        assert_eq!(*y, expected, "frame {n}");
    }

    // ミックス 0.25: 元の音が 0.75、遅れた音が 0.25。
    delay.set_mix(0.25);
    delay.set_feedback(0.0);
    delay.reset();
    let output = run(&mut delay, &input);
    assert_eq!(output[0], 3.0);
    assert_eq!(output[1000], 1.0);

    // 端数の遅れ: 1 kHz の正弦波が、ちょうどその時間だけ遅れる。
    delay.set_mix(1.0);
    delay.set_delay_frames(480.5);
    delay.reset();
    let w = TAU * 1000.0 / SR;
    let output = run(&mut delay, &sine(1000.0, 1.0, 4000));
    let worst = (2000..4000)
        .map(|n| (output[n] - (w * (n as f64 - 480.5)).sin()).abs())
        .fold(0.0, f64::max);
    println!("delay: 480.5 frames at 1 kHz, largest error {worst:.3e}");
    assert!(worst <= 3.0 * w.powi(4) / 128.0 * 1.001);
}

#[test]
fn delay_follows_the_tempo_through_a_frame_span() {
    // 120 BPM の 8 分音符は 0.25 秒 = 12000 フレーム。拍 → フレームは aoto_core の時計が決める。
    let clock = TempoMap::constant(Bpm::new(120.0).expect("bpm")).clock(rate());
    let eighth = Beats::from_ticks(Beats::whole(1).ticks() / 2);
    let span = FrameRange::new(clock.frame_at(Beats::ZERO), clock.frame_at(eighth)).expect("span");
    let mut delay = Delay::new(rate(), 48_000);
    delay.set_delay_span(span);
    delay.reset();
    let mut input = vec![0.0; 13_000];
    input[0] = 1.0;
    let output = run(&mut delay, &input);
    assert_eq!(output.iter().position(|y| *y != 0.0), Some(12_000));
    assert_eq!(output[12_000], 1.0);
}

// ---- EnvelopeFollower / Compressor / Limiter ----

#[test]
fn envelope_follower_time_constants() {
    let mut follower = EnvelopeFollower::new(rate(), Detector::Peak, 0.01, 0.1);
    let mut level = 0.0;
    for _ in 0..480 {
        level = follower.process([1.0, -0.2]);
    }
    println!(
        "envelope: 10 ms after a step to 1.0: {level:.6} (1 - 1/e = {:.6})",
        1.0 - 1.0 / E
    );
    assert_close(level, 1.0 - 1.0 / E, 1e-9, "attack");
    for _ in 0..48_000 {
        level = follower.process([-1.0, 0.0]);
    }
    assert_close(
        level,
        1.0,
        1e-9,
        "settled on the peak of the louder channel",
    );
    for _ in 0..4800 {
        level = follower.process([0.0, 0.0]);
    }
    println!(
        "envelope: 100 ms after silence: {level:.6} (1/e = {:.6})",
        1.0 / E
    );
    assert_close(level, 1.0 / E, 1e-9, "release");

    // RMS: 振幅 A の正弦波は A / √2。
    let mut rms = EnvelopeFollower::new(rate(), Detector::Rms, 0.05, 0.05);
    let mut level = 0.0;
    for x in sine(1000.0, 0.8, 48_000) {
        level = rms.process([x, x]);
    }
    println!(
        "envelope: RMS of a 0.8 sine: {level:.5} (0.8 / √2 = {:.5})",
        0.8 / 2f64.sqrt()
    );
    assert_close(level, 0.8 / 2f64.sqrt(), 0.005, "rms");
    assert_close(
        rms.process_level(0.8 / 2f64.sqrt()),
        0.8 / 2f64.sqrt(),
        0.005,
        "level in",
    );
}

#[test]
fn compressor_static_curve() {
    // しきい値 -20 dB、比 4、ニー 10 dB。期待値は手で計算した値。
    let points = [
        (-40.0, 0.0),
        (-25.0, 0.0),     // ニーの入口
        (-20.0, -0.9375), // ニーの真ん中: -0.75 × 5² / 20
        (-15.0, -3.75),   // ニーの出口: -0.75 × 5
        (0.0, -15.0),     // -0.75 × 20
        (12.0, -24.0),    // 0 dB を超える入力: -0.75 × 32
    ];
    println!("compressor: input dB -> measured gain dB (expected)");
    for (input_db, expected) in points {
        assert_close(
            gain_computer_db(input_db, -20.0, 4.0, 10.0),
            expected,
            1e-12,
            "formula",
        );
        let mut compressor = Compressor::new(rate(), 0);
        compressor.set_threshold_db(-20.0);
        compressor.set_ratio(4.0);
        compressor.set_knee_db(10.0);
        assert_close(
            compressor.static_gain_db(input_db),
            expected,
            1e-12,
            "static_gain_db",
        );
        // 一定の大きさの入力を 2 秒通して、落ち着いたあとの出力 / 入力を測る。
        let level = db_to_gain(input_db);
        let output = run(&mut compressor, &vec![level; 96_000]);
        let measured = gain_to_db(output[95_999] / level);
        println!("  {input_db:+} dB -> {measured:+.6} ({expected:+.4})");
        assert_close(measured, expected, 1e-6, "measured");
        assert_close(compressor.gain_reduction_db(), expected, 1e-6, "meter");
    }
    // ニー 0 (折れ線) と、比 1 (何もしない)。
    assert_eq!(gain_computer_db(-20.0, -20.0, 4.0, 0.0), 0.0);
    assert_close(
        gain_computer_db(-10.0, -20.0, 4.0, 0.0),
        -7.5,
        1e-12,
        "hard knee",
    );
    assert_eq!(gain_computer_db(6.0, -20.0, 1.0, 10.0), 0.0);

    // メイクアップは、そのぶんだけ足す。0 dB を超えても止めない。
    let mut compressor = Compressor::new(rate(), 0);
    compressor.set_ratio(1.0);
    compressor.set_makeup_db(12.0);
    compressor.reset();
    let output = run(&mut compressor, &[1.0; 100]);
    assert_close(output[99], db_to_gain(12.0), 1e-12, "makeup");
}

#[test]
fn compressor_attack_and_release_time_constants() {
    let mut compressor = Compressor::new(rate(), 0);
    compressor.set_threshold_db(-20.0);
    compressor.set_ratio(4.0);
    compressor.set_knee_db(0.0);
    compressor.set_attack(0.01);
    compressor.set_release(0.1);
    // 0 dB の入力: 落ち着く先は -15 dB。アタックの時間 (480 フレーム) で、その 63%。
    let output = run(&mut compressor, &[1.0; 480]);
    let after_attack = compressor.gain_reduction_db();
    let expected = -15.0 * (1.0 - 1.0 / E);
    println!("compressor: reduction 10 ms after a 0 dB step: {after_attack:.6} dB (expected {expected:.6})");
    assert_close(after_attack, expected, 1e-9, "attack");
    assert_close(
        gain_to_db(output[479]),
        expected,
        1e-9,
        "attack, measured on the audio",
    );

    run(&mut compressor, &vec![1.0; 96_000]);
    assert_close(compressor.gain_reduction_db(), -15.0, 1e-6, "settled");
    // 入力がしきい値の下へ落ちる: リリースの時間 (4800 フレーム) で、残りが 1/e。
    run(&mut compressor, &vec![0.001; 4800]);
    let after_release = compressor.gain_reduction_db();
    println!(
        "compressor: reduction 100 ms after the drop: {after_release:.6} dB (expected {:.6})",
        -15.0 / E
    );
    assert_close(after_release, -15.0 / E, 1e-6, "release");
}

#[test]
fn compressor_lookahead_delays_the_audio_and_sidechain_keys_the_gain() {
    let mut compressor = Compressor::new(rate(), 240);
    assert_eq!(compressor.latency_frames(), 240);
    compressor.set_threshold_db(-20.0);
    compressor.set_ratio(100.0);
    compressor.set_knee_db(0.0);
    compressor.set_attack(0.001);
    // しきい値より小さい音は、240 フレーム遅れて、そのまま出てくる。
    let quiet: Vec<f64> = (0..2000).map(|n| noise(n) * 0.05).collect();
    let output = run(&mut compressor, &quiet);
    assert!(output[..240].iter().all(|y| *y == 0.0));
    for n in 240..2000 {
        assert_eq!(output[n], quiet[n - 240]);
    }
    // 先読み: 大きな音が出てくる前に、ゲインが下がりはじめている。
    let mut input = vec![0.05; 2000];
    input[1000..].fill(1.0);
    compressor.reset();
    let output = run(&mut compressor, &input);
    let first_loud = output[1240];
    println!("compressor: first loud sample with 5 ms lookahead {first_loud:.4} (without: 1.0)");
    assert!(first_loud < 0.2);

    // サイドチェイン: 鍵が大きければ、小さな入力も下がる。鍵が小さければ、大きな入力もそのまま。
    let mut keyed = Compressor::new(rate(), 0);
    keyed.set_threshold_db(-20.0);
    keyed.set_ratio(4.0);
    keyed.set_knee_db(0.0);
    let mut output = [0.0; 2];
    for _ in 0..48_000 {
        output = keyed.process_keyed([0.01, 0.01], [1.0, 1.0]);
    }
    assert_close(
        gain_to_db(output[0] / 0.01),
        -15.0,
        1e-6,
        "ducked by the key",
    );
    for _ in 0..96_000 {
        output = keyed.process_keyed([2.0, 2.0], [0.001, 0.001]);
    }
    assert_close(output[0], 2.0, 1e-6, "loud input, quiet key");
}

#[test]
fn limiter_never_exceeds_its_ceiling() {
    println!("limiter: ceiling dB, lookahead -> peak in dB, peak out dB");
    for lookahead in [0.0, 0.001, 0.005] {
        for ceiling_db in [0.0, -1.0, -6.0, -20.0] {
            let mut limiter = Limiter::new(rate(), lookahead);
            limiter.set_ceiling_db(ceiling_db);
            limiter.set_release(0.05);
            let ceiling = db_to_gain(ceiling_db);
            let (mut peak_in, mut peak_out) = (0f64, 0f64);
            for n in 0..96_000 {
                // 雑音に、ときどき +26 dB の飛び出しと、長い大音量の区間を混ぜる。
                let burst = if n % 7919 == 0 { 20.0 } else { 1.0 };
                let swell = if (30_000..40_000).contains(&n) {
                    6.0
                } else {
                    0.7
                };
                let frame = [noise(n) * burst * swell, noise(n + 500_000) * swell];
                let output = limiter.process(frame);
                peak_in = peak_in.max(frame[0].abs()).max(frame[1].abs());
                peak_out = peak_out.max(output[0].abs()).max(output[1].abs());
                assert!(peak_out <= ceiling, "frame {n}: {output:?} > {ceiling}");
            }
            println!(
                "  {ceiling_db:+} dB, {lookahead} s -> in {:+.2} dB, out {:+.4} dB",
                gain_to_db(peak_in),
                gain_to_db(peak_out)
            );
            // 天井ぎりぎりまで使っている (下げすぎていない)。
            assert!(gain_to_db(peak_out) > ceiling_db - 0.5);
        }
    }
}

#[test]
fn limiter_is_transparent_below_the_ceiling_and_ramps_before_a_peak() {
    let lookahead = 240;
    let mut limiter = Limiter::new(rate(), 0.005);
    assert_eq!(limiter.latency_frames(), lookahead);
    // 天井より小さい音は、先読みのぶん遅れるだけで、ビット単位で同じ。
    let quiet: Vec<f64> = (0..5000).map(|n| noise(n) * 0.99).collect();
    let output = run(&mut limiter, &quiet);
    for n in lookahead..5000 {
        assert_eq!(output[n], quiet[n - lookahead]);
    }
    assert_eq!(limiter.gain_reduction_db(), 0.0);

    // 0.5 の中に 4.0 が 1 サンプル: 要るゲインは 0.25。
    limiter.reset();
    let peak_at = 2000;
    let mut input = vec![0.5; 20_000];
    input[peak_at] = 4.0;
    let output = run(&mut limiter, &input);
    let gain: Vec<f64> = (lookahead..20_000)
        .map(|n| output[n] / input[n - lookahead])
        .collect();
    // gain[k] は、入力の k フレームめに掛かったゲイン。
    assert_eq!(
        output[peak_at + lookahead],
        1.0,
        "the peak lands exactly on the ceiling"
    );
    assert!(gain[..peak_at - lookahead].iter().all(|g| *g == 1.0));
    let ramp = &gain[peak_at - lookahead - 1..=peak_at];
    let steepest = ramp
        .windows(2)
        .map(|pair| pair[0] - pair[1])
        .fold(0.0, f64::max);
    println!(
        "limiter: gain ramps 1.0 -> {:.4} over {lookahead} frames, steepest step {steepest:.6} (0.75 / 241 = {:.6})",
        gain[peak_at],
        0.75 / 241.0
    );
    assert!(ramp.windows(2).all(|pair| pair[1] <= pair[0]));
    assert!(steepest <= 0.75 / 241.0 + 1e-8);
    // リリース (100 ms): 山が過ぎてから 4800 フレームで、下げ幅が 1/e になる。
    let after = 1.0 - gain[peak_at + 4800];
    println!(
        "limiter: reduction 100 ms after the peak {after:.5} (0.75 / e = {:.5})",
        0.75 / E
    );
    assert_close(after, 0.75 / E, 0.01, "release");
    assert!(gain[peak_at..].windows(2).all(|pair| pair[1] >= pair[0]));
}

// ---- Adsr ----

#[test]
fn adsr_segments_take_exactly_their_time() {
    // アタック 10 ms = 480、ディケイ 20 ms = 960、サステイン 0.5、リリース 30 ms = 1440 フレーム。
    let mut adsr = Adsr::new(rate(), 0.01, 0.02, 0.5, 0.03);
    assert_eq!(adsr.tick(), 0.0);
    assert!(!adsr.is_active());
    adsr.gate_on();
    let mut values: Vec<f64> = (0..3000).map(|_| adsr.tick()).collect();
    assert_eq!(adsr.stage(), AdsrStage::Sustain);
    adsr.gate_off();
    values.extend((0..2000).map(|_| adsr.tick()));

    let first_peak = values.iter().position(|v| *v >= 1.0).expect("peak");
    let first_sustain = values.iter().position(|v| *v == 0.5).expect("sustain");
    let silent = 3000
        + values[3000..]
            .iter()
            .position(|v| *v == 0.0)
            .expect("silence");
    println!(
        "adsr: peak at frame {first_peak} (480), sustain at {first_sustain} (1440), silent {} frames after gate off (1440)",
        silent - 3000
    );
    assert_eq!(values[0], 0.0);
    assert_eq!((first_peak, values[480]), (480, 1.0));
    assert_eq!(first_sustain, 480 + 960);
    assert_eq!(silent, 3000 + 1440);
    // アタックは直線。
    for (n, value) in values[..=480].iter().enumerate() {
        assert_close(*value, n as f64 / 480.0, 1e-12, "attack");
    }
    // ディケイとリリースは指数の形で、単調に減る。真ん中の時刻で、幅の (√0.001 - 0.001) / 0.999。
    let halfway = (0.001f64.sqrt() - 0.001) / 0.999;
    assert!(values[480..=1440].windows(2).all(|pair| pair[1] < pair[0]));
    assert_close(values[480 + 480], 0.5 + 0.5 * halfway, 1e-9, "decay shape");
    assert!(values[1440..3000].iter().all(|v| *v == 0.5));
    assert_eq!(values[3000], 0.5);
    assert!(values[3000..=silent]
        .windows(2)
        .all(|pair| pair[1] < pair[0]));
    assert_close(values[3000 + 720], 0.5 * halfway, 1e-9, "release shape");
    assert!(values[silent..].iter().all(|v| *v == 0.0));
    assert_eq!(adsr.stage(), AdsrStage::Idle);
}

#[test]
fn adsr_gates_are_sample_accurate_and_never_jump() {
    let mut adsr = Adsr::new(rate(), 0.01, 0.02, 0.5, 0.03);
    let mut values = Vec::new();
    for n in 0..6000 {
        match n {
            1234 | 1500 | 4000 => adsr.gate_on(),
            1300 | 3000 => adsr.gate_off(),
            _ => {}
        }
        values.push(adsr.tick());
    }
    // ゲートを開けたフレームはまだ 0 で、次のフレームから上がる。
    assert!(values[..=1234].iter().all(|v| *v == 0.0));
    assert!(values[1235] > 0.0);
    // リリースの途中で開け直しても、閉じても、値は飛ばない。1 フレームの変化がいちばん大きいのは
    // ディケイの出だし (幅 0.5 を 960 フレームで、指数の形): 0.5 × (1 - 0.001^(1/960)) / 0.999。
    let steepest = values
        .windows(2)
        .map(|pair| (pair[1] - pair[0]).abs())
        .fold(0.0, f64::max);
    let decay_start = 0.5 * (1.0 - 0.001f64.powf(1.0 / 960.0)) / 0.999;
    println!(
        "adsr: steepest step across retriggers {steepest:.6} (start of the decay {decay_start:.6})"
    );
    assert!(steepest <= decay_start + 1e-12);

    // 時間 0 の区間は、その場で次へ進む。
    let mut instant = Adsr::new(rate(), 0.0, 0.0, 0.25, 0.0);
    instant.gate_on();
    assert_eq!(instant.tick(), 0.25);
    instant.gate_off();
    assert_eq!(instant.tick(), 0.0);
    let mut percussive = Adsr::new(rate(), 0.0, 0.01, 0.0, 0.0);
    percussive.gate_on();
    assert_eq!(percussive.tick(), 1.0);
}

// ---- Reverb ----

/// インパルス応答から、残響時間 (-5 dB から -35 dB までの傾きを 60 dB に延ばした値) を求める。
fn rt60(response: &[f64]) -> f64 {
    let mut remaining: Vec<f64> = response.iter().map(|x| x * x).collect();
    for n in (0..remaining.len() - 1).rev() {
        remaining[n] += remaining[n + 1];
    }
    let db = |n: usize| 10.0 * (remaining[n] / remaining[0]).log10();
    let cross = |level: f64| {
        (0..remaining.len())
            .find(|n| db(*n) <= level)
            .expect("decays")
    };
    (cross(-35.0) - cross(-5.0)) as f64 * 2.0 / SR
}

fn impulse_response(reverb: &mut Reverb, frames: usize) -> Vec<Frame> {
    reverb.reset();
    (0..frames)
        .map(|n| reverb.process(if n == 0 { [1.0, 1.0] } else { [0.0, 0.0] }))
        .collect()
}

#[test]
fn reverb_decay_time_matches_the_setting() {
    println!("reverb: decay setting, size -> measured RT60");
    for size in [0.0, 0.5, 1.0] {
        // (設定する残響時間, 応答を測る長さ = その 1.5 倍)
        for (decay, frames) in [(0.3, 21_600), (1.0, 72_000), (2.5, 180_000), (6.0, 432_000)] {
            let mut reverb = Reverb::new(rate());
            reverb.set_size(size);
            reverb.set_decay(decay);
            reverb.set_damping(0.0);
            reverb.set_mix(1.0);
            let response = impulse_response(&mut reverb, frames);
            let left: Vec<f64> = response.iter().map(|frame| frame[0]).collect();
            let measured = rt60(&left);
            println!("  {decay} s, size {size} -> {measured:.3} s");
            assert_close(measured, decay, decay * 0.1, "RT60");
        }
    }
}

#[test]
fn reverb_tail_is_stereo_and_damping_darkens_it() {
    let mut reverb = Reverb::new(rate());
    reverb.set_decay(2.0);
    reverb.set_damping(0.0);
    reverb.set_mix(1.0);
    // 左右に同じ音 (モノラル) を入れても、響きは左右で別々になる。
    let response = impulse_response(&mut reverb, 96_000);
    let tail = &response[2400..];
    let sum = |f: &dyn Fn(&Frame) -> f64| tail.iter().map(f).sum::<f64>();
    let (ll, rr, lr) = (
        sum(&|f| f[0] * f[0]),
        sum(&|f| f[1] * f[1]),
        sum(&|f| f[0] * f[1]),
    );
    let correlation = lr / (ll * rr).sqrt();
    let balance = 10.0 * (ll / rr).log10();
    println!(
        "reverb: left/right correlation of the tail {correlation:+.4}, balance {balance:+.2} dB"
    );
    assert!(correlation.abs() < 0.2);
    assert!(balance.abs() < 3.0);

    // ダンピング: 高域 (隣り合うサンプルの差) が、全体より早く減る。
    let brightness = |response: &[Frame]| {
        let late = &response[24_000..48_000];
        let high: f64 = late.windows(2).map(|p| (p[1][0] - p[0][0]).powi(2)).sum();
        let all: f64 = late.iter().map(|f| f[0] * f[0]).sum();
        10.0 * (high / all).log10()
    };
    let bright = brightness(&response);
    reverb.set_damping(0.8);
    let dark = brightness(&impulse_response(&mut reverb, 96_000));
    println!("reverb: high/all energy 0.5-1 s into the tail: damping 0 {bright:+.1} dB, damping 0.8 {dark:+.1} dB");
    assert!(dark < bright - 10.0);

    // ミックス 0 は元の音そのまま。0 dB を超えていても止めない。
    reverb.set_mix(0.0);
    reverb.reset();
    for n in 0..5000 {
        let frame = [noise(n) * 5.0, noise(n + 9999) * 5.0];
        assert_eq!(reverb.process(frame), frame);
    }
}

// ---- Chorus ----

#[test]
fn chorus_sweeps_the_delay_around_its_centre_in_quadrature() {
    let centre = CHORUS_CENTER_SECONDS * SR;
    let depth = CHORUS_DEPTH_SECONDS * SR;
    let mut chorus = Chorus::new(rate());
    chorus.set_rate_hz(2.0);
    chorus.set_depth(1.0);
    chorus.set_mix(1.0);
    chorus.reset();
    // 入力が直線 (x[n] = n × 傾き) なら、補間は正確なので、出力から「いまの遅れ」が逆算できる。
    let slope = 1e-3;
    let mut worst = 0f64;
    let (mut shortest, mut longest) = (f64::MAX, 0f64);
    for n in 0..72_000 {
        let x = f64::from(n) * slope;
        let output = chorus.process([x, x]);
        if n < 2000 {
            continue;
        }
        let phase = f64::from(n) * 2.0 / SR;
        for (y, offset) in output.iter().zip([0.0, 0.25]) {
            let delay = f64::from(n) - y / slope;
            let expected = centre + depth * (TAU * (phase + offset)).sin();
            worst = worst.max((delay - expected).abs());
            shortest = shortest.min(delay);
            longest = longest.max(delay);
        }
    }
    println!(
        "chorus: delay sweeps {shortest:.2}..{longest:.2} frames (expected {:.0}..{:.0}), largest error {worst:.2e} frames",
        centre - depth,
        centre + depth
    );
    assert!(worst < 1e-6);
    assert_close(shortest, centre - depth, 1e-3, "shortest delay");
    assert_close(longest, centre + depth, 1e-3, "longest delay");
}

#[test]
fn chorus_without_depth_is_a_plain_delay_and_without_mix_is_dry() {
    let mut chorus = Chorus::new(rate());
    chorus.set_depth(0.0);
    chorus.set_mix(1.0);
    chorus.reset();
    let mut input = vec![0.0; 2000];
    input[0] = 3.0;
    let output = run(&mut chorus, &input);
    assert_eq!(output.iter().position(|y| *y != 0.0), Some(576));
    assert_eq!(output[576], 3.0);

    chorus.set_depth(1.0);
    chorus.set_feedback(0.9);
    chorus.set_mix(0.0);
    chorus.reset();
    for n in 0..5000 {
        let frame = [noise(n) * 5.0, noise(n + 9999) * 5.0];
        assert_eq!(chorus.process(frame), frame);
    }
}

// ---- Saturator ----

#[test]
fn saturation_curves_are_odd_monotonic_and_bounded() {
    for shape in [SaturatorShape::Tanh, SaturatorShape::SoftClip] {
        let mut previous = saturate(shape, -100.0);
        assert_eq!(previous, -1.0);
        let mut steepest = 0f64;
        for i in -100_000..=100_000 {
            let x = f64::from(i) / 1000.0;
            let y = saturate(shape, x);
            assert_eq!(saturate(shape, -x), -y, "{shape:?} is not odd at {x}");
            assert!(y >= previous, "{shape:?} is not monotonic at {x}");
            assert!(y.abs() <= 1.0);
            steepest = steepest.max((y - previous) * 1000.0);
            previous = y;
        }
        assert_eq!(saturate(shape, 0.0), 0.0);
        // 0 のまわりでは傾き 1 (小さな音はそのまま)。それより急なところはない。
        assert_close(saturate(shape, 1e-6) / 1e-6, 1.0, 1e-9, "slope at 0");
        println!("saturator: {shape:?} steepest slope {steepest:.6}");
        assert!(steepest <= 1.0 + 1e-9);
    }
    assert_eq!(saturate(SaturatorShape::SoftClip, 1.5), 1.0);
    assert_eq!(saturate(SaturatorShape::SoftClip, 7.0), 1.0);
}

#[test]
fn saturator_is_odd_and_monotonic_through_the_processor() {
    for oversampling in [Oversampling::Off, Oversampling::TwoTimes] {
        for shape in [SaturatorShape::Tanh, SaturatorShape::SoftClip] {
            let build = || {
                let mut saturator = Saturator::new(rate(), oversampling);
                saturator.set_shape(shape);
                saturator.set_drive_db(18.0);
                saturator.set_output_db(-3.0);
                saturator.reset();
                saturator
            };
            // 奇対称: 入力の符号を反転すると、出力もちょうど反転する。
            let (mut plus, mut minus) = (build(), build());
            for n in 0..5000 {
                let x = noise(n) * 2.0;
                let (a, b) = (plus.process([x, x]), minus.process([-x, -x]));
                assert_eq!(a[0], -b[0]);
            }
            // 単調: 一定の入力を大きくしていくと、落ち着いた出力は減らない。±1 × 出力ゲインを超えない。
            let mut previous = f64::MIN;
            for i in -40..=40 {
                let x = f64::from(i) / 10.0;
                let mut saturator = build();
                let settled = run(&mut saturator, &[x; 200])[199];
                assert!(
                    settled >= previous - 1e-9,
                    "{oversampling:?} {shape:?} at {x}"
                );
                assert!(settled.abs() <= db_to_gain(-3.0) * (1.0 + 1e-3));
                previous = settled;
            }
        }
    }
}

/// `signal` の最後の `WINDOW` フレームのうち、`keep` の周波数以外の成分のパワー (dB)。
fn power_outside_db(signal: &[f64], keep: &[f64]) -> f64 {
    let tail = &signal[signal.len() - WINDOW..];
    let total: f64 = tail.iter().map(|x| x * x).sum::<f64>() / WINDOW as f64;
    let kept: f64 = keep
        .iter()
        .map(|f| amplitude(signal, *f).powi(2) / 2.0)
        .sum();
    10.0 * (total - kept).max(1e-30).log10()
}

#[test]
fn oversampling_reduces_aliasing_and_reports_its_latency() {
    // 7 kHz を歪ませる。本物の倍音は 21 kHz だけ (それより上はナイキスト周波数を超える) で、
    // 7 kHz と 21 kHz 以外に出てきた成分は、すべて折り返し。
    let input = sine(7000.0, 0.5, 48_000);
    let mut aliasing = Vec::new();
    for oversampling in [Oversampling::Off, Oversampling::TwoTimes] {
        let mut saturator = Saturator::new(rate(), oversampling);
        saturator.set_drive_db(12.0);
        saturator.reset();
        let output = run(&mut saturator, &input);
        aliasing.push(power_outside_db(&output, &[7000.0, 21_000.0]));
    }
    println!(
        "saturator: aliasing of a 7 kHz sine at +12 dB drive: off {:+.1} dB, 2x {:+.1} dB",
        aliasing[0], aliasing[1]
    );
    assert!(aliasing[1] < aliasing[0] - 30.0);

    // 小さな音 (歪まない大きさ) は、遅れるだけで変わらない。
    let mut saturator = Saturator::new(rate(), Oversampling::TwoTimes);
    assert_eq!(saturator.latency_frames(), OVERSAMPLING_LATENCY_FRAMES);
    assert_eq!(
        Saturator::new(rate(), Oversampling::Off).latency_frames(),
        0
    );
    let quiet = sine(1000.0, 1e-3, 9600);
    let output = run(&mut saturator, &quiet);
    let worst = (1000..9600)
        .map(|n| (output[n] - quiet[n - OVERSAMPLING_LATENCY_FRAMES]).abs())
        .fold(0.0, f64::max);
    println!(
        "saturator: 2x, 1 kHz at -60 dB, largest error against the delayed input {:.1} dB",
        gain_to_db(worst / 1e-3)
    );
    assert!(worst < 1e-3 * 1e-3);
    println!("saturator: 2x passband (small signal):");
    for freq in [100.0, 5000.0, 10_000.0, 15_000.0, 18_000.0] {
        saturator.reset();
        let output = run(&mut saturator, &sine(freq, 1e-3, 9600));
        let gain = gain_to_db(amplitude(&output, freq) / 1e-3);
        println!("  {freq} Hz: {gain:+.4} dB");
        assert!(gain.abs() < 0.05);
    }
}

// ---- どの部品にも共通の契約 ----

#[test]
fn nothing_but_the_limiter_and_saturator_limits_the_level() {
    // +20 dB の正弦波。部品を「何もしない」設定にすると、ピークはそのまま出てくる。
    let loud = sine(1000.0, 10.0, 9600);
    let peak = |signal: &[f64]| signal.iter().fold(0f64, |peak, x| peak.max(x.abs()));

    let mut biquad = Biquad::new(rate(), BiquadParams::FLAT);
    assert_close(peak(&run(&mut biquad, &loud)), 10.0, 1e-9, "biquad");
    let mut boosted = Biquad::new(
        rate(),
        BiquadParams {
            kind: BiquadKind::Peaking,
            freq_hz: 1000.0,
            q: 1.0,
            gain_db: 12.0,
        },
    );
    let boosted_peak = peak(&run(&mut boosted, &loud));
    println!(
        "level: a +20 dB sine through a +12 dB peak filter peaks at {:+.2} dB",
        gain_to_db(boosted_peak)
    );
    assert_close(gain_to_db(boosted_peak), 32.0, 0.1, "boosted biquad");
    assert_close(peak(&run(&mut Eq::new(rate()), &loud)), 10.0, 1e-9, "eq");

    let mut delay = Delay::new(rate(), 4800);
    delay.set_feedback(0.9);
    delay.set_delay_frames(48.0);
    delay.reset();
    let echoing = peak(&run(&mut delay, &sine(1000.0, 10.0, 96_000)));
    println!(
        "level: a +20 dB sine through a resonating delay (feedback 0.9) peaks at {:+.2} dB",
        gain_to_db(echoing)
    );
    assert_close(echoing, 100.0, 1.0, "delay resonance: 10 / (1 - 0.9)");

    let mut compressor = Compressor::new(rate(), 0);
    compressor.set_ratio(1.0);
    assert_close(peak(&run(&mut compressor, &loud)), 10.0, 1e-9, "compressor");

    let mut reverb = Reverb::new(rate());
    reverb.set_mix(1.0);
    reverb.set_decay(10.0);
    let wet = peak(&run(&mut reverb, &sine(1000.0, 10.0, 96_000)));
    println!(
        "level: a +20 dB sine through the reverb (wet only, 10 s) peaks at {:+.2} dB",
        gain_to_db(wet)
    );
    assert!(wet > 1.0);

    let mut chorus = Chorus::new(rate());
    chorus.set_depth(0.0);
    chorus.set_mix(1.0);
    chorus.reset();
    assert_close(peak(&run(&mut chorus, &loud)), 10.0, 1e-9, "chorus");

    // 止めるのは、この 2 つだけ。
    let mut limiter = Limiter::new(rate(), 0.005);
    assert!(peak(&run(&mut limiter, &loud)) <= 1.0);
    let mut saturator = Saturator::new(rate(), Oversampling::Off);
    assert!(peak(&run(&mut saturator, &loud)) <= 1.0);
}

#[test]
fn tails_reach_exact_silence_without_passing_through_denormals() {
    // 音を止めたあと、残響は 0 に着く。途中でデノーマル数 (とても遅い計算になる値) を出さない。
    let mut biquad = Biquad::new(
        rate(),
        BiquadParams {
            kind: BiquadKind::LowPass,
            freq_hz: 200.0,
            q: 5.0,
            gain_db: 0.0,
        },
    );
    let mut delay = Delay::new(rate(), 4800);
    delay.set_delay_frames(8.0);
    delay.set_feedback(0.9);
    delay.reset();
    let mut reverb = Reverb::new(rate());
    reverb.set_decay(0.1);
    reverb.set_mix(1.0);
    reverb.reset();
    let mut chorus = Chorus::new(rate());
    chorus.set_feedback(0.5);
    chorus.set_mix(1.0);
    chorus.reset();
    let mut compressor = Compressor::new(rate(), 16);
    compressor.set_release(0.001);
    let mut eq = Eq::new(rate());
    eq.set_band(
        EqBand::LowMid,
        BiquadParams {
            kind: BiquadKind::Peaking,
            freq_hz: 300.0,
            q: 8.0,
            gain_db: 18.0,
        },
    );
    eq.reset();
    let mut processors: [(&str, &mut dyn Processor); 6] = [
        ("biquad", &mut biquad),
        ("eq", &mut eq),
        ("delay", &mut delay),
        ("reverb", &mut reverb),
        ("chorus", &mut chorus),
        ("compressor", &mut compressor),
    ];
    println!("denormals: frames of silence until the output is exactly 0");
    for (name, processor) in &mut processors {
        for n in 0..4800 {
            processor.process([noise(n), noise(n + 31_337)]);
        }
        let mut last_sound = 0;
        for n in 0..480_000 {
            let output = processor.process([0.0, 0.0]);
            for x in output {
                assert!(!x.is_subnormal(), "{name}: denormal {x:e} at frame {n}");
                if x != 0.0 {
                    last_sound = n;
                }
            }
        }
        println!("  {name}: {last_sound}");
        assert!(last_sound < 400_000, "{name} never became silent");
    }

    let mut follower = EnvelopeFollower::new(rate(), Detector::Rms, 0.0, 0.001);
    follower.process([1.0, 1.0]);
    let levels: Vec<f64> = (0..48_000).map(|_| follower.process([0.0, 0.0])).collect();
    assert!(levels.iter().all(|level| !level.is_subnormal()));
    assert_eq!(levels[47_999], 0.0);
}
