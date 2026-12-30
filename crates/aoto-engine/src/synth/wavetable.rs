//! ウェーブテーブルオシレーター。高い音ほど倍音の少ない表を使い、折り返し雑音を出さない。

use std::f64::consts::{FRAC_2_PI, PI, TAU};
use std::fmt;

use super::osc::MAX_PHASE_INCREMENT;

/// もとの波形の、1 周期の長さ (サンプル)。
pub const WAVETABLE_SIZE: usize = 2048;
/// 1 つのウェーブテーブルが持てる波形 (フレーム) の数の上限。
pub const MAX_WAVETABLE_FRAMES: usize = 256;
/// 表の段の数。段が 1 つ上がるごとに倍音の数が半分になり、最後の段は基音だけ。
const LEVELS: usize = 11;
/// 段 0 が持つ倍音の数。もとの波形の長さの半分 (ナイキスト) は含めない。
const TOP_HARMONICS: usize = WAVETABLE_SIZE / 2 - 1;
/// 段の長さ: いちばん上の倍音の 1 周期あたりのサンプル数と、長さの範囲。4 点の曲線で読むので、これだけあれば、遠い倍音ばかりの表でも
/// 誤差は -65 dB より小さい (`reading_a_table_is_close_to_the_sum_of_its_harmonics` が測る)。上限が効くのは、23 Hz より低い音だけ。
const PER_HARMONIC: usize = 16;
const SHORTEST: usize = 256;
const LONGEST: usize = 8_192;
/// 曲線が、周期の頭より前と、終わりより後に読む点の数。
const BEFORE: usize = 1;
const AFTER: usize = 2;

/// 段 `level` が持つ倍音の数。
const fn harmonics_of(level: usize) -> usize {
    let own = (TOP_HARMONICS + 1) >> level;
    if own < TOP_HARMONICS {
        own
    } else {
        TOP_HARMONICS
    }
}

/// 段 `level` の 1 周期の長さ (2 の累乗)。
const fn length_of(level: usize) -> usize {
    let own = ((TOP_HARMONICS + 1) >> level) * PER_HARMONIC;
    if own < SHORTEST {
        SHORTEST
    } else if own > LONGEST {
        LONGEST
    } else {
        own
    }
}

/// 段ごとの、波形の頭からの置き場所。最後は、波形 1 つの全部の長さ。
const PLACES: [usize; LEVELS + 1] = {
    let mut places = [0; LEVELS + 1];
    let mut level = 0;
    while level < LEVELS {
        #[expect(
            clippy::indexing_slicing,
            reason = "コンパイルするときに計算する。はみ出せば、コンパイルできない"
        )]
        {
            places[level + 1] = places[level] + BEFORE + length_of(level) + AFTER;
        }
        level += 1;
    }
    places
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WavetableError {
    /// 波形が 1 つもない。
    Empty,
    /// 長さが [`WAVETABLE_SIZE`] の倍数でない。
    PartialFrame { len: usize },
    /// 波形が [`MAX_WAVETABLE_FRAMES`] より多い。
    TooManyFrames { frames: usize },
    /// 有限でない値が入っている。
    NotFinite,
}

impl fmt::Display for WavetableError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => write!(f, "a wavetable needs at least one frame"),
            Self::PartialFrame { len } => write!(
                f,
                "wavetable length {len} is not a multiple of {WAVETABLE_SIZE} samples"
            ),
            Self::TooManyFrames { frames } => write!(
                f,
                "a wavetable holds at most {MAX_WAVETABLE_FRAMES} frames, got {frames}"
            ),
            Self::NotFinite => write!(f, "wavetable samples must be finite"),
        }
    }
}

impl std::error::Error for WavetableError {}

type Complex = [f64; 2];

/// 2 の累乗の長さの FFT。`inverse` のときも 1/N は掛けない。
fn fft(data: &mut [Complex], inverse: bool) {
    let n = data.len();
    if n < 2 {
        return;
    }
    let shift = usize::BITS - n.trailing_zeros();
    for i in 0..n {
        let j = i.reverse_bits() >> shift;
        if i < j {
            data.swap(i, j);
        }
    }
    let direction = if inverse { 1.0 } else { -1.0 };
    let mut len = 2;
    while len <= n {
        let step = direction * TAU / len as f64;
        for chunk in data.chunks_exact_mut(len) {
            let (low, high) = chunk.split_at_mut(len / 2);
            for (k, (a, b)) in low.iter_mut().zip(high).enumerate() {
                let (sin, cos) = (step * k as f64).sin_cos();
                let [ar, ai] = *a;
                let [br, bi] = *b;
                let (tr, ti) = (br * cos - bi * sin, br * sin + bi * cos);
                *a = [ar + tr, ai + ti];
                *b = [ar - tr, ai - ti];
            }
        }
        len *= 2;
    }
}

