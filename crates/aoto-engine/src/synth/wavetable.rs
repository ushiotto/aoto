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
/// 曲線が、周期の頭より前と、終わりより後に読む点の数 (位相が、丸めで 1 ちょうどになったときのぶんも)。
const BEFORE: usize = 1;
const AFTER: usize = 3;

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

/// 位相 (0 以上 1 以下) を、長さ `length` の段の位置と、そこから読む 4 点の重みにする (3 次のエルミート曲線)。
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "位相は 0 以上 1 以下なので、位置は 0 以上 length 以下に収まる。重みは 32-bit で足りる"
)]
#[inline]
fn place(length: f64, phase: f64) -> (usize, [f32; 4]) {
    /// 重みごとの、3 次、2 次、1 次、定数の係数。
    const CURVE: [[f32; 4]; 4] = [
        [-0.5, 1.5, -1.5, 0.5],
        [1.0, -2.5, 2.0, -0.5],
        [-0.5, 0.0, 0.5, 0.0],
        [0.0, 1.0, 0.0, 0.0],
    ];
    let x = phase * length;
    let index = x as usize;
    let f = (x - index as f64) as f32;
    let weights = CURVE.into_iter().fold([0.0; 4], |mut sum, own| {
        for (sum, own) in sum.iter_mut().zip(own) {
            *sum = *sum * f + own;
        }
        sum
    });
    (index, weights)
}

/// `row` の `index` から 4 点。
#[inline]
fn four(row: &[f32], index: usize) -> [f32; 4] {
    let own = row.get(index..index + 4).and_then(<[f32]>::first_chunk);
    own.copied().unwrap_or_default()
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
    /// 波形 → 段、の順に並べた、1 周期の前半の平均。後半の平均は、この符号を変えたもの (直流は取り除いてある)。
    halves: Vec<f32>,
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
        let mut halves = Vec::with_capacity(frames * LEVELS);
        for frame in samples.as_chunks::<WAVETABLE_SIZE>().0 {
            let mut spectrum: Vec<Complex> = frame.iter().map(|x| [*x, 0.0]).collect();
            fft(&mut spectrum, false);
            push_levels((&mut data, &mut halves), &spectrum);
        }
        Ok(Self {
            frames,
            data,
            halves,
        })
    }

    /// 倍音の強さから作る。`amplitude(frame, harmonic)` は、`frame` 番めの波形の
    /// `harmonic` 倍音 (1 が基音) のサイン成分の振幅。`frames` は 1 以上
    /// [`MAX_WAVETABLE_FRAMES`] 以下に寄せる。有限でない振幅は 0 として扱う。
    #[must_use]
    pub fn from_harmonics(frames: usize, amplitude: impl Fn(usize, usize) -> f64) -> Self {
        let frames = frames.clamp(1, MAX_WAVETABLE_FRAMES);
        let mut data = Vec::with_capacity(frames * frame_size());
        let mut halves = Vec::with_capacity(frames * LEVELS);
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
            push_levels((&mut data, &mut halves), &spectrum);
        }
        Self {
            frames,
            data,
            halves,
        }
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

    /// `frame` 番めの波形の `level` 段の、前半の平均。
    fn half(&self, frame: usize, level: usize) -> f32 {
        let own = self.halves.get(frame * LEVELS + level.min(LEVELS - 1));
        own.copied().unwrap_or_default()
    }

    /// `steps` の段で読むもの。
    #[must_use]
    pub fn reader(&self, steps: Steps) -> Reader<'_> {
        let mut reader = Reader {
            table: self,
            steps,
            lengths: [steps.level, steps.level + 1].map(|level| length_of(level) as f64),
            last: self.frames.saturating_sub(1) as f64,
            frame: 0,
            rows: [&[]; 4],
            halves: [0.0; 4],
        };
        reader.turn_to(0);
        reader
    }
}

/// 決まった高さで表を読むもの。読んでいる波形を覚えているので、位置が少しずつ動くあいだは、探し直さない。
#[derive(Debug, Clone, Copy)]
pub struct Reader<'a> {
    table: &'a Wavetable,
    steps: Steps,
    /// 混ぜる 2 つの段の長さ。
    lengths: [f64; 2],
    /// 最後の波形の番号。
    last: f64,
    frame: usize,
    /// `frame` と次の波形の、`steps` の段と、次の段。
    rows: [&'a [f32]; 4],
    /// その、前半の平均。
    halves: [f32; 4],
}

