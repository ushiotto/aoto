//! 発音の包絡。サンプラー、オーディオクリップ、FM が使う。
//!
//! どのフレームの値も式で求まる ([`Envelope::at`]) ので、途中から鳴らしても、頭から鳴らしたときと (丸めを除いて) 同じになる。

/// 減り方の曲がり具合。指数で -60 dB まで落ちる形を、終わりでちょうど目標に着くように伸ばす。
const CURVE_END: f64 = 0.001;

/// 包絡の形。離したあとの長さは、離すときに渡す ([`Envelope::release`])。
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Contour {
    /// 立ち上がりと、落ちるまでのフレーム数。
    pub(super) attack: u32,
    pub(super) decay: u32,
    /// 押さえているあいだ、とどまる大きさ (0 から 1)。
    pub(super) sustain: f64,
}

/// 音量の包絡のどの区間か。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Stage {
    Attack,
    Decay,
    Sustain,
    Release,
    Done,
}

/// 音量の包絡。アタックは直線、ディケイとリリースは指数の形。1 フレームごとに `level × ratio + offset` で進む。
#[derive(Debug, Clone, Copy)]
pub(super) struct Envelope {
    pub(super) stage: Stage,
    level: f64,
    ratio: f64,
    offset: f64,
    /// いまの区間の残りのフレーム数。
    pub(super) left: u32,
}

impl Envelope {
    /// 発音から `age` フレームめ。
    pub(super) fn at(contour: &Contour, age: u64) -> Self {
        let mut envelope = Self {
            stage: Stage::Attack,
            level: 0.0,
            ratio: 1.0,
            offset: 0.0,
            left: contour.attack,
        };
        let attack = u64::from(contour.attack);
        if age < attack {
            envelope.offset = 1.0 / attack as f64;
            envelope.level = age as f64 * envelope.offset;
            envelope.left = u32::try_from(attack - age).unwrap_or(0);
            return envelope;
        }
        envelope.arrive(contour);
        let age = age - attack;
        let decay = u64::from(contour.decay);
        if age < decay && envelope.stage == Stage::Decay {
            envelope.left = u32::try_from(decay - age).unwrap_or(0);
            let end = envelope.offset / (1.0 - envelope.ratio);
            let shrunk = (CURVE_END.ln() * (age as f64 / decay as f64)).exp();
            envelope.level = end + (envelope.level - end) * shrunk;
        } else if age >= decay && envelope.stage == Stage::Decay {
            envelope.arrive(contour);
        }
        envelope
    }

    /// `level` から `to` まで、`frames` フレームかけて向かう。
    fn curve(&mut self, stage: Stage, frames: u32, to: f64) {
        self.stage = stage;
        self.left = frames;
        self.ratio = (CURVE_END.ln() / f64::from(frames)).exp();
        // 指数の行き先は `to` の少し先: ちょうど `frames` フレームで `to` を通る。
        let end = to - (self.level - to) * CURVE_END / (1.0 - CURVE_END);
        self.offset = end * (1.0 - self.ratio);
    }

    /// いまの区間の終わりに着いた。
    fn arrive(&mut self, contour: &Contour) {
        match self.stage {
            Stage::Attack => {
                self.level = 1.0;
                if contour.decay > 0 && contour.sustain < 1.0 {
                    self.curve(Stage::Decay, contour.decay, contour.sustain);
                } else {
                    self.hold(contour.sustain);
                }
            }
            Stage::Decay => self.hold(contour.sustain),
            Stage::Release => self.hold(0.0),
            Stage::Sustain | Stage::Done => {}
        }
    }

    /// `level` にとどまる。0 なら、鳴り終わる。
    fn hold(&mut self, level: f64) {
        self.level = level;
        self.left = 0;
        self.stage = if level > 0.0 {
            Stage::Sustain
        } else {
            Stage::Done
        };
    }

    /// いまの値から、`frames` フレームかけて 0 へ。もう離してあれば、何も変えない。
    pub(super) fn release(&mut self, frames: u32) {
        match self.stage {
            Stage::Release | Stage::Done => {}
            Stage::Attack | Stage::Decay | Stage::Sustain if self.level <= 0.0 => self.hold(0.0),
            Stage::Attack | Stage::Decay | Stage::Sustain => {
                self.curve(Stage::Release, frames, 0.0);
            }
        }
    }

    /// `frames` フレーム以内に 0 へ。もう離してあっても、残りが長ければ、縮める。
    pub(super) fn hush(&mut self, frames: u32) {
        if self.stage != Stage::Release {
            self.release(frames);
        } else if self.left > frames {
            self.curve(Stage::Release, frames, 0.0);
        }
    }

    pub(super) fn is_done(&self) -> bool {
        self.stage == Stage::Done
    }

    /// 1 にとどまっていないか。
    pub(super) fn is_moving(&self) -> bool {
        self.stage != Stage::Sustain
    }

    /// 離してあれば、消えきるまでのフレーム数。
    pub(super) fn frames_left(&self) -> Option<u32> {
        (self.stage == Stage::Release).then_some(self.left)
    }

    /// いまの値を返してから 1 フレーム進む。
    #[inline]
    pub(super) fn tick(&mut self, contour: &Contour) -> f64 {
        let out = self.level;
        if self.left > 0 {
            self.left -= 1;
            if self.left == 0 {
                self.arrive(contour);
            } else {
                self.level = out * self.ratio + self.offset;
            }
        }
        out
    }
}
