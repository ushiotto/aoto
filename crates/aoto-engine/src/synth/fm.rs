//! FM 音源 (位相変調)。オペレーター 2 から 4 個を、決まった形につなぐ。

use std::f64::consts::TAU;

use super::envelope::{Adsr, AdsrParams};
use super::osc::MAX_PHASE_INCREMENT;
use super::{pitch_to_hz, NoteOn, Voice, MAX_LEVEL, MAX_PITCH, MAX_PITCH_BEND, MIN_PITCH};

/// オペレーターの数の範囲。
pub const MIN_FM_OPERATORS: usize = 2;
pub const MAX_FM_OPERATORS: usize = 4;
/// オペレーターの周波数の倍率 (基音の何倍か) の上限。
pub const MAX_FM_RATIO: f64 = 32.0;
/// レベル 1 のオペレーターが、つないだ先の位相を最大で何周期ぶん動かすか。
pub const FM_MODULATION_CYCLES: f64 = 2.0;
/// フィードバック 1 のオペレーターが、自分の位相を最大で何周期ぶん動かすか。
pub const FM_FEEDBACK_CYCLES: f64 = 0.5;

/// オペレーターのつなぎ方。番号の大きいオペレーターが、小さいオペレーターを変調する。
/// 使わないオペレーター (数より上の番号) は、つないでいないものとして扱う。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FmAlgorithm {
    /// 4 → 3 → 2 → 1。1 だけが音になる。
    #[default]
    Stack,
    /// (4 → 3) と (2 → 1)。1 と 3 が音になる。
    Pairs,
    /// 2・3・4 がそれぞれ 1 を変調する。1 だけが音になる。
    Fan,
    /// 4 が 1・2・3 を変調する。1・2・3 が音になる。
    Spread,
    /// 変調なし。4 つとも音になる (加算合成)。
    Parallel,
}

impl FmAlgorithm {
    /// オペレーター `index` (0 始まり) を変調するオペレーターの集合 (ビット `n` が `n` 番め)。
    const fn modulators(self, index: usize) -> u8 {
        match (self, index) {
            (Self::Stack | Self::Pairs, 0) => 0b0010,
            (Self::Stack, 1) => 0b0100,
            (Self::Stack | Self::Pairs, 2) | (Self::Spread, 0..=2) => 0b1000,
            (Self::Fan, 0) => 0b1110,
            _ => 0,
        }
    }

