//! 音源の部品 (`aoto_engine::synth`) が、音声スレッドで呼ぶ処理の中でメモリ確保をしないことを検査する。
//! イベントの追加、発音・消音・横取り、`process`、部品ごとの `tick` が対象。
//!
//! 落ちたら、確保を `new` (待ち行列・プール・ウェーブテーブルを作るところ) の側へ移す。
//! 発音 (`impl Voice`) を足してここに足し忘れると、`aoto-harness/tests/synth_voices.rs` が落ちる。

#![cfg(test)]

use aoto_engine::synth::filter::{Ladder, Svf, SvfMode};
use aoto_engine::synth::fm::{FmAlgorithm, FmParams, FmVoice};
use aoto_engine::synth::legacy::{LegacyHat, LegacyKick, LegacySaw};
use aoto_engine::synth::noise::{PinkNoise, WhiteNoise};
use aoto_engine::synth::osc::{Oscillator, Waveform};
use aoto_engine::synth::subtractive::{
    FilterKind, NoiseColor, SubtractiveParams, SubtractiveVoice,
};
use aoto_engine::synth::wavetable::{Wavetable, WavetableOsc};
use aoto_engine::synth::{EventQueue, NoteKey, NoteOn, SynthEvent, Voice, VoicePool};
use assert_no_alloc::{assert_no_alloc, AllocDisabler};

#[global_allocator]
static ALLOCATOR: AllocDisabler = AllocDisabler;

const SR: f64 = 48_000.0;
const BLOCK: usize = 256;

/// 容量 4 のプールに、ブロックごとに発音・消音・設定変更を入れて鳴らす。容量を超えるので横取りも起きる。
/// 待ち行列は 4 つしか入らないので、あふれたイベントが返ってくる経路も通る。
fn pool_never_allocates<V: Voice>(
    make: impl FnMut() -> V,
    mut params: V::Params,
    on_param: impl Fn(&mut V::Params, f64) + Copy,
) {
    let mut pool = VoicePool::new(4, make);
    let mut queue = EventQueue::new(4);
    let mut out = vec![0.0; BLOCK];
    let mut heard = false;
    for block in 0..200u32 {
        assert_no_alloc(|| {
            let key = NoteKey {
                channel: 0,
                id: block % 9,
            };
            let note = NoteOn {
                seed: u64::from(block),
                gate_seconds: (block % 2 == 0).then_some(0.05),
                ..NoteOn::new(36.0 + f64::from(block % 48), 0.9)
            };
            let events = [
                (7, SynthEvent::NoteOn { key, note }),
                (
                    100,
                    SynthEvent::Param {
                        id: 0,
                        value: f64::from(block % 5),
                    },
                ),
                (
                    130,
                    SynthEvent::NoteOff {
                        key: NoteKey {
                            channel: 0,
                            id: (block + 4) % 9,
                        },
                    },
                ),
                (200, SynthEvent::AllNotesOff),
                (201, SynthEvent::NoteOn { key, note }),
            ];
            for (offset, event) in events {
                if block % 50 == 49 || !matches!(event, SynthEvent::AllNotesOff) {
                    let _full = queue.push_at_offset(offset, event);
                }
            }
            out.fill(0.0);
            pool.process(&mut queue, &mut params, &mut out, |params, _, value| {
                on_param(params, value);
            });
            let _ = (pool.active_voices(), pool.steals(), queue.dropped());
        });
        heard |= out.iter().any(|x| *x != 0.0);
        assert!(out.iter().all(|x| x.is_finite()));
    }
    assert_no_alloc(|| pool.reset());
    assert!(heard, "the pool stayed silent");
    assert!(pool.steals() > 0, "the test never stole a voice");
    assert!(queue.dropped() > 0, "the test never overflowed the queue");
}

#[test]
fn the_pool_and_queue_never_allocate_with_any_voice() {
    let mut ladder = SubtractiveParams {
        noise_level: 0.3,
        noise_color: NoiseColor::Pink,
        glide_seconds: 0.05,
        ..SubtractiveParams::default()
    };
    ladder.filter.kind = FilterKind::Ladder;
    ladder.osc[0].waveform = Waveform::Square;
    ladder.osc[1].waveform = Waveform::Triangle;
    for params in [SubtractiveParams::default(), ladder] {
        pool_never_allocates(
            || SubtractiveVoice::new(SR),
            params,
            |params, value| params.pitch_bend = value,
        );
    }
    for algorithm in [FmAlgorithm::Stack, FmAlgorithm::Parallel] {
        let params = FmParams {
            algorithm,
            operators: 4,
            ..FmParams::default()
        };
        pool_never_allocates(
            || FmVoice::new(SR),
            params,
            |params, value| params.pitch_bend = value,
        );
    }
    pool_never_allocates(|| LegacySaw::new(SR), (), |(), _| {});
    pool_never_allocates(|| LegacyKick::new(SR), (), |(), _| {});
    pool_never_allocates(|| LegacyHat::new(SR), (), |(), _| {});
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
