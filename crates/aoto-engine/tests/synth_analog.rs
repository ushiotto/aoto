//! 減算方式の発音 ([`SubtractiveVoice`]) の決まり。エンジンの発音ではまだない (#48 の 3 つめ)。
//!
//! - 範囲の中のどんな設定でも、鳴っている途中で全項目が飛んでも、出力は有限。
//! - 離したノートは、リリースの長さで必ず鳴り終わる。
//! - 使い回した発音は、新品と同じ音になる。

#![cfg(test)]

use aoto_engine::synth::filter::{
    MAX_FILTER_HZ, MAX_LADDER_DRIVE, MIN_FILTER_HZ, MIN_LADDER_DRIVE,
};
use aoto_engine::synth::osc::{Waveform, MAX_PULSE_WIDTH, MIN_PULSE_WIDTH};
use aoto_engine::synth::subtractive::{
    FilterKind, FilterParams, NoiseColor, OscParams, SubtractiveParams, SubtractiveVoice,
    MAX_FILTER_ENV_SEMITONES, MAX_KEY_TRACK, MAX_OSC_DETUNE_CENTS, MAX_OSC_SEMITONES,
};
use aoto_engine::synth::{
    AdsrParams, NoteOn, Voice, MAX_ENVELOPE_SECONDS, MAX_GLIDE_SECONDS, MAX_LEVEL, MAX_PITCH,
    MAX_PITCH_BEND, MIN_PITCH,
};
use proptest::prelude::*;

const SR: f64 = 48_000.0;

fn play(voice: &mut SubtractiveVoice, params: &SubtractiveParams, frames: usize) -> Vec<f64> {
    (0..frames).map(|_| voice.tick(params)).collect()
}

/// 範囲の両端が出やすい値。
fn ranged(low: f64, high: f64) -> BoxedStrategy<f64> {
    prop_oneof![2 => low..=high, 1 => Just(low), 1 => Just(high)].boxed()
}

fn envelope() -> BoxedStrategy<AdsrParams> {
    let seconds =
        || prop_oneof![3 => 0.0..0.05f64, 1 => Just(0.0), 1 => Just(MAX_ENVELOPE_SECONDS)];
    (seconds(), seconds(), ranged(0.0, 1.0), seconds())
        .prop_map(|(attack, decay, sustain, release)| {
            AdsrParams::new(attack, decay, sustain, release)
        })
        .boxed()
}

fn osc_params() -> BoxedStrategy<OscParams> {
    (
        prop::sample::select(vec![
            Waveform::Sine,
            Waveform::Saw,
            Waveform::Square,
            Waveform::Triangle,
        ]),
        ranged(0.0, MAX_LEVEL),
        ranged(-MAX_OSC_SEMITONES, MAX_OSC_SEMITONES),
        ranged(-MAX_OSC_DETUNE_CENTS, MAX_OSC_DETUNE_CENTS),
        ranged(MIN_PULSE_WIDTH, MAX_PULSE_WIDTH),
    )
        .prop_map(
            |(waveform, level, semitones, detune_cents, pulse_width)| OscParams {
                waveform,
                level,
                semitones,
                detune_cents,
                pulse_width,
            },
        )
        .boxed()
}

fn filter_params() -> BoxedStrategy<FilterParams> {
    (
        prop::sample::select(vec![
            FilterKind::Lowpass,
            FilterKind::Bandpass,
            FilterKind::Highpass,
            FilterKind::Ladder,
        ]),
        ranged(MIN_FILTER_HZ, MAX_FILTER_HZ),
        ranged(0.0, 1.0),
        ranged(MIN_LADDER_DRIVE, MAX_LADDER_DRIVE),
        ranged(-MAX_FILTER_ENV_SEMITONES, MAX_FILTER_ENV_SEMITONES),
        ranged(0.0, MAX_KEY_TRACK),
    )
        .prop_map(
            |(kind, cutoff_hz, resonance, drive, envelope_semitones, key_track)| FilterParams {
                kind,
                cutoff_hz,
                resonance,
                drive,
                envelope_semitones,
                key_track,
            },
        )
        .boxed()
}

