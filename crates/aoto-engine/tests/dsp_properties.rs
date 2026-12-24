//! `aoto_engine::dsp` のすべての部品が守る性質を、ランダムな入力・設定・ブロックの切り方で検査する。
//!
//! - **ブロックの切り方で出力が変わらない。** 同じ入力と、同じフレームでの同じ設定変更なら、
//!   ブロックをどう切っても (切れめごとに同じ設定をもう一度入れても) 出力はビット単位で同じ。
//! - **出力は有限。** 入力が有限なら、設定が範囲の外でも NaN でも、出力は有限。
//!
//! 落ちたら、テストの期待値ではなく部品を直す: 状態をフレーム単位で進める (ブロックの長さを計算に使わない)、
//! 同じ値の再設定を無視する、設定を範囲に寄せる。部品を足したら、ここにも足す
//! (足し忘れは `aoto-harness` の `tests/dsp_blocks.rs` が知らせる)。

#![cfg(test)]

use aoto_core::{SampleRate, MAX_SAMPLE_RATE_HZ, MIN_SAMPLE_RATE_HZ};
use aoto_engine::dsp::{
    Adsr, Biquad, BiquadKind, BiquadParams, Chorus, Coefficients, Compressor, Delay, DelayLine,
    Detector, EnvelopeFollower, Eq, EqBand, Frame, Interpolation, Limiter, Oversampling, Processor,
    Reverb, Saturator, SaturatorShape, Smoother, Smoothing,
};
use proptest::prelude::*;

const RATES: [u32; 5] = [
    MIN_SAMPLE_RATE_HZ,
    44_100,
    48_000,
    192_000,
    MAX_SAMPLE_RATE_HZ,
];
const MAX_FRAMES: usize = 700;
const KINDS: [BiquadKind; 6] = [
    BiquadKind::Peaking,
    BiquadKind::LowShelf,
    BiquadKind::HighShelf,
    BiquadKind::LowPass,
    BiquadKind::HighPass,
    BiquadKind::Notch,
];

/// 1 回の設定変更。`values` は 0〜1 を少しはみ出す数 (ときどき NaN や無限大) で、部品ごとに範囲へ引き伸ばして使う。
#[derive(Debug, Clone)]
struct Knobs {
    values: [f64; 6],
    choice: usize,
}

impl Knobs {
    /// `index` 番めの値を `min..max` へ引き伸ばす。範囲の外にもはみ出す。
    fn at(&self, index: usize, min: f64, max: f64) -> f64 {
        min + (max - min) * self.values[index]
    }
}

#[derive(Debug, Clone)]
struct Scenario {
    rate: SampleRate,
    input: Vec<Frame>,
    /// (何フレームめの直前に, どう変えるか)。フレーム順。
    changes: Vec<(usize, Knobs)>,
    /// ブロックの切れめ (設定変更のフレームとは別に、ここでも切る)。
    cuts: Vec<usize>,
}

fn knob() -> impl Strategy<Value = f64> {
    prop_oneof![
        8 => -0.25..1.25f64,
        1 => Just(0.0),
        1 => Just(1.0),
        1 => prop_oneof![
            Just(f64::NAN),
            Just(f64::INFINITY),
            Just(f64::NEG_INFINITY),
            Just(1e300),
            Just(-1e300)
        ],
    ]
}

fn knobs() -> impl Strategy<Value = Knobs> {
    (prop::array::uniform6(knob()), 0..64usize)
        .prop_map(|(values, choice)| Knobs { values, choice })
}

/// 有限な入力。ふつうの大きさ、0 dB を大きく超える値、f64 の端、デノーマル数を混ぜる。
fn sample() -> impl Strategy<Value = f64> {
    prop_oneof![
        10 => -1.0..1.0f64,
        2 => -1e6..1e6f64,
        1 => Just(0.0),
        1 => prop_oneof![
            Just(f64::MAX),
            Just(f64::MIN),
            Just(1e300),
            Just(-1e200),
            Just(f64::MIN_POSITIVE),
            Just(5e-324),
            Just(-1e-310)
        ],
    ]
}

