//! 音源の部品 (`aoto_engine::synth`) が、音声スレッドで呼ぶ処理の中でメモリ確保をしないことを検査する。
//! 部品ごとの `tick` が対象。発音は `tests/realtime.rs` が見る。
//!
//! 落ちたら、確保を `new` (ウェーブテーブルを作るところ) の側へ移す。

#![cfg(test)]

use aoto_engine::synth::group::{Feed, Group, Memory, Shape};
use aoto_engine::synth::noise::WhiteNoise;
use aoto_engine::synth::osc::{Oscillator, Waveform};
use aoto_engine::synth::wavetable::{Steps, Wavetable, WAVETABLE_SIZE};
use assert_no_alloc::{assert_no_alloc, AllocDisabler};

#[global_allocator]
static ALLOCATOR: AllocDisabler = AllocDisabler;

#[test]
fn oscillators_noise_and_filters_never_allocate() {
    let saw = [0; WAVETABLE_SIZE].iter().enumerate();
    let saw: Vec<f64> = saw.map(|(at, _)| at as f64).collect();
    let table = Wavetable::from_frames(&saw).expect("a table");
    let mut osc = Oscillator::new();
    let mut white = WhiteNoise::new(1);
    let mut own = [Memory::default(); 2];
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
            let feed = Feed {
                wave: x,
                warp: 0.001 + 4.0 * sweep,
                resonance: sweep,
            };
            for (shape, memory) in [Shape::Bandpass, Shape::Ladder].into_iter().zip(&mut own) {
                let mut group = Group::of(shape);
                group.push((shape, 1.0 + sweep), memory, std::iter::once(feed));
                group.run(1);
                *memory = group.memory(0);
                sum += group.heard(0).next().unwrap_or(0.0);
            }
        }
        osc.set_phase(0.25);
    });
    assert!(sum.is_finite() && sum != 0.0);
}
