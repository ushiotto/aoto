//! ウェーブテーブルオシレーター。高い音ほど倍音の少ない表を使い、折り返し雑音を出さない。

use std::f64::consts::{FRAC_2_PI, PI, TAU};
use std::fmt;

use super::osc::MAX_PHASE_INCREMENT;

/// 1 周期ぶんの表の長さ (サンプル)。
pub const WAVETABLE_SIZE: usize = 2048;
/// 1 つのウェーブテーブルが持てる波形 (フレーム) の数の上限。
pub const MAX_WAVETABLE_FRAMES: usize = 256;
/// 表の段の数。段が 1 つ上がるごとに倍音の数が半分になり、最後の段は基音だけ。
const LEVELS: usize = 11;
/// 段 0 が持つ倍音の数。表の長さの半分 (ナイキスト) は含めない。
const TOP_HARMONICS: usize = WAVETABLE_SIZE / 2 - 1;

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

/// 位相 (0 以上 1 未満) を、表の位置と、次のサンプルとの間の割合にする。
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "位相は 0 以上 1 未満なので、位置は 0 以上 WAVETABLE_SIZE 以下に収まる"
)]
fn table_index(phase: f64) -> (usize, f64) {
    let x = phase * WAVETABLE_SIZE as f64;
    let index = x as usize;
    (index, x - index as f64)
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
    /// フレーム → 段 → 1 周期、の順に並べたもの。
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
        let mut data = Vec::with_capacity(frames * LEVELS * WAVETABLE_SIZE);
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
        let mut data = Vec::with_capacity(frames * LEVELS * WAVETABLE_SIZE);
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

    /// `frame` 番めの波形の `level` 段を、位相 `phase` (0 以上 1 未満) で読む (直線補間)。
    fn read(&self, frame: usize, level: usize, phase: f64) -> f64 {
        let base = (frame * LEVELS + level) * WAVETABLE_SIZE;
        let Some(table) = self.data.get(base..base + WAVETABLE_SIZE) else {
            return 0.0;
        };
        let (index, fraction) = table_index(phase);
        let at = |i: usize| table.get(i % WAVETABLE_SIZE).map_or(0.0, |x| f64::from(*x));
        let a = at(index);
        a + (at(index + 1) - a) * fraction
    }

    /// 段 `level` と `level + 1` を `blend` の割合で混ぜて読む。
    fn read_blended(&self, frame: usize, level: usize, blend: f64, phase: f64) -> f64 {
        let low = self.read(frame, level, phase);
        if blend > 0.0 {
            low + (self.read(frame, level + 1, phase) - low) * blend
        } else {
            low
        }
    }
}

/// スペクトルから、倍音を半分ずつ減らした [`LEVELS`] 段の表を作って `data` の後ろに足す。
fn push_levels(data: &mut Vec<f32>, spectrum: &[Complex]) {
    let scale = 1.0 / WAVETABLE_SIZE as f64;
    for level in 0..LEVELS {
        let harmonics = (TOP_HARMONICS + 1) >> level;
        let harmonics = harmonics.min(TOP_HARMONICS);
        let mut bins: Vec<Complex> = spectrum
            .iter()
            .enumerate()
            .map(|(k, bin)| {
                let harmonic = k.min(WAVETABLE_SIZE - k);
                if harmonic >= 1 && harmonic <= harmonics {
                    *bin
                } else {
                    [0.0, 0.0]
                }
            })
            .collect();
        fft(&mut bins, true);
        data.extend(bins.iter().map(|[re, _]| to_table(re * scale)));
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
            // 段 l は 1 周期あたり 1024 / 2^l 本の倍音を持つ。1 フレームで 2^(l-1) / 2048 周期進むところで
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
        let p = self.phase;
        let first = table.read_blended(frame, self.level, self.blend, p);
        let out = if morph > 0.0 {
            first + (table.read_blended(frame + 1, self.level, self.blend, p) - first) * morph
        } else {
            first
        };
        let next = p + dt;
        self.phase = if next >= 1.0 { next - 1.0 } else { next };
        out
    }
}
