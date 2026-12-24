//! 減算方式の音源。オシレーター 2 つと雑音 → フィルター → 音量のエンベロープ。

use super::envelope::{Adsr, AdsrParams};
use super::filter::{Ladder, Svf, SvfMode};
use super::noise::{PinkNoise, WhiteNoise};
use super::osc::{Oscillator, Waveform};
use super::{
    pitch_to_hz, NoteOn, Voice, MAX_GLIDE_SECONDS, MAX_LEVEL, MAX_PITCH, MAX_PITCH_BEND, MIN_PITCH,
};

/// オシレーターの音程のずらし幅 (半音) の上限。
pub const MAX_OSC_SEMITONES: f64 = 48.0;
/// オシレーターの細かい音程のずらし幅 (セント) の上限。
pub const MAX_OSC_DETUNE_CENTS: f64 = 100.0;
/// フィルターのエンベロープがカットオフを動かす幅 (半音) の上限。
pub const MAX_FILTER_ENV_SEMITONES: f64 = 120.0;
/// キートラック (音程にカットオフがついていく割合) の範囲。1 で音程と同じだけ動く。
pub const MAX_KEY_TRACK: f64 = 1.0;
/// キートラックの基準の音程。この高さではカットオフが動かない。
pub const KEY_TRACK_CENTER_PITCH: f64 = 60.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OscParams {
    pub waveform: Waveform,
    /// 音量 (0 以上 [`MAX_LEVEL`] 以下)。
    pub level: f64,
    /// 音程のずれ (半音、±[`MAX_OSC_SEMITONES`])。
    pub semitones: f64,
    /// 細かい音程のずれ (セント、±[`MAX_OSC_DETUNE_CENTS`])。
    pub detune_cents: f64,
    /// パルス幅 (`osc::MIN_PULSE_WIDTH` 以上 `osc::MAX_PULSE_WIDTH` 以下)。矩形波と三角波で効く。
    pub pulse_width: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum NoiseColor {
    #[default]
    White,
    Pink,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FilterKind {
    /// 2 次のステートバリアブルフィルター。
    #[default]
    Lowpass,
    Bandpass,
    Highpass,
    /// 4 次のラダー型ローパス。`drive` が効く。
    Ladder,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FilterParams {
    pub kind: FilterKind,
    /// カットオフ (Hz、`filter::MIN_FILTER_HZ` 以上 `filter::MAX_FILTER_HZ` 以下)。
    pub cutoff_hz: f64,
    /// レゾナンス (0 以上 1 以下)。
    pub resonance: f64,
    /// ラダー型の入力の倍率 (`filter::MIN_LADDER_DRIVE` 以上 `filter::MAX_LADDER_DRIVE` 以下)。
    pub drive: f64,
    /// エンベロープがカットオフを動かす幅 (半音、±[`MAX_FILTER_ENV_SEMITONES`])。
    pub envelope_semitones: f64,
    /// キートラック (0 以上 [`MAX_KEY_TRACK`] 以下)。
    pub key_track: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SubtractiveParams {
    pub osc: [OscParams; 2],
    /// 雑音の音量 (0 以上 [`MAX_LEVEL`] 以下)。
    pub noise_level: f64,
    pub noise_color: NoiseColor,
    pub filter: FilterParams,
    pub amp_envelope: AdsrParams,
    pub filter_envelope: AdsrParams,
    /// ピッチベンド (半音、±[`MAX_PITCH_BEND`])。
    pub pitch_bend: f64,
    /// グライド (前の音程から滑ってくる時間、秒。0 以上 [`MAX_GLIDE_SECONDS`] 以下)。
    pub glide_seconds: f64,
    /// 全体の音量 (0 以上 [`MAX_LEVEL`] 以下)。
    pub gain: f64,
}

impl Default for SubtractiveParams {
    /// 少しずらしたノコギリ波 2 つを、エンベロープで開くローパスに通す音。
    fn default() -> Self {
        let osc = OscParams {
            waveform: Waveform::Saw,
            level: 0.5,
            semitones: 0.0,
            detune_cents: -7.0,
            pulse_width: 0.5,
        };
        Self {
            osc: [
                osc,
                OscParams {
                    detune_cents: 7.0,
                    ..osc
                },
            ],
            noise_level: 0.0,
            noise_color: NoiseColor::White,
            filter: FilterParams {
                kind: FilterKind::Lowpass,
                cutoff_hz: 800.0,
                resonance: 0.3,
                drive: 1.0,
                envelope_semitones: 36.0,
                key_track: 0.5,
            },
            amp_envelope: AdsrParams::new(0.002, 0.2, 0.7, 0.15),
            filter_envelope: AdsrParams::new(0.002, 0.25, 0.2, 0.15),
            pitch_bend: 0.0,
            glide_seconds: 0.0,
            gain: 0.2,
        }
    }
}

/// オシレーター 1 つと、音程が変わったときだけ計算し直す位相の進み。
#[derive(Debug, Clone, Copy)]
struct TunedOsc {
    osc: Oscillator,
    cached_pitch: f64,
    increment: f64,
}

impl TunedOsc {
    const NEW: Self = Self {
        osc: Oscillator::new(),
        cached_pitch: f64::NAN,
        increment: 0.0,
    };

    fn tick(&mut self, params: &OscParams, base_pitch: f64, sample_rate: f64) -> f64 {
        let pitch = base_pitch
            + params
                .semitones
                .clamp(-MAX_OSC_SEMITONES, MAX_OSC_SEMITONES)
            + params
                .detune_cents
                .clamp(-MAX_OSC_DETUNE_CENTS, MAX_OSC_DETUNE_CENTS)
                / 100.0;
        if pitch != self.cached_pitch {
            self.cached_pitch = pitch;
            self.increment = pitch_to_hz(pitch) / sample_rate;
        }
        self.osc
            .tick(params.waveform, self.increment, params.pulse_width)
            * params.level.clamp(0.0, MAX_LEVEL)
    }
}

/// 減算方式の発音 1 つ。
#[derive(Debug, Clone, Copy)]
pub struct SubtractiveVoice {
    sample_rate: f64,
    /// 向かう先の音程と、いまの音程 (グライド中は離れている)。
    target_pitch: f64,
    pitch: f64,
    /// グライドの出発点。最初の `tick` で、滑るかどうかを決める。
    glide_from: Option<f64>,
    /// グライドで 1 秒あたりに動く半音の数を決める、出発点からの距離。
    glide_distance: f64,
    velocity: f64,
    osc: [TunedOsc; 2],
    white: WhiteNoise,
    pink: PinkNoise,
    svf: Svf,
    ladder: Ladder,
    amp: Adsr,
    filter_envelope: Adsr,
    /// 前のフレームでカットオフを何半音動かしたかと、そのときの倍率。
    cached_cutoff_shift: f64,
    cutoff_ratio: f64,
}

impl SubtractiveVoice {
    #[must_use]
    pub fn new(sample_rate: f64) -> Self {
        Self {
            sample_rate,
            target_pitch: 0.0,
            pitch: 0.0,
            glide_from: None,
            glide_distance: 0.0,
            velocity: 0.0,
            osc: [TunedOsc::NEW; 2],
            white: WhiteNoise::new(0),
            pink: PinkNoise::new(0),
            svf: Svf::new(),
            ladder: Ladder::new(),
            amp: Adsr::IDLE,
            filter_envelope: Adsr::IDLE,
            cached_cutoff_shift: f64::NAN,
            cutoff_ratio: 1.0,
        }
    }

    /// いまの音程 (グライドの途中の値。ピッチベンドは含まない)。
    fn glide(&mut self, params: &SubtractiveParams) -> f64 {
        if let Some(from) = self.glide_from.take() {
            if params.glide_seconds > 0.0 {
                self.pitch = from;
                self.glide_distance = (self.target_pitch - from).abs();
            }
        }
        if self.pitch != self.target_pitch {
            let frames = params.glide_seconds.clamp(0.0, MAX_GLIDE_SECONDS) * self.sample_rate;
            let step = if frames > 1.0 {
                self.glide_distance / frames
            } else {
                f64::INFINITY
            };
            self.pitch += (self.target_pitch - self.pitch).clamp(-step, step);
        }
        self.pitch
    }
}

impl Voice for SubtractiveVoice {
    type Params = SubtractiveParams;

    fn note_on(&mut self, note: &NoteOn, previous_pitch: Option<f64>) {
        let sample_rate = self.sample_rate;
        *self = Self::new(sample_rate);
        self.target_pitch = note.pitch.clamp(MIN_PITCH, MAX_PITCH);
        self.pitch = self.target_pitch;
        self.glide_from = previous_pitch.map(|p| p.clamp(MIN_PITCH, MAX_PITCH));
        self.velocity = note.velocity.clamp(0.0, 1.0);
        self.white = WhiteNoise::new(note.seed);
        self.pink = PinkNoise::new(note.seed);
        self.amp.gate_on();
        self.filter_envelope.gate_on();
    }

    fn note_off(&mut self) {
        self.amp.gate_off();
        self.filter_envelope.gate_off();
    }

    fn tick(&mut self, params: &SubtractiveParams) -> f64 {
        if !self.amp.is_active() {
            return 0.0;
        }
        let key = self.glide(params);
        let pitch = key + params.pitch_bend.clamp(-MAX_PITCH_BEND, MAX_PITCH_BEND);
        let sample_rate = self.sample_rate;
        let mut mix = 0.0;
        for (osc, settings) in self.osc.iter_mut().zip(&params.osc) {
            mix += osc.tick(settings, pitch, sample_rate);
        }
        let noise_level = params.noise_level.clamp(0.0, MAX_LEVEL);
        if noise_level > 0.0 {
            mix += noise_level
                * match params.noise_color {
                    NoiseColor::White => self.white.tick(),
                    NoiseColor::Pink => self.pink.tick(),
                };
        }

        let filter = &params.filter;
        let envelope = self
            .filter_envelope
            .tick(&params.filter_envelope, sample_rate);
        let shift = envelope
            * filter
                .envelope_semitones
                .clamp(-MAX_FILTER_ENV_SEMITONES, MAX_FILTER_ENV_SEMITONES)
            + filter.key_track.clamp(0.0, MAX_KEY_TRACK) * (key - KEY_TRACK_CENTER_PITCH);
        if shift != self.cached_cutoff_shift {
            self.cached_cutoff_shift = shift;
            self.cutoff_ratio = (shift / 12.0).exp2();
        }
        let cutoff = filter.cutoff_hz * self.cutoff_ratio;
        let filtered = match filter.kind {
            FilterKind::Ladder => {
                self.ladder.set(cutoff, sample_rate);
                self.ladder.tick(mix, filter.resonance, filter.drive)
            }
            kind => {
                self.svf.set(cutoff, filter.resonance, sample_rate);
                let mode = match kind {
                    FilterKind::Bandpass => SvfMode::Bandpass,
                    FilterKind::Highpass => SvfMode::Highpass,
                    FilterKind::Lowpass | FilterKind::Ladder => SvfMode::Lowpass,
                };
                self.svf.tick(mix, mode)
            }
        };
        let amp = self.amp.tick(&params.amp_envelope, sample_rate);
        filtered * amp * self.velocity * params.gain.clamp(0.0, MAX_LEVEL)
    }

    fn is_active(&self) -> bool {
        self.amp.is_active()
    }
}
