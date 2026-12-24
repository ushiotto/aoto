//! `aoto_engine::dsp` の部品が、処理 (`process` / `tick`) と設定の変更 (`set_*`) でメモリ確保をしないことを検査する。
//! 確保してよいのは `new` だけ。
//!
//! 落ちたら、確保を `new` へ移す (上限の長さで先に確保しておく)。部品を足したら、ここにも足す
//! (足し忘れは `aoto-harness` の `tests/dsp_blocks.rs` が知らせる)。

#![cfg(test)]

use aoto_core::{Beats, Bpm, FrameRange, SampleRate, TempoMap};
use aoto_engine::dsp::{
    Adsr, AdsrStage, Biquad, BiquadKind, BiquadParams, Chorus, Coefficients, Compressor, Delay,
    DelayLine, Detector, EnvelopeFollower, Eq, EqBand, Frame, Interpolation, Limiter, Oversampling,
    Processor, Reverb, Saturator, SaturatorShape, Smoother, Smoothing,
};
use assert_no_alloc::{assert_no_alloc, AllocDisabler};

#[global_allocator]
static ALLOCATOR: AllocDisabler = AllocDisabler;

const BLOCK: usize = 256;
const BLOCKS: usize = 40;

fn rate() -> SampleRate {
    SampleRate::new(48_000).expect("sample rate")
}

/// ブロックごとに中身の変わる、0 dB を超える入力。
fn fill(frames: &mut [Frame], block: usize) {
    for (i, frame) in frames.iter_mut().enumerate() {
        let t = (block * BLOCK + i) as f64;
        *frame = [(t * 0.05).sin() * 1.5, (t * 0.031).cos() * 1.5];
    }
}

/// `step` (設定の変更) と処理を、確保を禁じたまま `BLOCKS` 回くり返す。3 通りの呼び方をすべて通る。
fn run<P: Processor>(mut processor: P, mut step: impl FnMut(&mut P, f64)) {
    let mut frames = vec![[0.0; 2]; BLOCK];
    let mut interleaved = vec![0.0f32; BLOCK * 2];
    let mut dry = interleaved.clone();
    let mut heard = false;
    for block in 0..BLOCKS {
        fill(&mut frames, block);
        for (n, sample) in dry.iter_mut().enumerate() {
            *sample = if (n / 16 + block) % 2 == 0 { 1.5 } else { -0.5 };
        }
        interleaved.copy_from_slice(&dry);
        let amount = block as f64 / BLOCKS as f64;
        assert_no_alloc(|| {
            step(&mut processor, amount);
            processor.process_block(&mut frames);
            processor.process_interleaved(&mut interleaved);
            let frame = processor.process([0.25, -0.25]);
            assert!(processor.latency_frames() < 48_000);
            if block == BLOCKS / 2 {
                processor.reset();
            }
            frame
        });
        heard |= frames.iter().flatten().any(|x| *x != 0.0);
    }
    assert!(heard, "the processor never produced sound");
}

#[test]
fn smoother_never_allocates() {
    for kind in [Smoothing::OnePole, Smoothing::Linear] {
        let mut smoother = Smoother::new(rate(), kind, 0.01, 0.0);
        let sum = assert_no_alloc(|| {
            let mut sum = 0.0;
            for target in 0..100 {
                smoother.set_target(f64::from(target));
                for _ in 0..64 {
                    sum += smoother.tick();
                }
                if target == 50 {
                    smoother.reset();
                }
            }
            sum + smoother.current()
                + smoother.target()
                + f64::from(u8::from(smoother.is_settled()))
        });
        assert!(sum > 0.0);
    }
}

#[test]
fn biquad_never_allocates() {
    let kinds = [
        BiquadKind::Peaking,
        BiquadKind::LowShelf,
        BiquadKind::HighShelf,
        BiquadKind::LowPass,
        BiquadKind::HighPass,
        BiquadKind::Notch,
    ];
    let mut kinds = kinds.iter().cycle();
    run(Biquad::new(rate(), BiquadParams::FLAT), |biquad, amount| {
        let params = BiquadParams {
            kind: *kinds.next().expect("cycle"),
            freq_hz: 50.0 + amount * 15_000.0,
            q: 0.3 + amount * 8.0,
            gain_db: amount * 24.0 - 12.0,
        };
        biquad.set_params(params);
        let coefficients: Coefficients = biquad.coefficients();
        assert!(coefficients.magnitude_db(1000.0, rate()).is_finite());
        assert_eq!(coefficients, Coefficients::design(biquad.params(), rate()));
    });
}

#[test]
fn eq_never_allocates() {
    run(Eq::new(rate()), |eq, amount| {
        for band in EqBand::ALL {
            let mut params = eq.band(band);
            params.gain_db = amount * 30.0 - 15.0;
            params.freq_hz *= 1.01;
            eq.set_band(band, params);
        }
        assert!(eq.magnitude_db(440.0).is_finite());
    });
}