impl Reader<'_> {
    fn turn_to(&mut self, frame: usize) {
        // 最後の波形の次は、読まない (混ぜる割合は 0)。最後の段の次も。
        let next = (frame + 1).min(self.table.frames.saturating_sub(1));
        let level = self.steps.level;
        self.frame = frame;
        let places = [
            (frame, level),
            (next, level),
            (frame, level + 1),
            (next, level + 1),
        ];
        self.rows = places.map(|(frame, level)| self.table.step(frame, level));
        self.halves = places.map(|(frame, level)| self.table.half(frame, level));
    }

    /// 位相 `phase` (0 以上 1 以下) の値。`position` は表の中の位置 (0 が最初の波形、1 が最後の波形) で、
    /// 隣り合う波形を混ぜる。`lean` は、周期の前半を速く読むときに、読む長さの割合が前半で増え、後半で減るぶん (同じ速さなら 0。
    /// 前半を周期の 0.1 で読むなら -0.8): そのままでは残る直流を引く。
    #[inline]
    #[must_use]
    pub fn read(&mut self, position: f64, phase: f64, lean: f64) -> f64 {
        let (frame, morph) = split(position.clamp(0.0, 1.0) * self.last);
        if frame != self.frame {
            self.turn_to(frame);
        }
        let (morph, blend) = (to_table(morph), to_table(self.steps.blend));
        let [low, low_next, high, high_next] = self.rows;
        let [low_length, high_length] = self.lengths;
        let mut sum = [0.0; 4];
        let halves = [
            (low, low_next, low_length, 1.0 - blend),
            (high, high_next, high_length, blend),
        ];
        for (row, next, length, share) in halves {
            let (index, weights) = place(length, phase);
            let (one, other) = (four(row, index), four(next, index));
            let points = one.iter().zip(&other).zip(&weights);
            for (sum, ((a, b), weight)) in sum.iter_mut().zip(points) {
                *sum += (a + (b - a) * morph) * weight * share;
            }
        }
        let [a, b, c, d] = sum;
        let [low, low_next, high, high_next] = self.halves;
        let low = low + (low_next - low) * morph;
        let high = high + (high_next - high) * morph;
        let half = low + (high - low) * blend;
        f64::from((a + c) + (b + d)) - f64::from(half) * lean
    }
}

/// 波形 1 つの、全部の段の長さ。
const fn frame_size() -> usize {
    let [.., size] = PLACES;
    size
}

/// 長さ [`WAVETABLE_SIZE`] のスペクトルから、倍音を半分ずつ減らした [`LEVELS`] 段の表を作って `data` の後ろに、前半の平均を `halves` の後ろに足す。
fn push_levels((data, halves): (&mut Vec<f32>, &mut Vec<f32>), spectrum: &[Complex]) {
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
        let half = length / 2;
        // 両端は半分ずつ (台形)。
        let ends = [0, half].map(|at| bins.get(at).map_or(0.0, |[re, _]| re * 0.5));
        let inner = bins.iter().take(half).skip(1).map(|[re, _]| re);
        let sum = inner.sum::<f64>() + ends.iter().sum::<f64>();
        halves.push(to_table(sum * scale / half as f64));
        let wave = bins.iter().map(|[re, _]| to_table(re * scale));
        let count = BEFORE + length + AFTER;
        data.extend(wave.cycle().skip(length - BEFORE).take(count));
    }
}

/// 音の高さに合う段と、次の段を混ぜる割合。どの高さでも、表に入っている倍音はナイキスト周波数を超えない
/// (一番上の倍音は、サンプルレートの 1/4 から 1/2 の間にある)。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Steps {
    level: usize,
    blend: f64,
}

impl Steps {
    /// 1 フレームに `increment` (周波数 / サンプルレート) 周期進むときの段。
    #[must_use]
    pub fn of(increment: f64) -> Self {
        let dt = increment.clamp(0.0, MAX_PHASE_INCREMENT);
        // 段 l は 1024 / 2^l 本の倍音を持つ。1 フレームで 2^(l-1) / 2048 周期進むところで
        // 段 l だけになるように混ぜると、一番上の倍音がサンプルレートの 1/2 を超えない。
        let place = (dt * WAVETABLE_SIZE as f64).log2() + 1.0;
        let (level, blend) = if place > 0.0 {
            split(place.min((LEVELS - 1) as f64))
        } else {
            (0, 0.0)
        };
        Self { level, blend }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 表を読んだ値の、倍音をそのまま足した値からの誤差 (音の RMS に対する dB)。
    fn error_db(amplitude: fn(usize) -> f64, hz: f64) -> f64 {
        let table = Wavetable::from_harmonics(1, |_, harmonic| amplitude(harmonic));
        let steps = Steps::of(hz / 48_000.0);
        let sum = |level: usize, phase: f64| -> f64 {
            let own = (1..=harmonics_of(level)).map(|k| (k, amplitude(k)));
            let own = own.filter(|(_, own)| *own != 0.0);
            own.map(|(k, own)| own * (TAU * (k as f64 * phase).fract()).sin())
                .sum()
        };
        let (mut error, mut power) = (0.0, 0.0);
        for at in 0..1_000 {
            let phase = (f64::from(at) * 0.618_034).fract();
            let heard = table.reader(steps).read(0.0, phase, 0.0);
            let low = sum(steps.level, phase);
            let told = if steps.blend > 0.0 {
                low + (sum(steps.level + 1, phase) - low) * steps.blend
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