/// 表に入れる形式 (32-bit float) にする。
#[expect(
    clippy::cast_possible_truncation,
    reason = "表は 32-bit float で持つと決めている。ここで桁を落とすのがこの関数の役目"
)]
fn to_table(x: f64) -> f32 {
    x as f32
}

/// 位相 (0 以上 1 未満) を、長さ `length` の段の位置と、そこから読む 4 点の重みにする (3 次のエルミート曲線)。
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "位相は 0 以上 1 未満なので、位置は 0 以上 length 以下に収まる。重みは 32-bit で足りる"
)]
#[inline]
fn place(length: usize, phase: f64) -> (usize, [f32; 4]) {
    let x = phase * length as f64;
    let index = (x as usize).min(length - 1);
    let f = (x - index as f64) as f32;
    let (square, cube) = (f * f, f * f * f);
    let weights = [
        square - 0.5 * cube - 0.5 * f,
        1.5 * cube - 2.5 * square + 1.0,
        2.0 * square - 1.5 * cube + 0.5 * f,
        0.5 * (cube - square),
    ];
    (index, weights)
}

/// 0 以上の値の整数部分と小数部分。
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "呼ぶ側が 0 以上で段やフレームの数より小さい値に寄せてから渡す"
)]
fn split(x: f64) -> (usize, f64) {
    let whole = x as usize;
    (whole, x - whole as f64)
}

/// 波形の並び (フレーム) と、その帯域を制限した段をまとめた表。作るときにだけ確保する。
#[derive(Debug, Clone, PartialEq)]
pub struct Wavetable {
    frames: usize,
    /// 波形 → 段 → 1 周期、の順に並べたもの。どの段も、周期の前後に、つながる点を [`BEFORE`] と [`AFTER`] だけ持つ。
    data: Vec<f32>,
}

impl Wavetable {
    /// 1 周期 [`WAVETABLE_SIZE`] サンプルの波形を並べたものから作る。直流は取り除く。
    ///
    /// # Errors
    ///
    /// 空のとき、長さが [`WAVETABLE_SIZE`] の倍数でないとき、波形が [`MAX_WAVETABLE_FRAMES`] より多いとき、
    /// 有限でない値があるとき。
    pub fn from_frames(samples: &[f64]) -> Result<Self, WavetableError> {
        if samples.is_empty() {
            return Err(WavetableError::Empty);
        }
        if !samples.len().is_multiple_of(WAVETABLE_SIZE) {
            return Err(WavetableError::PartialFrame { len: samples.len() });
        }
        let frames = samples.len() / WAVETABLE_SIZE;
        if frames > MAX_WAVETABLE_FRAMES {
            return Err(WavetableError::TooManyFrames { frames });
        }
        if samples.iter().any(|x| !x.is_finite()) {
            return Err(WavetableError::NotFinite);
        }
        let mut data = Vec::with_capacity(frames * frame_size());
        for frame in samples.as_chunks::<WAVETABLE_SIZE>().0 {
            let mut spectrum: Vec<Complex> = frame.iter().map(|x| [*x, 0.0]).collect();
            fft(&mut spectrum, false);
            push_levels(&mut data, &spectrum);
        }
        Ok(Self { frames, data })
    }

    /// 倍音の強さから作る。`amplitude(frame, harmonic)` は、`frame` 番めの波形の
    /// `harmonic` 倍音 (1 が基音) のサイン成分の振幅。`frames` は 1 以上
    /// [`MAX_WAVETABLE_FRAMES`] 以下に寄せる。有限でない振幅は 0 として扱う。
    #[must_use]
    pub fn from_harmonics(frames: usize, amplitude: impl Fn(usize, usize) -> f64) -> Self {
        let frames = frames.clamp(1, MAX_WAVETABLE_FRAMES);
        let mut data = Vec::with_capacity(frames * frame_size());
        let half = WAVETABLE_SIZE as f64 / 2.0;
        for frame in 0..frames {
            let mut spectrum = vec![[0.0, 0.0]; WAVETABLE_SIZE];
            let (low, high) = spectrum.split_at_mut(WAVETABLE_SIZE / 2);
            // sin(2 pi k n / N) のスペクトルは、k 番めが -i N/2、N-k 番めが +i N/2。
            let mirrored = high.iter_mut().rev();
            for (k, (positive, negative)) in low.iter_mut().skip(1).zip(mirrored).enumerate() {
                let a = amplitude(frame, k + 1);
                let a = if a.is_finite() { a } else { 0.0 };
                *positive = [0.0, -a * half];
                *negative = [0.0, a * half];
            }
            push_levels(&mut data, &spectrum);
        }
        Self { frames, data }
    }