fn scenario() -> impl Strategy<Value = Scenario> {
    (
        prop::sample::select(RATES.to_vec()),
        prop::collection::vec([sample(), sample()], 1..MAX_FRAMES),
        prop::collection::vec((0..MAX_FRAMES, knobs()), 0..6),
        prop::collection::vec(0..MAX_FRAMES, 0..12),
    )
        .prop_map(|(hz, input, mut changes, cuts)| {
            changes.sort_by_key(|(frame, _)| *frame);
            Scenario {
                rate: SampleRate::new(hz).expect("sample rate"),
                input,
                changes,
                cuts,
            }
        })
}

/// 部品への働きかけ。
struct Driver<Apply, Trigger, Step> {
    /// 設定を入れる (`set_*`)。同じ値を何度入れても結果が変わらないはずのもの。
    apply: Apply,
    /// 1 度きりの出来事 (`reset`、ゲートの開け閉め)。設定変更のフレームでだけ起こす。
    trigger: Trigger,
    /// 1 フレーム進める。
    step: Step,
}

fn no_trigger<B>(_: &mut B, _: &Knobs) {}

/// 1 フレームずつ処理する。設定変更は、そのフレームの直前に 1 度だけ入れる。
fn frame_by_frame<B>(
    scenario: &Scenario,
    mut block: B,
    driver: &Driver<
        impl Fn(&mut B, &Knobs),
        impl Fn(&mut B, &Knobs),
        impl Fn(&mut B, Frame) -> Frame,
    >,
) -> Vec<Frame> {
    let mut changes = scenario.changes.iter().peekable();
    let mut output = Vec::with_capacity(scenario.input.len());
    for (frame, input) in scenario.input.iter().enumerate() {
        while let Some((_, change)) = changes.next_if(|(at, _)| *at <= frame) {
            (driver.apply)(&mut block, change);
            (driver.trigger)(&mut block, change);
        }
        output.push((driver.step)(&mut block, *input));
    }
    output
}

/// ブロックに切って処理する。ブロックの先頭ごとに、いま効いている設定をもう一度入れる
/// (ホストがブロックごとに設定を渡してくるのと同じ)。
fn block_by_block<B>(
    scenario: &Scenario,
    mut block: B,
    driver: &Driver<
        impl Fn(&mut B, &Knobs),
        impl Fn(&mut B, &Knobs),
        impl Fn(&mut B, Frame) -> Frame,
    >,
) -> Vec<Frame> {
    let len = scenario.input.len();
    let mut starts: Vec<usize> = scenario
        .cuts
        .iter()
        .chain(scenario.changes.iter().map(|(frame, _)| frame))
        .copied()
        .filter(|frame| *frame < len)
        .chain([0])
        .collect();
    starts.sort_unstable();
    starts.dedup();
    let mut current: Option<&Knobs> = None;
    let mut changes = scenario.changes.iter().peekable();
    let mut output = Vec::with_capacity(len);
    for (index, start) in starts.iter().enumerate() {
        let end = starts.get(index + 1).copied().unwrap_or(len);
        let mut fresh = false;
        while let Some((_, change)) = changes.next_if(|(at, _)| at <= start) {
            (driver.apply)(&mut block, change);
            (driver.trigger)(&mut block, change);
            current = Some(change);
            fresh = true;
        }
        if let (false, Some(change)) = (fresh, current) {
            (driver.apply)(&mut block, change);
        }
        for input in &scenario.input[*start..end] {
            output.push((driver.step)(&mut block, *input));
        }
    }
    output
}

/// 32-bit にする。32-bit で表せる端は超えない (`process_interleaved` と同じ決まり)。
#[expect(
    clippy::cast_possible_truncation,
    reason = "桁を落とすのがこの関数の役目"
)]
fn to_f32(x: f64) -> f32 {
    x.clamp(f64::from(f32::MIN), f64::from(f32::MAX)) as f32
}