fn subtractive_params() -> BoxedStrategy<SubtractiveParams> {
    (
        [osc_params(), osc_params()],
        ranged(0.0, MAX_LEVEL),
        prop::sample::select(vec![NoiseColor::White, NoiseColor::Pink]),
        filter_params(),
        [envelope(), envelope()],
        ranged(-MAX_PITCH_BEND, MAX_PITCH_BEND),
        ranged(0.0, MAX_GLIDE_SECONDS),
        ranged(0.0, MAX_LEVEL),
    )
        .prop_map(
            |(
                osc,
                noise_level,
                noise_color,
                filter,
                envelopes,
                pitch_bend,
                glide_seconds,
                gain,
            )| {
                SubtractiveParams {
                    osc,
                    noise_level,
                    noise_color,
                    filter,
                    amp_envelope: envelopes[0],
                    filter_envelope: envelopes[1],
                    pitch_bend,
                    glide_seconds,
                    gain,
                }
            },
        )
        .boxed()
}

/// 発音 (音程と強さ)、消音、音色の入れ替えのどれか。
fn step() -> impl Strategy<Value = (usize, Option<(f64, f64)>, bool)> {
    let note = (ranged(MIN_PITCH, MAX_PITCH), ranged(0.0, 1.0));
    (
        0..400_usize,
        prop::option::weighted(0.6, note),
        any::<bool>(),
    )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(96))]

    #[test]
    fn it_is_finite_for_any_in_range_settings(
        patches in [subtractive_params(), subtractive_params()],
        steps in prop::collection::vec(step(), 1..12),
        sample_rate in prop::sample::select(vec![8_000.0, 44_100.0, 48_000.0, 192_000.0]),
    ) {
        let mut voice = SubtractiveVoice::new(sample_rate);
        let mut before = None;
        for (index, (frames, note, second)) in steps.into_iter().enumerate() {
            match note {
                Some((pitch, velocity)) => {
                    let note = NoteOn { seed: index as u64, ..NoteOn::new(pitch, velocity) };
                    voice.note_on(&note, before);
                    before = Some(pitch);
                }
                None => voice.note_off(),
            }
            let out = play(&mut voice, &patches[usize::from(second)], frames);
            prop_assert!(out.iter().all(|own| own.is_finite()));
        }
    }

    #[test]
    fn a_released_note_ends_after_its_release(
        pitch in MIN_PITCH..=MAX_PITCH,
        velocity in 0.0..=1.0_f64,
        held in 0_usize..2_400,
    ) {
        let params = SubtractiveParams {
            amp_envelope: AdsrParams::new(0.003, 0.01, 0.6, 0.008),
            ..SubtractiveParams::default()
        };
        let mut voice = SubtractiveVoice::new(SR);
        voice.note_on(&NoteOn::new(pitch, velocity), None);
        play(&mut voice, &params, held);
        voice.note_off();
        // リリースは 8 ms (384 フレーム)。
        play(&mut voice, &params, 400);
        prop_assert!(!voice.is_active());
        prop_assert!(play(&mut voice, &params, 256).iter().all(|own| *own == 0.0));
    }
}

#[test]
fn a_used_voice_restarts_exactly_like_a_fresh_one() {
    let params = SubtractiveParams {
        noise_level: 0.3,
        ..SubtractiveParams::default()
    };
    let second = NoteOn {
        seed: 9,
        ..NoteOn::new(72.0, 0.8)
    };
    let mut used = SubtractiveVoice::new(SR);
    used.note_on(&NoteOn::new(40.0, 1.0), None);
    play(&mut used, &params, 5_000);
    let mut fresh = SubtractiveVoice::new(SR);
    let heard = [&mut used, &mut fresh].map(|voice| {
        voice.note_on(&second, Some(40.0));
        play(voice, &params, 5_000)
    });
    assert!(heard[0].iter().any(|own| *own != 0.0));
    assert_eq!(heard[0], heard[1]);
}