    /// サイン → 三角 → ノコギリ → 矩形の 4 つの波形を並べた表。
    /// 混ぜても基音が打ち消し合わないよう、どの波形も基音の向きをそろえてある (ノコギリは下り)。
    #[must_use]
    pub fn basic_shapes() -> Self {
        Self::from_harmonics(4, |frame, harmonic| {
            let k = harmonic as f64;
            let odd = harmonic % 2 == 1;
            match frame {
                0 => f64::from(u8::from(harmonic == 1)),
                1 if odd => {
                    let sign = if harmonic % 4 == 1 { 1.0 } else { -1.0 };
                    sign * 8.0 / (PI * PI * k * k)
                }
                2 => FRAC_2_PI / k,
                3 if odd => 2.0 * FRAC_2_PI / k,
                _ => 0.0,
            }
        })
    }

    /// 波形 (フレーム) の数。
    #[must_use]
    pub fn frames(&self) -> usize {
        self.frames
    }

    /// `frame` 番めの波形の `level` 段 (前後の点も入る)。
    fn step(&self, frame: usize, level: usize) -> &[f32] {
        let of = |level: usize| {
            let place = PLACES.get(level).copied().unwrap_or(usize::MAX);
            place.saturating_add(frame * frame_size())
        };
        self.data.get(of(level)..of(level + 1)).unwrap_or_default()
    }

    /// `frame` 番めと次の波形を `morph` の割合で混ぜて、`level` 段を位相 `phase` (0 以上 1 未満) で読む。
    fn read(&self, frame: usize, morph: f32, level: usize, phase: f64) -> f64 {
        let (index, weights) = place(length_of(level), phase);
        let four = |frame: usize| {
            let own = self.step(frame, level).get(index..);
            own.and_then(|own| own.first_chunk::<4>().copied())
                .unwrap_or_default()
        };
        // 最後の波形の次は、読まない (`morph` は 0)。
        let next = (frame + 1).min(self.frames.saturating_sub(1));
        let (one, other) = (four(frame), four(next));
        let mut sum = [0.0; 4];
        for (sum, ((a, b), weight)) in sum.iter_mut().zip(one.iter().zip(&other).zip(&weights)) {
            *sum = (a + (b - a) * morph) * weight;
        }
        let [a, b, c, d] = sum;
        f64::from((a + c) + (b + d))
    }
}

/// 波形 1 つの、全部の段の長さ。
const fn frame_size() -> usize {
    let [.., size] = PLACES;
    size
}

/// 長さ [`WAVETABLE_SIZE`] のスペクトルから、倍音を半分ずつ減らした [`LEVELS`] 段の表を作って `data` の後ろに足す。
fn push_levels(data: &mut Vec<f32>, spectrum: &[Complex]) {
    let scale = 1.0 / WAVETABLE_SIZE as f64;
    for level in 0..LEVELS {
        let (length, harmonics) = (length_of(level), harmonics_of(level));
        let mut bins: Vec<Complex> = vec![[0.0, 0.0]; length];
        let positive = bins.iter_mut().zip(spectrum);
        for (bin, own) in positive.skip(1).take(harmonics) {
            *bin = *own;
        }
        let negative = bins.iter_mut().rev().zip(spectrum.iter().rev());
        for (bin, own) in negative.take(harmonics) {
            *bin = *own;
        }
        fft(&mut bins, true);
        let wave = bins.iter().map(|[re, _]| to_table(re * scale));
        let count = BEFORE + length + AFTER;
        data.extend(wave.cycle().skip(length - BEFORE).take(count));
    }
}