fn bits(frames: &[Frame]) -> Vec<[u64; 2]> {
    frames.iter().map(|frame| frame.map(f64::to_bits)).collect()
}

/// 2 つの性質をまとめて検査する。
fn check<B>(
    scenario: &Scenario,
    build: impl Fn(SampleRate) -> B,
    driver: Driver<
        impl Fn(&mut B, &Knobs),
        impl Fn(&mut B, &Knobs),
        impl Fn(&mut B, Frame) -> Frame,
    >,
) -> Result<(), TestCaseError> {
    let whole = frame_by_frame(scenario, build(scenario.rate), &driver);
    for (frame, output) in whole.iter().enumerate() {
        prop_assert!(
            output.iter().all(|x| x.is_finite()),
            "frame {frame}: output {output:?} is not finite (input {:?})",
            scenario.input[frame]
        );
    }
    let split = block_by_block(scenario, build(scenario.rate), &driver);
    prop_assert_eq!(
        bits(&whole),
        bits(&split),
        "the output depends on how the input was cut into blocks"
    );
    Ok(())
}

/// [`Processor`] を実装した部品: `process_block` と `process` が同じ結果になることも確かめる。
fn check_processor<P: Processor>(
    scenario: &Scenario,
    build: impl Fn(SampleRate) -> P,
    apply: impl Fn(&mut P, &Knobs),
) -> Result<(), TestCaseError> {
    check(
        scenario,
        &build,
        Driver {
            apply: &apply,
            trigger: no_trigger,
            step: |p: &mut P, frame| p.process(frame),
        },
    )?;

    let mut by_frame = build(scenario.rate);
    let mut by_block = build(scenario.rate);
    let mut by_f32 = build(scenario.rate);
    if let Some((_, change)) = scenario.changes.first() {
        apply(&mut by_frame, change);
        apply(&mut by_block, change);
        apply(&mut by_f32, change);
    }
    let expected: Vec<Frame> = scenario
        .input
        .iter()
        .map(|frame| by_frame.process(*frame))
        .collect();
    let mut frames = scenario.input.clone();
    by_block.process_block(&mut frames);
    prop_assert_eq!(bits(&expected), bits(&frames));

    // 32-bit の入口: 入力を f32 に丸めたものを process に通したのと同じで、無限大にならない。
    let mut interleaved: Vec<f32> = scenario
        .input
        .iter()
        .flatten()
        .map(|x| to_f32(x.clamp(-1e30, 1e30)))
        .collect();
    let mut reference = build(scenario.rate);
    if let Some((_, change)) = scenario.changes.first() {
        apply(&mut reference, change);
    }
    let expected: Vec<f32> = interleaved
        .chunks(2)
        .flat_map(|frame| reference.process([f64::from(frame[0]), f64::from(frame[1])]))
        .map(to_f32)
        .collect();
    by_f32.process_interleaved(&mut interleaved);
    prop_assert!(interleaved.iter().all(|x| x.is_finite()));
    prop_assert_eq!(
        expected.iter().map(|x| x.to_bits()).collect::<Vec<_>>(),
        interleaved.iter().map(|x| x.to_bits()).collect::<Vec<_>>()
    );
    Ok(())
}

fn biquad_params(knobs: &Knobs, offset: usize) -> BiquadParams {
    BiquadParams {
        kind: KINDS[(knobs.choice + offset) % KINDS.len()],
        freq_hz: knobs.at(offset % 3, -100.0, 400_000.0),
        q: knobs.at(3, 0.0, 60.0),
        gain_db: knobs.at(4 + offset % 2, -50.0, 50.0),
    }
}

fn config() -> ProptestConfig {
    ProptestConfig::with_cases(96)
}

