//! 4 バンドのイコライザー。[`Biquad`] を 4 段つないだもの。

use aoto_core::SampleRate;

use super::{Biquad, BiquadKind, BiquadParams, Frame, Processor, DEFAULT_Q};

/// バンドの名前。低いほうから順に並ぶ。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EqBand {
    Low,
    LowMid,
    HighMid,
    High,
}

impl EqBand {
    pub const ALL: [Self; 4] = [Self::Low, Self::LowMid, Self::HighMid, Self::High];

    /// 作りたてのときの設定。どのバンドも 0 dB なので、何も変えない。
    #[must_use]
    pub const fn default_params(self) -> BiquadParams {
        let (kind, freq_hz) = match self {
            Self::Low => (BiquadKind::LowShelf, 100.0),
            Self::LowMid => (BiquadKind::Peaking, 500.0),
            Self::HighMid => (BiquadKind::Peaking, 3000.0),
            Self::High => (BiquadKind::HighShelf, 8000.0),
        };
        BiquadParams {
            kind,
            freq_hz,
            q: DEFAULT_Q,
            gain_db: 0.0,
        }
    }
}

/// 4 バンドのイコライザー。どのバンドも、種類・周波数・Q・ゲインを自由に変えられる。
#[derive(Debug, Clone)]
pub struct Eq {
    sample_rate: SampleRate,
    low: Biquad,
    low_mid: Biquad,
    high_mid: Biquad,
    high: Biquad,
}

impl Eq {
    #[must_use]
    pub fn new(sample_rate: SampleRate) -> Self {
        let band = |band: EqBand| Biquad::new(sample_rate, band.default_params());
        Self {
            sample_rate,
            low: band(EqBand::Low),
            low_mid: band(EqBand::LowMid),
            high_mid: band(EqBand::HighMid),
            high: band(EqBand::High),
        }
    }

    pub fn set_band(&mut self, band: EqBand, params: BiquadParams) {
        match band {
            EqBand::Low => &mut self.low,
            EqBand::LowMid => &mut self.low_mid,
            EqBand::HighMid => &mut self.high_mid,
            EqBand::High => &mut self.high,
        }
        .set_params(params);
    }

    /// バンドのいまの設定 (範囲に寄せたあとの値)。
    #[must_use]
    pub fn band(&self, band: EqBand) -> BiquadParams {
        match band {
            EqBand::Low => &self.low,
            EqBand::LowMid => &self.low_mid,
            EqBand::HighMid => &self.high_mid,
            EqBand::High => &self.high,
        }
        .params()
    }

    /// 周波数 `freq_hz` の正弦波が全体で何 dB 変わるか (画面に曲線を描くときにも使う)。
    #[must_use]
    pub fn magnitude_db(&self, freq_hz: f64) -> f64 {
        [&self.low, &self.low_mid, &self.high_mid, &self.high]
            .iter()
            .map(|band| band.coefficients().magnitude_db(freq_hz, self.sample_rate))
            .sum()
    }
}

impl Processor for Eq {
    fn reset(&mut self) {
        self.low.reset();
        self.low_mid.reset();
        self.high_mid.reset();
        self.high.reset();
    }

    fn process(&mut self, input: Frame) -> Frame {
        let x = self.low.process(input);
        let x = self.low_mid.process(x);
        let x = self.high_mid.process(x);
        self.high.process(x)
    }
}
