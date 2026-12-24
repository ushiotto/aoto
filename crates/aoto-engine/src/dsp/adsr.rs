//! ADSR エンベロープ。ゲートの開け閉めは、次の [`Adsr::tick`] から効く (サンプル単位で正確)。

use aoto_core::SampleRate;

use super::{hz, one_pole_coefficient, param, seconds_to_frames, PARAM_SMOOTH_SECONDS};

/// アタック・ディケイ・リリースの上限 (秒)。
pub const MAX_SEGMENT_SECONDS: f64 = 60.0;

/// ディケイとリリースの曲がり具合。指数で -60 dB (1/1000) まで落ちる形を、終わりでちょうど目標に着くように伸ばす。
const CURVE_END: f64 = 0.001;

/// いまどの区間にいるか。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AdsrStage {
    /// 鳴っていない (値は 0)。
    Idle,
    Attack,
    Decay,
    Sustain,
    Release,
}

/// ADSR エンベロープ (0 以上 1 以下)。
///
/// - アタックは直線で、0 から 1 まで `attack` 秒 (途中の値から始めたときは、残りの高さに比例して短い)。
/// - ディケイは指数の形で、1 からサステインまでちょうど `decay` 秒。
/// - リリースも指数の形で、ゲートを閉じたときの値から 0 までちょうど `release` 秒。
///
/// [`Adsr::tick`] は「いまの値を返してから 1 フレーム進む」。ゲートを開けてから数えて
/// `attack` フレームめの `tick` が 1 を返し、`attack + decay` フレームめがサステインを返す。
/// 時間の設定を変えると、次に始まる区間から効く。
#[derive(Debug, Clone)]
pub struct Adsr {
    sample_rate: f64,
    attack: f64,
    decay: f64,
    sustain: f64,
    release: f64,
    sustain_coefficient: f64,
    stage: AdsrStage,
    level: f64,
    /// いまの区間の残りフレーム数。
    remaining: usize,
    /// アタックの 1 フレームぶんの上がり幅。
    step: f64,
    /// ディケイ・リリースの形 (1 から [`CURVE_END`] へ、毎フレーム `curve_ratio` 倍)。
    curve: f64,
    curve_ratio: f64,
    curve_from: f64,
    curve_to: f64,
}

impl Adsr {
    /// 時間は 0 以上 [`MAX_SEGMENT_SECONDS`] 以下、サステインは 0 以上 1 以下。
    #[must_use]
    pub fn new(
        sample_rate: SampleRate,
        attack_seconds: f64,
        decay_seconds: f64,
        sustain: f64,
        release_seconds: f64,
    ) -> Self {
        let mut adsr = Self {
            sample_rate: hz(sample_rate),
            attack: 0.0,
            decay: 0.0,
            sustain: 1.0,
            release: 0.0,
            sustain_coefficient: one_pole_coefficient(PARAM_SMOOTH_SECONDS, hz(sample_rate)),
            stage: AdsrStage::Idle,
            level: 0.0,
            remaining: 0,
            step: 0.0,
            curve: 1.0,
            curve_ratio: 1.0,
            curve_from: 0.0,
            curve_to: 0.0,
        };
        adsr.set_attack(attack_seconds);
        adsr.set_decay(decay_seconds);
        adsr.set_sustain(sustain);
        adsr.set_release(release_seconds);
        adsr
    }

    pub fn set_attack(&mut self, seconds: f64) {
        self.attack = param(seconds, 0.0, MAX_SEGMENT_SECONDS, self.attack);
    }

    pub fn set_decay(&mut self, seconds: f64) {
        self.decay = param(seconds, 0.0, MAX_SEGMENT_SECONDS, self.decay);
    }

    /// サステインの高さ。サステインの途中で変えると、クリックしない速さで追いかける。
    pub fn set_sustain(&mut self, level: f64) {
        self.sustain = param(level, 0.0, 1.0, self.sustain);
    }

    pub fn set_release(&mut self, seconds: f64) {
        self.release = param(seconds, 0.0, MAX_SEGMENT_SECONDS, self.release);
    }

    /// ゲートを開ける。いまの値からアタックを始める (鳴っている途中でも、値は飛ばない)。
    pub fn gate_on(&mut self) {
        let frames = seconds_to_frames(self.attack * (1.0 - self.level), self.sample_rate);
        if frames == 0 {
            self.level = 1.0;
            self.start_decay();
        } else {
            self.stage = AdsrStage::Attack;
            self.remaining = frames;
            self.step = (1.0 - self.level) / frames as f64;
        }
    }

    /// ゲートを閉じる。いまの値からリリースを始める。
    pub fn gate_off(&mut self) {
        if self.stage == AdsrStage::Idle {
            return;
        }
        let frames = seconds_to_frames(self.release, self.sample_rate);
        if frames == 0 {
            self.reset();
        } else {
            self.start_curve(AdsrStage::Release, frames, 0.0);
        }
    }

    /// 鳴っていない状態に戻す。
    pub fn reset(&mut self) {
        self.stage = AdsrStage::Idle;
        self.level = 0.0;
        self.remaining = 0;
    }

    /// いまの値を返し、1 フレーム進む。
    pub fn tick(&mut self) -> f64 {
        let level = self.level;
        match self.stage {
            AdsrStage::Idle => {}
            AdsrStage::Attack => {
                self.remaining = self.remaining.saturating_sub(1);
                if self.remaining == 0 {
                    self.level = 1.0;
                    self.start_decay();
                } else {
                    self.level += self.step;
                }
            }
            AdsrStage::Decay | AdsrStage::Release => {
                self.remaining = self.remaining.saturating_sub(1);
                if self.remaining > 0 {
                    self.curve *= self.curve_ratio;
                    let shape = (self.curve - CURVE_END) / (1.0 - CURVE_END);
                    self.level = self.curve_to + (self.curve_from - self.curve_to) * shape;
                } else if self.stage == AdsrStage::Decay {
                    self.level = self.sustain;
                    self.stage = AdsrStage::Sustain;
                } else {
                    self.reset();
                }
            }
            AdsrStage::Sustain => {
                let difference = self.sustain - self.level;
                self.level = if difference.abs() < 1e-9 {
                    self.sustain
                } else {
                    self.level + difference * self.sustain_coefficient
                };
            }
        }
        level
    }

    /// 次の [`Adsr::tick`] が返す値。
    #[must_use]
    pub fn level(&self) -> f64 {
        self.level
    }

    #[must_use]
    pub fn stage(&self) -> AdsrStage {
        self.stage
    }

    /// 鳴っているか (リリースが終わるまで)。
    #[must_use]
    pub fn is_active(&self) -> bool {
        self.stage != AdsrStage::Idle
    }

    fn start_decay(&mut self) {
        let frames = seconds_to_frames(self.decay, self.sample_rate);
        if frames == 0 {
            self.level = self.sustain;
            self.stage = AdsrStage::Sustain;
        } else {
            self.start_curve(AdsrStage::Decay, frames, self.sustain);
        }
    }

    fn start_curve(&mut self, stage: AdsrStage, frames: usize, to: f64) {
        self.stage = stage;
        self.remaining = frames;
        self.curve = 1.0;
        self.curve_ratio = (CURVE_END.ln() / frames as f64).exp();
        self.curve_from = self.level;
        self.curve_to = to;
    }
}