proptest! {
    #![proptest_config(config())]

    #[test]
    fn smoother(scenario in scenario(), seconds in knob(), linear in any::<bool>()) {
        let kind = if linear { Smoothing::Linear } else { Smoothing::OnePole };
        check(
            &scenario,
            |rate| Smoother::new(rate, kind, seconds * 0.02, 0.5),
            Driver {
                apply: |smoother: &mut Smoother, knobs: &Knobs| {
                    smoother.set_target(knobs.at(0, -10.0, 10.0));
                },
                trigger: |smoother: &mut Smoother, knobs: &Knobs| {
                    if knobs.choice.is_multiple_of(7) {
                        smoother.reset();
                    }
                },
                step: |smoother: &mut Smoother, _| [smoother.tick(), smoother.current()],
            },
        )?;
    }

    #[test]
    fn biquad(scenario in scenario()) {
        check_processor(
            &scenario,
            |rate| Biquad::new(rate, BiquadParams::FLAT),
            |biquad, knobs| biquad.set_params(biquad_params(knobs, 0)),
        )?;
    }

    #[test]
    fn coefficients(rate in prop::sample::select(RATES.to_vec()), knobs in knobs(), freq in 0.0..400_000f64) {
        let rate = SampleRate::new(rate).expect("sample rate");
        let params = biquad_params(&knobs, 0);
        let c: Coefficients = Coefficients::design(params, rate);
        for value in [c.b0, c.b1, c.b2, c.a1, c.a2] {
            prop_assert!(value.is_finite(), "{params:?} -> {c:?}");
        }
        // 安定の条件 (極が単位円の内側): |a2| < 1 かつ |a1| < 1 + a2。
        prop_assert!(c.a2.abs() < 1.0 && c.a1.abs() < 1.0 + c.a2, "{params:?} -> {c:?}");
        prop_assert!(!c.magnitude_db(freq, rate).is_nan());
        prop_assert_eq!(params.clamped(rate), params.clamped(rate).clamped(rate));
    }

    #[test]
    fn eq(scenario in scenario()) {
        check_processor(&scenario, Eq::new, |eq, knobs| {
            for (offset, band) in EqBand::ALL.into_iter().enumerate() {
                eq.set_band(band, biquad_params(knobs, offset));
            }
        })?;
    }

    #[test]
    fn delay_line(scenario in scenario(), max in 0..600usize) {
        check(
            &scenario,
            |_| (DelayLine::new(max), 0.0, Interpolation::Linear),
            Driver {
                apply: |(_, delay, interpolation): &mut (DelayLine, f64, Interpolation), knobs: &Knobs| {
                    *delay = knobs.at(0, -10.0, 700.0);
                    *interpolation = if knobs.choice.is_multiple_of(2) {
                        Interpolation::Linear
                    } else {
                        Interpolation::Cubic
                    };
                },
                trigger: |(line, _, _): &mut (DelayLine, f64, Interpolation), knobs: &Knobs| {
                    if knobs.choice.is_multiple_of(9) {
                        line.reset();
                    }
                },
                step: |(line, delay, interpolation): &mut (DelayLine, f64, Interpolation), frame: Frame| {
                    // 補間は掛け算と足し算なので、f64 の端に近い値どうしではあふれる。あふれない大きさだけを書く
                    // (あふれたときに無音へ戻すのは、遅延線を使う側の Delay などの役目)。
                    line.write(frame[0].clamp(-1e100, 1e100));
                    [line.read(*delay, *interpolation), line.tap(line.max_delay() / 2)]
                },
            },
        )?;
    }

    #[test]
    fn delay(scenario in scenario(), max in 0..2000usize) {
        check_processor(
            &scenario,
            |rate| Delay::new(rate, max),
            |delay, knobs| {
                delay.set_delay_frames(knobs.at(0, -5.0, 2500.0));
                delay.set_feedback(knobs.at(1, -1.5, 1.5));
                delay.set_mix(knobs.at(2, -0.5, 1.5));
            },
        )?;
    }

    #[test]
    fn envelope_follower(scenario in scenario()) {
        check(
            &scenario,
            |rate| EnvelopeFollower::new(rate, Detector::Peak, 0.001, 0.01),
            Driver {
                apply: |follower: &mut EnvelopeFollower, knobs: &Knobs| {
                    follower.set_detector(if knobs.choice.is_multiple_of(2) { Detector::Peak } else { Detector::Rms });
                    follower.set_attack(knobs.at(0, -0.01, 0.05));
                    follower.set_release(knobs.at(1, -0.01, 0.05));
                },
                trigger: |follower: &mut EnvelopeFollower, knobs: &Knobs| {
                    if knobs.choice.is_multiple_of(9) {
                        follower.reset();
                    }
                },
                step: |follower: &mut EnvelopeFollower, frame: Frame| {
                    [follower.process(frame), follower.process_level(frame[1])]
                },
            },
        )?;
    }

    #[test]
    fn compressor(scenario in scenario(), lookahead in 0..300usize) {
        check_processor(
            &scenario,
            |rate| Compressor::new(rate, lookahead),
            |compressor, knobs| {
                compressor.set_threshold_db(knobs.at(0, -100.0, 20.0));
                compressor.set_ratio(knobs.at(1, 0.0, 150.0));
                compressor.set_knee_db(knobs.at(2, -5.0, 30.0));
                compressor.set_makeup_db(knobs.at(3, -40.0, 50.0));
                compressor.set_attack(knobs.at(4, -0.01, 0.05));
                compressor.set_release(knobs.at(5, -0.01, 0.05));
            },
        )?;
        // サイドチェインの入口も同じ性質を守る。
        check(
            &scenario,
            |rate| Compressor::new(rate, lookahead),
            Driver {
                apply: |compressor: &mut Compressor, knobs: &Knobs| {
                    compressor.set_threshold_db(knobs.at(0, -100.0, 20.0));
                },
                trigger: no_trigger,
                step: |compressor: &mut Compressor, frame: Frame| {
                    compressor.process_keyed(frame, [frame[1], frame[0] * 3.0])
                },
            },
        )?;
    }

    #[test]
    fn limiter(scenario in scenario(), lookahead in -0.001..0.004f64) {
        check_processor(
            &scenario,
            |rate| Limiter::new(rate, lookahead),
            |limiter, knobs| {
                limiter.set_ceiling_db(knobs.at(0, -70.0, 10.0));
                limiter.set_release(knobs.at(1, -0.01, 0.05));
            },
        )?;
        // どんな入力と設定でも、出力は天井を超えない。
        let mut limiter = Limiter::new(scenario.rate, lookahead);
        let mut changes = scenario.changes.iter().peekable();
        for (frame, input) in scenario.input.iter().enumerate() {
            while let Some((_, knobs)) = changes.next_if(|(at, _)| *at <= frame) {
                limiter.set_ceiling_db(knobs.at(0, -70.0, 10.0));
                limiter.set_release(knobs.at(1, -0.01, 0.05));
            }
            let output = limiter.process(*input);
            prop_assert!(
                output.iter().all(|x| x.abs() <= limiter.ceiling()),
                "frame {frame}: {output:?} exceeds the ceiling {}",
                limiter.ceiling()
            );
        }
    }

    #[test]
    fn adsr(scenario in scenario()) {
        check(
            &scenario,
            |rate| Adsr::new(rate, 0.001, 0.002, 0.5, 0.003),
            Driver {
                apply: |adsr: &mut Adsr, knobs: &Knobs| {
                    adsr.set_attack(knobs.at(0, -0.001, 0.01));
                    adsr.set_decay(knobs.at(1, -0.001, 0.01));
                    adsr.set_sustain(knobs.at(2, -0.5, 1.5));
                    adsr.set_release(knobs.at(3, -0.001, 0.01));
                },
                trigger: |adsr: &mut Adsr, knobs: &Knobs| match knobs.choice % 4 {
                    0 | 1 => adsr.gate_on(),
                    2 => adsr.gate_off(),
                    _ => adsr.reset(),
                },
                step: |adsr: &mut Adsr, _| {
                    let level = adsr.tick();
                    assert!((0.0..=1.0).contains(&level), "level {level} left 0..=1");
                    [level, adsr.level()]
                },
            },
        )?;
    }

    #[test]
    fn reverb(scenario in scenario()) {
        check_processor(&scenario, Reverb::new, |reverb, knobs| {
            reverb.set_size(knobs.at(0, -0.5, 1.5));
            reverb.set_decay(knobs.at(1, -1.0, 40.0));
            reverb.set_damping(knobs.at(2, -0.5, 1.5));
            reverb.set_mix(knobs.at(3, -0.5, 1.5));
        })?;
    }

    #[test]
    fn chorus(scenario in scenario()) {
        check_processor(&scenario, Chorus::new, |chorus, knobs| {
            chorus.set_rate_hz(knobs.at(0, -1.0, 20.0));
            chorus.set_depth(knobs.at(1, -0.5, 1.5));
            chorus.set_feedback(knobs.at(2, -1.5, 1.5));
            chorus.set_mix(knobs.at(3, -0.5, 1.5));
        })?;
    }

    #[test]
    fn saturator(scenario in scenario(), oversample in any::<bool>()) {
        let oversampling = if oversample { Oversampling::TwoTimes } else { Oversampling::Off };
        check_processor(
            &scenario,
            |rate| Saturator::new(rate, oversampling),
            |saturator, knobs| {
                saturator.set_shape(if knobs.choice.is_multiple_of(2) {
                    SaturatorShape::Tanh
                } else {
                    SaturatorShape::SoftClip
                });
                saturator.set_drive_db(knobs.at(0, -10.0, 60.0));
                saturator.set_output_db(knobs.at(1, -60.0, 30.0));
            },
        )?;
    }
}

