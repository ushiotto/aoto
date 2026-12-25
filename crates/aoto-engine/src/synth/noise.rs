//! 種から決まる雑音。共有の状態は持たない。

/// 位置 `n` と種だけで決まる白色雑音 (-1 以上 1 未満)。`splitmix64` の混ぜ方。
#[must_use]
pub fn white(n: u64, seed: u64) -> f64 {
    let mut z = n
        .wrapping_add(seed.wrapping_mul(0xD6E8_FEB8_6659_FD93))
        .wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^= z >> 31;
    (z >> 11) as f64 / (1u64 << 52) as f64 - 1.0
}

/// 白色雑音 (-1 以上 1 未満、どの高さも同じ強さ)。
#[derive(Debug, Clone, Copy, Default)]
pub struct WhiteNoise {
    seed: u64,
    index: u64,
}

impl WhiteNoise {
    #[must_use]
    pub const fn new(seed: u64) -> Self {
        Self { seed, index: 0 }
    }

    /// `index` 個めから続ける ([`new`](Self::new) から `index` 回 [`tick`](Self::tick) したあとと同じ)。
    #[must_use]
    pub const fn at(seed: u64, index: u64) -> Self {
        Self { seed, index }
    }

    pub fn tick(&mut self) -> f64 {
        let out = white(self.index, self.seed);
        self.index = self.index.wrapping_add(1);
        out
    }
}

/// ピンクノイズの出力を、白色雑音とほぼ同じ RMS にそろえる倍率。
const PINK_GAIN: f64 = 0.34;

/// ピンクノイズ (1 オクターブ上がるごとに約 3 dB 弱くなる)。
///
/// 白色雑音を 3 つの 1 次ローパスに通して足す (Paul Kellet の近似)。40 Hz から 10 kHz あたりで傾きが合う。
/// 低い成分が重なるので、同じ RMS の白色雑音より山が高い (±1 を超えることがある)。大きさは止めていない。
#[derive(Debug, Clone, Copy, Default)]
pub struct PinkNoise {
    white: WhiteNoise,
    b0: f64,
    b1: f64,
    b2: f64,
}

impl PinkNoise {
    #[must_use]
    pub const fn new(seed: u64) -> Self {
        Self {
            white: WhiteNoise::new(seed),
            b0: 0.0,
            b1: 0.0,
            b2: 0.0,
        }
    }

    pub fn tick(&mut self) -> f64 {
        let white = self.white.tick();
        self.b0 = 0.997_65 * self.b0 + white * 0.099_046;
        self.b1 = 0.963 * self.b1 + white * 0.296_516_4;
        self.b2 = 0.57 * self.b2 + white * 1.052_691_3;
        (self.b0 + self.b1 + self.b2 + white * 0.1848) * PINK_GAIN
    }
}
