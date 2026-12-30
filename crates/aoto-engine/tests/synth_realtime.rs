//! 音源の部品 (`aoto_engine::synth`) が、音声スレッドで呼ぶ処理の中でメモリ確保をしないことを検査する。
//! 部品ごとの `tick` が対象。発音は `tests/realtime.rs` が見る。
//!
//! 落ちたら、確保を `new` (ウェーブテーブルを作るところ) の側へ移す。

#![cfg(test)]

use aoto_engine::synth::filter::{Ladder, Svf, SvfMode};
use aoto_engine::synth::noise::WhiteNoise;
use aoto_engine::synth::osc::{Oscillator, Waveform};
use aoto_engine::synth::wavetable::{Steps, Wavetable, WAVETABLE_SIZE};
use assert_no_alloc::{assert_no_alloc, AllocDisabler};

#[global_allocator]
static ALLOCATOR: AllocDisabler = AllocDisabler;

const SR: f64 = 48_000.0;

#[test]
fn oscillators_noise_and_filters_never_allocate() {
    let saw = [0; WAVETABLE_SIZE].iter().enumerate();
    let saw: Vec<f64> = saw.map(|(at, _)| at as f64).collect();
    let table = Wavetable::from_frames(&saw).expect("a table");
    let mut osc = Oscillator::new();
    let mut white = WhiteNoise::new(1);
    let (mut svf, mut ladder) = (Svf::new(), Ladder::new());
    let mut sum = 0.0;
    assert_no_alloc(|| {
        for frame in 0..20_000u32 {
            let sweep = f64::from(frame) / 20_000.0;
            let increment = 0.0001 + 0.4 * sweep;
            for waveform in [
                Waveform::Sine,
                Waveform::Saw,
                Waveform::Square,
                Waveform::Triangle,
            ] {
                sum += osc.tick(waveform, increment, sweep);
            }
            let x = table.reader(Steps::of(increment)).read(sweep, sweep, 0.0) + white.tick();
            svf.set(20.0 + 20_000.0 * sweep, sweep, SR);
            ladder.set(20.0 + 20_000.0 * sweep, SR);
            sum += svf.tick(x, SvfMode::Bandpass) + ladder.tick(x, sweep, 1.0 + sweep);
        }
        osc.set_phase(0.25);
        svf.reset();
        ladder.reset();
    });
    assert!(sum.is_finite() && sum != 0.0);
}