/// ウェーブテーブルを読むオシレーター。位相は毎フレーム足し込む。
///
/// 音の高さに合わせて段を選び、隣の段と混ぜる。どの高さでも、表に入っている倍音はナイキスト周波数を超えない
/// (一番上の倍音は、サンプルレートの 1/4 から 1/2 の間にある)。
#[derive(Debug, Clone, Copy)]
pub struct WavetableOsc {
    phase: f64,
    increment: f64,
    level: usize,
    blend: f64,
}

impl Default for WavetableOsc {
    fn default() -> Self {
        Self::new()
    }
}

impl WavetableOsc {
    #[must_use]
    pub const fn new() -> Self {
        Self {
            phase: 0.0,
            increment: f64::NAN,
            level: 0,
            blend: 0.0,
        }
    }

    /// いまの位相 (0 以上 1 未満)。
    #[must_use]
    pub const fn phase(&self) -> f64 {
        self.phase
    }

    /// 位相を決める (小数部分だけを使う)。
    pub fn set_phase(&mut self, phase: f64) {
        self.phase = phase.rem_euclid(1.0);
    }

    /// いまの位相の値を返してから、`increment` (周波数 / サンプルレート) だけ進む。
    /// `position` は表の中の位置 (0 が最初の波形、1 が最後の波形) で、隣り合う波形を混ぜる。
    pub fn tick(&mut self, table: &Wavetable, increment: f64, position: f64) -> f64 {
        let dt = increment.clamp(0.0, MAX_PHASE_INCREMENT);
        if dt != self.increment {
            self.increment = dt;
            // 段 l は 1024 / 2^l 本の倍音を持つ。1 フレームで 2^(l-1) / 2048 周期進むところで
            // 段 l だけになるように混ぜると、一番上の倍音がサンプルレートの 1/2 を超えない。
            let position = (dt * WAVETABLE_SIZE as f64).log2() + 1.0;
            (self.level, self.blend) = if position > 0.0 {
                split(position.min((LEVELS - 1) as f64))
            } else {
                (0, 0.0)
            };
        }
        let frames = table.frames.saturating_sub(1) as f64;
        let (frame, morph) = split(position.clamp(0.0, 1.0) * frames);
        let morph = to_table(morph);
        let p = self.phase;
        let low = table.read(frame, morph, self.level, p);
        let out = if self.blend > 0.0 {
            low + (table.read(frame, morph, self.level + 1, p) - low) * self.blend
        } else {
            low
        };
        let next = p + dt;
        self.phase = if next >= 1.0 { next - 1.0 } else { next };
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 表を読んだ値の、倍音をそのまま足した値からの誤差 (音の RMS に対する dB)。
    fn error_db(amplitude: fn(usize) -> f64, hz: f64) -> f64 {
        let table = Wavetable::from_harmonics(1, |_, harmonic| amplitude(harmonic));
        let mut osc = WavetableOsc::new();
        let increment = hz / 48_000.0;
        let sum = |level: usize, phase: f64| -> f64 {
            let own = (1..=harmonics_of(level)).map(|k| (k, amplitude(k)));
            let own = own.filter(|(_, own)| *own != 0.0);
            own.map(|(k, own)| own * (TAU * (k as f64 * phase).fract()).sin())
                .sum()
        };
        let (mut error, mut power) = (0.0, 0.0);
        for at in 0..1_000 {
            osc.set_phase(f64::from(at) * 0.618_034);
            let phase = osc.phase();
            let heard = osc.tick(&table, increment, 0.0);
            let low = sum(osc.level, phase);
            let told = if osc.blend > 0.0 {
                low + (sum(osc.level + 1, phase) - low) * osc.blend
            } else {
                low
            };
            error += (heard - told).powi(2);
            power += told.powi(2);
        }
        10.0 * (error / power).log10()
    }

    /// いちばん荒い表 (遠い倍音ばかり) でも、どの高さでも、近い。
    #[test]
    fn reading_a_table_is_close_to_the_sum_of_its_harmonics() {
        let far = |k: usize| f64::from(u8::from(k % 7 == 1));
        let mut worst = f64::MIN;
        for hz in [28.0, 41.3, 97.1, 440.0, 1_318.5, 4_186.0, 12_543.9] {
            let (own, saw) = (error_db(far, hz), error_db(|k| 1.0 / k as f64, hz));
            println!("{hz} Hz: far harmonics {own:.1} dB, saw {saw:.1} dB");
            assert!(saw < -80.0, "{hz} Hz: {saw}");
            worst = worst.max(own);
        }
        assert!(worst < -65.0, "{worst}");
        assert!(error_db(far, 18.0) < -50.0);
    }
}
