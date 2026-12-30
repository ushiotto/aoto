//! デバイスチェーンにする前 (`6b233ef`) の、トラックの音の加工。比べる相手として、そのまま残してある。
//! **直さない**: ここを変えると、「前と同じ音」の意味が変わる。

use aoto_core::{Distortion, Filter};

/// 版 4 までのトラックの、音作りの項目。
#[derive(Debug, Clone, Copy)]
pub(super) struct Track {
    pub(super) gain_db: f32,
    pub(super) drive_db: f32,
    pub(super) distortion: Distortion,
    pub(super) crush_bits: u8,
    pub(super) crush_rate_hz: f32,
    pub(super) filter: Filter,
    pub(super) cutoff_hz: f32,
    pub(super) resonance: f32,
}

pub(super) struct TrackState {
    ic1: f64,
    ic2: f64,
    hold_phase: f64,
    held: f64,
}

impl TrackState {
    pub(super) const CLEAN: Self = Self {
        ic1: 0.0,
        ic2: 0.0,
        hold_phase: 1.0,
        held: 0.0,
    };
}

struct Drive {
    distortion: Distortion,
    gain: f64,
}

pub(super) struct TrackPlan {
    drive: Option<Drive>,
    hold_per_sample: f64,
    crush_step: Option<f64>,
    svf: Option<Svf>,
    gain: f64,
}

fn db_to_gain(db: f32) -> f64 {
    10f64.powf(f64::from(db) / 20.0)
}

fn fold(x: f64) -> f64 {
    1.0 - 4.0 * ((x + 1.0).rem_euclid(4.0) / 4.0 - 0.5).abs()
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "前のエンジンの写し: 出力の f32 へ桁を落とすところ"
)]
fn to_sample(x: f64) -> f32 {
    x as f32
}

struct Svf {
    kind: Filter,
    k: f64,
    a1: f64,
    a2: f64,
    a3: f64,
}

impl Svf {
    fn new(track: &Track, sample_rate: f64) -> Option<Self> {
        if track.filter == Filter::Off {
            return None;
        }
        let cutoff = f64::from(track.cutoff_hz).clamp(1.0, sample_rate * 0.49);
        let g = (std::f64::consts::PI * cutoff / sample_rate).tan();
        let k = 2.0 - 1.96 * f64::from(track.resonance).clamp(0.0, 1.0);
        let a1 = 1.0 / (1.0 + g * (g + k));
        Some(Self {
            kind: track.filter,
            k,
            a1,
            a2: g * a1,
            a3: g * g * a1,
        })
    }

    fn tick(&self, x: f64, state: &mut TrackState) -> f64 {
        let v3 = x - state.ic2;
        let v1 = self.a1 * state.ic1 + self.a2 * v3;
        let v2 = state.ic2 + self.a2 * state.ic1 + self.a3 * v3;
        state.ic1 = 2.0 * v1 - state.ic1;
        state.ic2 = 2.0 * v2 - state.ic2;
        match self.kind {
            Filter::Off => x,
            Filter::Lowpass => v2,
            Filter::Bandpass => v1,
            Filter::Highpass => x - self.k * v1 - v2,
        }
    }
}

impl TrackPlan {
    pub(super) fn new(track: &Track, sample_rate: f64) -> Self {
        Self {
            drive: (track.drive_db > 0.0).then(|| Drive {
                distortion: track.distortion,
                gain: db_to_gain(track.drive_db),
            }),
            hold_per_sample: f64::from(track.crush_rate_hz) / sample_rate,
            crush_step: (track.crush_bits > 0).then(|| 2.0 / f64::from(1u32 << track.crush_bits)),
            svf: Svf::new(track, sample_rate),
            gain: db_to_gain(track.gain_db),
        }
    }

    pub(super) fn shape(&self, state: &mut TrackState, dry: &[f64], chunk: &mut [f32]) {
        for (frame, x) in chunk.as_chunks_mut::<2>().0.iter_mut().zip(dry.iter()) {
            let mut x = *x;
            if let Some(drive) = &self.drive {
                x = match drive.distortion {
                    Distortion::Fold => fold(x * drive.gain),
                    Distortion::Clip => (x * drive.gain).clamp(-1.0, 1.0),
                };
            }
            if self.hold_per_sample > 0.0 {
                if state.hold_phase >= 1.0 {
                    state.hold_phase -= state.hold_phase.floor();
                    state.held = x;
                }
                state.hold_phase += self.hold_per_sample;
                x = state.held;
            }
            if let Some(step) = self.crush_step {
                x = (x / step).round() * step;
            }
            if let Some(svf) = &self.svf {
                x = svf.tick(x, state);
            }
            let s = to_sample(x * self.gain);
            frame[0] += s;
            frame[1] += s;
        }
    }
}