    /// 音になるオペレーターの集合。
    const fn carriers(self) -> u8 {
        match self {
            Self::Stack | Self::Fan => 0b0001,
            Self::Pairs => 0b0101,
            Self::Spread => 0b0111,
            Self::Parallel => 0b1111,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FmOperatorParams {
    /// 基音の何倍の周波数で回すか (0 以上 [`MAX_FM_RATIO`] 以下)。
    pub ratio: f64,
    /// 出力の大きさ (0 以上 1 以下)。変調する側なら変調の深さになる。
    pub level: f64,
    /// 自分の出力を自分の位相に戻す量 (0 以上 1 以下)。
    pub feedback: f64,
    pub envelope: AdsrParams,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FmParams {
    pub algorithm: FmAlgorithm,
    /// 使うオペレーターの数 ([`MIN_FM_OPERATORS`] 以上 [`MAX_FM_OPERATORS`] 以下)。
    pub operators: usize,
    pub operator: [FmOperatorParams; MAX_FM_OPERATORS],
    /// ピッチベンド (半音、±[`MAX_PITCH_BEND`])。
    pub pitch_bend: f64,
    /// 全体の音量 (0 以上 [`MAX_LEVEL`] 以下)。
    pub gain: f64,
}

impl Default for FmParams {
    /// 2 オペレーターの、少し倍音のある音。
    fn default() -> Self {
        let carrier = FmOperatorParams {
            ratio: 1.0,
            level: 1.0,
            feedback: 0.0,
            envelope: AdsrParams::new(0.002, 0.3, 0.7, 0.2),
        };
        let modulator = FmOperatorParams {
            level: 0.25,
            envelope: AdsrParams::new(0.002, 0.2, 0.3, 0.2),
            ..carrier
        };
        Self {
            algorithm: FmAlgorithm::Stack,
            operators: MIN_FM_OPERATORS,
            operator: [carrier, modulator, modulator, modulator],
            pitch_bend: 0.0,
            gain: 0.2,
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct Operator {
    phase: f64,
    envelope: Adsr,
    /// 直前の 2 フレームの出力 (フィードバック用。平均して使うと暴れにくい)。
    last: [f64; 2],
}

impl Operator {
    const IDLE: Self = Self {
        phase: 0.0,
        envelope: Adsr::IDLE,
        last: [0.0; 2],
    };
}

/// FM の発音 1 つ。
///
/// FM は変調が深いほど高い倍音が増え、ナイキスト周波数を超えたぶんは折り返す。これは方式の性質で、
/// ここでは抑えていない (深さとフィードバックに上限があるだけ)。
#[derive(Debug, Clone, Copy)]
pub struct FmVoice {
    sample_rate: f64,
    pitch: f64,
    velocity: f64,
    operators: [Operator; MAX_FM_OPERATORS],
    /// 音になるオペレーターのうち、まだ鳴っているもの。音色を変えても鳴り終わりを見失わないよう、毎フレーム更新する。
    sounding: bool,
    /// 前のフレームの音程の合計と、そのときの基音の進み。音程が変わらなければ計算し直さない。
    cached_pitch: f64,
    increment: f64,
}

impl FmVoice {
    #[must_use]
    pub fn new(sample_rate: f64) -> Self {
        Self {
            sample_rate,
            pitch: 0.0,
            velocity: 0.0,
            operators: [Operator::IDLE; MAX_FM_OPERATORS],
            sounding: false,
            cached_pitch: f64::NAN,
            increment: 0.0,
        }
    }
}

impl Voice for FmVoice {
    type Params = FmParams;

    fn note_on(&mut self, note: &NoteOn, _previous_pitch: Option<f64>) {
        self.pitch = note.pitch.clamp(MIN_PITCH, MAX_PITCH);
        self.velocity = note.velocity.clamp(0.0, 1.0);
        self.operators = [Operator::IDLE; MAX_FM_OPERATORS];
        for operator in &mut self.operators {
            operator.envelope.gate_on();
        }
        self.sounding = true;
    }

    fn note_off(&mut self) {
        for operator in &mut self.operators {
            operator.envelope.gate_off();
        }
    }

    fn tick(&mut self, params: &FmParams) -> f64 {
        if !self.sounding {
            return 0.0;
        }
        let pitch = self.pitch + params.pitch_bend.clamp(-MAX_PITCH_BEND, MAX_PITCH_BEND);
        if pitch != self.cached_pitch {
            self.cached_pitch = pitch;
            self.increment = pitch_to_hz(pitch) / self.sample_rate;
        }
        let count = params.operators.clamp(MIN_FM_OPERATORS, MAX_FM_OPERATORS);
        let carriers = params.algorithm.carriers();
        let mut outputs = [0.0; MAX_FM_OPERATORS];
        let mut sum = 0.0;
        let mut sounding = false;
        let states = self.operators.iter_mut().zip(&params.operator).enumerate();
        // 番号の大きいほうから計算するので、変調する側の出力は同じフレームのものが使える。
        for (index, (state, settings)) in states.rev() {
            let level = state.envelope.tick(&settings.envelope, self.sample_rate)
                * settings.level.clamp(0.0, 1.0);
            if index >= count {
                continue;
            }
            let mask = params.algorithm.modulators(index);
            let modulation: f64 = outputs
                .iter()
                .enumerate()
                .filter(|(source, _)| mask >> source & 1 == 1)
                .map(|(_, output)| output)
                .sum();
            let feedback = settings.feedback.clamp(0.0, 1.0)
                * FM_FEEDBACK_CYCLES
                * 0.5
                * (state.last[0] + state.last[1]);
            let phase = state.phase + modulation * FM_MODULATION_CYCLES + feedback;
            let wave = (TAU * phase).sin();
            state.last = [wave, state.last[0]];
            let step = self.increment * settings.ratio.clamp(0.0, MAX_FM_RATIO);
            let next = state.phase + step.min(MAX_PHASE_INCREMENT);
            state.phase = if next >= 1.0 { next - 1.0 } else { next };
            let output = wave * level;
            if let Some(slot) = outputs.get_mut(index) {
                *slot = output;
            }
            if carriers >> index & 1 == 1 {
                sum += output;
                sounding |= state.envelope.is_active();
            }
        }
        self.sounding = sounding;
        sum * self.velocity * params.gain.clamp(0.0, MAX_LEVEL)
    }

    fn is_active(&self) -> bool {
        self.sounding
    }
}