#[test]
fn delay_line_never_allocates() {
    let mut line = DelayLine::new(4800);
    let sum = assert_no_alloc(|| {
        let mut sum = 0.0;
        for i in 0..20_000u32 {
            let t = f64::from(i);
            line.write((t * 0.01).sin());
            sum += line.tap(i as usize % 5000)
                + line.read(t * 0.37 % 4800.0, Interpolation::Linear)
                + line.read(t * 0.73 % 4800.0, Interpolation::Cubic);
            if i == 10_000 {
                line.reset();
            }
        }
        sum + line.max_delay() as f64
    });
    assert!(sum.is_finite() && sum != 0.0);
}

#[test]
fn delay_never_allocates() {
    let clock = TempoMap::constant(Bpm::new(174.0).expect("bpm")).clock(rate());
    let eighth = FrameRange::new(
        clock.frame_at(Beats::whole(1)),
        clock.frame_at(Beats::from_ticks(Beats::whole(3).ticks() / 2)),
    )
    .expect("range");
    run(Delay::new(rate(), 48_000), |delay, amount| {
        if amount < 0.5 {
            delay.set_delay_frames(100.0 + amount * 20_000.0);
        } else {
            delay.set_delay_span(eighth);
        }
        delay.set_feedback(amount * 2.0 - 1.0);
        delay.set_mix(amount);
        assert_eq!(delay.max_delay_frames(), 48_000);
    });
}

#[test]
fn envelope_follower_never_allocates() {
    for detector in [Detector::Peak, Detector::Rms] {
        let mut follower = EnvelopeFollower::new(rate(), Detector::Peak, 0.01, 0.1);
        let sum = assert_no_alloc(|| {
            let mut sum = 0.0;
            follower.set_detector(detector);
            for i in 0..10_000 {
                let t = f64::from(i);
                follower.set_attack(t / 1e6);
                follower.set_release(t / 1e5);
                sum += follower.process([(t * 0.1).sin(), 0.5]);
                sum += follower.process_level(0.25) + follower.level();
                if i == 5000 {
                    follower.reset();
                }
            }
            sum
        });
        assert!(sum > 0.0);
    }
}

#[test]
fn compressor_never_allocates() {
    for lookahead in [0, 240] {
        run(Compressor::new(rate(), lookahead), |compressor, amount| {
            compressor.set_threshold_db(-40.0 * amount);
            compressor.set_ratio(1.0 + amount * 20.0);
            compressor.set_knee_db(amount * 12.0);
            compressor.set_makeup_db(amount * 6.0);
            compressor.set_attack(amount * 0.05);
            compressor.set_release(amount * 0.5);
            compressor.process_keyed([0.1, 0.1], [2.0, -2.0]);
            assert!(compressor.gain_reduction_db() <= 0.0);
            assert!(compressor.static_gain_db(0.0) <= 0.0);
        });
    }
}

#[test]
fn limiter_never_allocates() {
    for lookahead in [0.0, 0.005] {
        run(Limiter::new(rate(), lookahead), |limiter, amount| {
            limiter.set_ceiling_db(-12.0 * amount);
            limiter.set_release(amount * 0.3);
            assert!(limiter.gain_reduction_db() <= 0.0);
            assert!(limiter.ceiling() <= 1.0);
        });
    }
}

#[test]
fn adsr_never_allocates() {
    let mut adsr = Adsr::new(rate(), 0.005, 0.02, 0.6, 0.05);
    let sum = assert_no_alloc(|| {
        let mut sum = 0.0;
        for i in 0..40_000 {
            match i % 4000 {
                0 => adsr.gate_on(),
                2500 => adsr.gate_off(),
                3900 => adsr.reset(),
                _ => {}
            }
            let t = f64::from(i) / 40_000.0;
            adsr.set_attack(t * 0.01);
            adsr.set_decay(t * 0.05);
            adsr.set_sustain(t);
            adsr.set_release(t * 0.1);
            sum += adsr.tick() + adsr.level();
            sum += f64::from(u8::from(
                adsr.is_active() && adsr.stage() != AdsrStage::Idle,
            ));
        }
        sum
    });
    assert!(sum > 0.0);
}

#[test]
fn reverb_never_allocates() {
    run(Reverb::new(rate()), |reverb, amount| {
        reverb.set_size(amount);
        reverb.set_decay(0.1 + amount * 20.0);
        reverb.set_damping(1.0 - amount);
        reverb.set_mix(amount);
    });
}

#[test]
fn chorus_never_allocates() {
    run(Chorus::new(rate()), |chorus, amount| {
        chorus.set_rate_hz(0.1 + amount * 9.0);
        chorus.set_depth(amount);
        chorus.set_feedback(amount * 1.8 - 0.9);
        chorus.set_mix(1.0 - amount);
    });
}

#[test]
fn saturator_never_allocates() {
    for oversampling in [Oversampling::Off, Oversampling::TwoTimes] {
        run(Saturator::new(rate(), oversampling), |saturator, amount| {
            saturator.set_shape(if amount < 0.5 {
                SaturatorShape::Tanh
            } else {
                SaturatorShape::SoftClip
            });
            saturator.set_drive_db(amount * 48.0);
            saturator.set_output_db(-amount * 12.0);
        });
    }
}