/// 長く鳴らしても有限: どの部品も、いちばん荒い設定で 0 dB を超える音を 20 秒通す。
#[test]
fn extreme_settings_stay_finite_for_a_long_time() {
    let rate = SampleRate::new(48_000).expect("sample rate");
    let mut delay = Delay::new(rate, 4800);
    delay.set_delay_frames(1.0);
    delay.set_feedback(2.0);
    let mut reverb = Reverb::new(rate);
    reverb.set_decay(1e9);
    reverb.set_size(1.0);
    reverb.set_damping(0.0);
    reverb.set_mix(1.0);
    let mut chorus = Chorus::new(rate);
    chorus.set_feedback(2.0);
    chorus.set_depth(1.0);
    chorus.set_rate_hz(100.0);
    let mut biquad = Biquad::new(rate, BiquadParams::FLAT);
    biquad.set_params(BiquadParams {
        kind: BiquadKind::Peaking,
        freq_hz: 1000.0,
        q: 1e9,
        gain_db: 1e9,
    });
    let mut processors: [(&str, &mut dyn Processor); 4] = [
        ("delay", &mut delay),
        ("reverb", &mut reverb),
        ("chorus", &mut chorus),
        ("biquad", &mut biquad),
    ];
    for (name, processor) in &mut processors {
        let mut peak = 0f64;
        for i in 0..48_000 * 20 {
            // 共振する周波数 (1 kHz) の矩形波。
            let x = if (i / 24) % 2 == 0 { 2.0 } else { -2.0 };
            let output = processor.process([x, -x]);
            assert!(
                output.iter().all(|x| x.is_finite()),
                "{name}: frame {i} is not finite"
            );
            peak = peak.max(output[0].abs());
        }
        println!("{name}: peak after 20 s of a ±2.0 square wave = {peak:.1}");
    }
}
