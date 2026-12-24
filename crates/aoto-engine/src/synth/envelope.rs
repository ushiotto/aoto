//! エンベロープ (ADSR)。区間はすべて直線。
//!
//! この中だけで使う最小限のもの。`aoto_engine::dsp::Adsr` が入ったら、そちらに置き換える。

/// アタック・ディケイ・リリースの上限 (秒)。
pub const MAX_ENVELOPE_SECONDS: f64 = 60.0;

/// エンベロープの設定。時間は秒 (0 以上 [`MAX_ENVELOPE_SECONDS`] 以下)、サステインは 0 以上 1 以下。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AdsrParams {
    pub attack: f64,
    pub decay: f64,
    pub sustain: f64,
    pub release: f64,
}

impl AdsrParams {
    #[must_use]
    pub const fn new(attack: f64, decay: f64, sustain: f64, release: f64) -> Self {
        Self {
            attack,
            decay,
            sustain,
            release,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stage {
    Idle,
    Attack,
    Decay,
    Sustain,
    /// 離した直後。次の `tick` で、いまの値から 0 までの傾きを決める。
    ReleasePending,
    Release,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct Adsr {
    stage: Stage,
    level: f64,
    release_step: f64,
}

/// 1 フレームで進む量。時間が 0 なら 1 フレームで着く。
fn step(distance: f64, seconds: f64, sample_rate: f64) -> f64 {
    let frames = seconds.clamp(0.0, MAX_ENVELOPE_SECONDS) * sample_rate;
    if frames > 1.0 {
        distance / frames
    } else {
        distance
    }
}

impl Adsr {
    pub(crate) const IDLE: Self = Self {
        stage: Stage::Idle,
        level: 0.0,
        release_step: 0.0,
    };

    /// 0 から立ち上げ直す。
    pub(crate) fn gate_on(&mut self) {
        self.stage = Stage::Attack;
        self.level = 0.0;
    }

    pub(crate) fn gate_off(&mut self) {
        if self.stage != Stage::Idle {
            self.stage = Stage::ReleasePending;
        }
    }

    pub(crate) fn is_active(&self) -> bool {
        self.stage != Stage::Idle
    }

    /// いまの値を返してから 1 フレーム進む。
    pub(crate) fn tick(&mut self, params: &AdsrParams, sample_rate: f64) -> f64 {
        let out = self.level;
        let sustain = params.sustain.clamp(0.0, 1.0);
        match self.stage {
            Stage::Idle => {}
            Stage::Attack => {
                self.level += step(1.0, params.attack, sample_rate);
                if self.level >= 1.0 {
                    self.level = 1.0;
                    self.stage = Stage::Decay;
                }
            }
            Stage::Decay => {
                self.level -= step(1.0 - sustain, params.decay, sample_rate);
                if self.level <= sustain {
                    self.level = sustain;
                    self.stage = Stage::Sustain;
                }
            }
            Stage::Sustain => self.level = sustain,
            Stage::ReleasePending => {
                self.release_step = step(self.level, params.release, sample_rate);
                self.stage = Stage::Release;
                self.release();
            }
            Stage::Release => self.release(),
        }
        out
    }

    fn release(&mut self) {
        self.level -= self.release_step;
        // 傾きが 0 (値が 0 のまま離した) でも、ここで必ず終わる。
        if self.level <= 0.0 || self.release_step <= 0.0 {
            self.level = 0.0;
            self.stage = Stage::Idle;
        }
    }
}
