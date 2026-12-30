//! 音源の部品 (`aoto_engine::synth`) が、音声スレッドで呼ぶ処理の中でメモリ確保をしないことを検査する。
//! 発音・消音と、部品ごとの `tick` が対象。
//!
//! 落ちたら、確保を `new` (ウェーブテーブルを作るところ) の側へ移す。
//! 発音 (`impl Voice`) を足してここに足し忘れると、`aoto-harness/tests/synth_voices.rs` が落ちる。

#![cfg(test)]

use aoto_engine::synth::filter::{Ladder, Svf, SvfMode};
use aoto_engine::synth::noise::{PinkNoise, WhiteNoise};
use aoto_engine::synth::osc::{Oscillator, Waveform};
use aoto_engine::synth::subtractive::{
    FilterKind, NoiseColor, SubtractiveParams, SubtractiveVoice,
};
use aoto_engine::synth::wavetable::{Wavetable, WavetableOsc};
use aoto_engine::synth::{NoteOn, Voice};
use assert_no_alloc::{assert_no_alloc, AllocDisabler};

#[global_allocator]
static ALLOCATOR: AllocDisabler = AllocDisabler;

const SR: f64 = 48_000.0;

#[test]
fn a_voice_never_allocates() {
    let mut ladder = SubtractiveParams {
        noise_level: 0.3,
        noise_color: NoiseColor::Pink,
        glide_seconds: 0.05,
        ..SubtractiveParams::default()
    };
    ladder.filter.kind = FilterKind::Ladder;
    ladder.osc[0].waveform = Waveform::Square;
    ladder.osc[1].waveform = Waveform::Triangle;
    let mut voice = SubtractiveVoice::new(SR);
    let mut sum = 0.0;
    for mut params in [SubtractiveParams::default(), ladder] {
        assert_no_alloc(|| {
            for turn in 0..60_u32 {
                let note = NoteOn {
                    seed: u64::from(turn),
                    ..NoteOn::new(36.0 + f64::from(turn), 0.9)
                };
                voice.note_on(&note, (turn % 2 == 0).then_some(40.0));
                params.pitch_bend = f64::from(turn % 5);
                for frame in 0..600 {
                    if frame == 400 {
                        voice.note_off();
                    }
                    sum += voice.tick(&params).abs();
                }
            }
        });
    }
    assert!(sum.is_finite() && sum > 0.0);
}

#[test]
fn oscillators_noise_and_filters_never_allocate() {
    let table = Wavetable::basic_shapes();
    let mut osc = Oscillator::new();
    let mut wavetable = WavetableOsc::new();
    let (mut white, mut pink) = (WhiteNoise::new(1), PinkNoise::new(2));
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
            let x = wavetable.tick(&table, increment, sweep) + white.tick() + pink.tick();
            svf.set(20.0 + 20_000.0 * sweep, sweep, SR);
            ladder.set(20.0 + 20_000.0 * sweep, SR);
            sum += svf.tick(x, SvfMode::Bandpass) + ladder.tick(x, sweep, 1.0 + sweep);
        }
        osc.set_phase(0.25);
        wavetable.set_phase(0.75);
        svf.reset();
        ladder.reset();
    });
    assert!(sum.is_finite() && sum != 0.0);
}
