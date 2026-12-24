//! 発音 1 つの重さを測る (48 kHz で、1 コアあたり同時に何音鳴らせるか)。合否はなく、数字を出すだけ。
//!
//! ```sh
//! cargo test --release -p aoto-engine --test synth_bench -- --ignored --nocapture
//! ```

#![cfg(test)]

use std::time::{Duration, Instant};

use aoto_engine::synth::fm::{FmParams, FmVoice};
use aoto_engine::synth::legacy::{LegacyHat, LegacyKick, LegacySaw};
use aoto_engine::synth::subtractive::{FilterKind, SubtractiveParams, SubtractiveVoice};
use aoto_engine::synth::wavetable::{Wavetable, WavetableOsc};
use aoto_engine::synth::{NoteKey, NoteOn, Voice, VoicePool};

const SR: f64 = 48_000.0;
const VOICES: u32 = 32;
const BLOCK: usize = 256;
const SECONDS: usize = 4;

fn report(name: &str, elapsed: Duration, voice_frames: f64) {
    let nanos = elapsed.as_secs_f64() * 1e9 / voice_frames;
    println!(
        "{name:<34} {nanos:7.1} ns per voice-frame  {:8.0} voices per core at 48 kHz",
        1e9 / (nanos * SR)
    );
}

/// 時計を読むのは測定のためだけ。音声の経路 (`src/`) では使えない。
#[expect(
    clippy::disallowed_methods,
    reason = "ベンチマークは経過時間を測るのが仕事。音声スレッドで動くコードではない"
)]
fn timed(work: impl FnOnce()) -> Duration {
    let start = Instant::now();
    work();
    start.elapsed()
}

/// 32 音を押さえたまま 4 秒ぶん鳴らす。
fn bench<V: Voice>(name: &str, make: impl FnMut() -> V, params: &V::Params) {
    let mut pool = VoicePool::new(VOICES as usize, make);
    for id in 0..VOICES {
        let note = NoteOn {
            seed: u64::from(id),
            ..NoteOn::new(36.0 + f64::from(id) * 1.5, 0.8)
        };
        pool.note_on(NoteKey { channel: 0, id }, &note);
    }
    let mut out = vec![0.0; BLOCK];
    let blocks = SECONDS * 48_000 / BLOCK;
    let mut check = 0.0;
    let elapsed = timed(|| {
        for _ in 0..blocks {
            out.fill(0.0);
            pool.render(params, &mut out);
            check += out[0];
        }
    });
    assert!(check.is_finite());
    assert_eq!(pool.active_voices(), VOICES as usize);
    report(name, elapsed, (blocks * BLOCK) as f64 * f64::from(VOICES));
}

#[test]
#[ignore = "測定用。数字を出すだけで、合否はない"]
fn voices_per_core() {
    let default = SubtractiveParams::default();
    bench(
        "subtractive (svf, filter envelope)",
        || SubtractiveVoice::new(SR),
        &default,
    );
    let mut ladder = default;
    ladder.filter.kind = FilterKind::Ladder;
    ladder.noise_level = 0.2;
    bench(
        "subtractive (ladder, noise)",
        || SubtractiveVoice::new(SR),
        &ladder,
    );
    let mut bent = default;
    bent.glide_seconds = 10.0;
    bent.filter_envelope.decay = 60.0;
    bench(
        "subtractive (cutoff moving)",
        || SubtractiveVoice::new(SR),
        &bent,
    );
    bench(
        "fm (2 operators)",
        || FmVoice::new(SR),
        &FmParams::default(),
    );
    let four = FmParams {
        operators: 4,
        ..FmParams::default()
    };
    bench("fm (4 operators)", || FmVoice::new(SR), &four);
    bench("legacy saw", || LegacySaw::new(SR), &());
    bench("legacy kick", || LegacyKick::new(SR), &());
    bench("legacy hat", || LegacyHat::new(SR), &());

    let table = Wavetable::basic_shapes();
    let mut oscillators = vec![WavetableOsc::new(); VOICES as usize];
    let frames = SECONDS * 48_000;
    let mut check = 0.0;
    let elapsed = timed(|| {
        for (index, osc) in oscillators.iter_mut().enumerate() {
            let increment = 55.0 * (index as f64 / 6.0).exp2() / SR;
            for frame in 0..frames {
                check += osc.tick(&table, increment, frame as f64 / frames as f64);
            }
        }
    });
    assert!(check.is_finite());
    report(
        "wavetable oscillator (morphing)",
        elapsed,
        frames as f64 * f64::from(VOICES),
    );
}
