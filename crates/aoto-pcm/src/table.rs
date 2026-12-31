//! ウェーブテーブルオシレーター。高い音ほど倍音の少ない表を使い、折り返し雑音を出さない。

use std::f64::consts::TAU;
use std::fmt;

use crate::Pcm;

/// 1 フレームで進む位相 (周波数 / サンプルレート) の上限。ナイキスト周波数にあたる。
pub const MAX_PHASE_INCREMENT: f64 = 0.5;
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
    /// メモリを確保できない。
    NoMemory,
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
            Self::NoMemory => write!(f, "there is no memory for the wavetable"),
        }
    }
}

impl std::error::Error for WavetableError {}

type Complex = [f64; 2];

/// 2 の累乗の長さの FFT。`inverse` のときも 1/N は掛けない。
pub(crate) fn fft(data: &mut [Complex], inverse: bool) {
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
#[inline]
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
    /// 有限でない値があるとき、メモリを確保できないとき。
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
        let mut table = Self::with_room(frames).ok_or(WavetableError::NoMemory)?;
        for frame in samples.as_chunks::<WAVETABLE_SIZE>().0 {
            table.push(&spectrum_of(frame));
        }
        Ok(table)
    }

    /// 音声ファイルの音を切ったもの: [`WAVETABLE_SIZE`] フレームずつか、それより短ければ、全体で 1 周期。左右は平均する。直流のほかは、何も
    /// 変えない: 大きさはそろえず、1 を超える値も、段差も、そのまま。
    ///
    /// # Errors
    ///
    /// 長さが合わないとき ([`aoto_core::AssetSource::cycles`] が通る長さだけが合う)、メモリを確保できないとき。
    pub fn cut(sound: &Pcm) -> Result<Self, WavetableError> {
        let len = sound.frames();
        let short = len < WAVETABLE_SIZE;
        if !short && !len.is_multiple_of(WAVETABLE_SIZE) {
            return Err(WavetableError::PartialFrame { len });
        }
        let frames = len.div_ceil(WAVETABLE_SIZE);
        if frames > MAX_WAVETABLE_FRAMES {
            return Err(WavetableError::TooManyFrames { frames });
        }
        let mut table = Self::with_room(frames).ok_or(WavetableError::NoMemory)?;
        for frame in 0..frames {
            let from = frame * WAVETABLE_SIZE;
            let wave: Vec<f64> = (from..len.min(from + WAVETABLE_SIZE))
                .map(|at| {
                    let [left, right] = sound.frame(at).map(f64::from);
                    f64::midpoint(left, right)
                })
                .collect();
            table.push(&if short {
                stretched_spectrum_of(&wave)
            } else {
                spectrum_of(&wave)
            });
        }
        Ok(table)
    }

    /// 波形 `frames` 個ぶんのメモリを確保した、空の表。
    fn with_room(frames: usize) -> Option<Self> {
        let (mut data, mut halves) = (Vec::new(), Vec::new());
        data.try_reserve_exact(frames * frame_size()).ok()?;
        halves.try_reserve_exact(frames * LEVELS).ok()?;
        Some(Self {
            frames: 0,
            data,
            halves,
        })
    }

    /// 長さ [`WAVETABLE_SIZE`] のスペクトルの波形を、後ろに足す。
    fn push(&mut self, spectrum: &[Complex]) {
        push_levels((&mut self.data, &mut self.halves), spectrum);
        self.frames += 1;
    }

    /// 波形 `frames` 個の表が使うメモリ (バイト)。
    #[must_use]
    pub const fn bytes_of(frames: u64) -> u64 {
        frames * ((frame_size() + LEVELS) * size_of::<f32>()) as u64
    }

    /// 波形 (フレーム) の数。
    #[must_use]
    pub fn frames(&self) -> usize {
        self.frames
    }

    /// `frame` 番めの波形の `level` 段 (前後の点も入る)。
    #[inline]
    fn step(&self, frame: usize, level: usize) -> &[f32] {
        let of = |level: usize| {
            let place = PLACES.get(level).copied().unwrap_or(usize::MAX);
            place.saturating_add(frame * frame_size())
        };
        self.data.get(of(level)..of(level + 1)).unwrap_or_default()
    }

    /// `frame` 番めの波形 1 周期の、いちばん細かい段。
    pub(crate) fn cycle(&self, frame: usize) -> Vec<f64> {
        let own = self.step(frame, 0).iter().skip(BEFORE).take(length_of(0));
        own.copied().map(f64::from).collect()
    }

    /// `frame` 番めの波形の `level` 段の、前半の平均。
    #[inline]
    fn half(&self, frame: usize, level: usize) -> f32 {
        let own = self.halves.get(frame * LEVELS + level.min(LEVELS - 1));
        own.copied().unwrap_or_default()
    }

    /// `steps` の段で読むもの。
    #[inline]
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
    #[inline]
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

fn spectrum_of(wave: &[f64]) -> Vec<Complex> {
    let mut spectrum: Vec<Complex> = wave.iter().map(|x| [*x, 0.0]).collect();
    fft(&mut spectrum, false);
    spectrum
}

/// どんな長さの 1 周期 `wave` も、[`WAVETABLE_SIZE`] フレームにする。ちょうどの長さなら、値は変えない。ほかの長さなら、直流は取り除く。
pub(crate) fn stretched(wave: &[f64]) -> Vec<f32> {
    if wave.len() == WAVETABLE_SIZE {
        return wave.iter().map(|value| to_table(*value)).collect();
    }
    let mut spectrum = stretched_spectrum_of(wave);
    fft(&mut spectrum, true);
    let scale = 1.0 / WAVETABLE_SIZE as f64;
    spectrum
        .iter()
        .map(|[re, _]| to_table(re * scale))
        .collect()
}

/// 1 周期 `wave` と、同じ倍音を持つ波形の、長さ [`WAVETABLE_SIZE`] のスペクトル。[`WAVETABLE_SIZE`] より短ければ、もとの点では、もとの値を
/// 通る。長ければ、表に入らない倍音 ([`TOP_HARMONICS`] より上) は捨てる。
fn stretched_spectrum_of(wave: &[f64]) -> Vec<Complex> {
    let count = wave.len();
    let turn = |at: usize| (at as f64 / count as f64 * TAU).sin_cos();
    let turns: Vec<(f64, f64)> = (0..count).map(turn).collect();
    // 頭の値を引いておく: 直流だけの波形は、丸めも残さず、無音になる。
    let first = wave.first().copied().unwrap_or_default();
    let mut spectrum: Vec<Complex> = vec![[0.0, 0.0]; WAVETABLE_SIZE];
    for harmonic in 1..=(count / 2).min(TOP_HARMONICS) {
        let [mut re, mut im] = [0.0, 0.0];
        for (at, value) in wave.iter().enumerate() {
            let own = turns.get(at * harmonic % count).copied();
            let (sin, cos) = own.unwrap_or_default();
            re += (value - first) * cos;
            im -= (value - first) * sin;
        }
        // いちばん上 (点 2 つで 1 周期) は、正と負の両方の周波数に分ける。
        let share = if harmonic * 2 == count { 0.5 } else { 1.0 };
        let scale = share * WAVETABLE_SIZE as f64 / count as f64;
        let places = [(harmonic, 1.0), (WAVETABLE_SIZE - harmonic, -1.0)];
        for (place, sign) in places {
            if let Some(bin) = spectrum.get_mut(place) {
                *bin = [re * scale, sign * im * scale];
            }
        }
    }
    spectrum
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
    #[inline]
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

    /// サイン成分の振幅から作った、波形 1 つの表。
    fn of_harmonics(amplitude: fn(usize) -> f64) -> Wavetable {
        let mut wave = vec![0.0; WAVETABLE_SIZE];
        for k in 1..WAVETABLE_SIZE / 2 {
            let own = amplitude(k);
            for (at, value) in wave.iter_mut().enumerate().filter(|_| own != 0.0) {
                let phase = (k * at % WAVETABLE_SIZE) as f64 / WAVETABLE_SIZE as f64;
                *value += own * (TAU * phase).sin();
            }
        }
        Wavetable::from_frames(&wave).expect("a wave")
    }

    /// 表を読んだ値の、倍音をそのまま足した値からの誤差 (音の RMS に対する dB)。
    fn error_db(amplitude: fn(usize) -> f64, hz: f64) -> f64 {
        let table = of_harmonics(amplitude);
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

    fn sound(channels: u16, samples: &[f64]) -> Pcm {
        let rate = aoto_core::SampleRate::new(44_100).expect("rate");
        let frames = samples.len() / usize::from(channels);
        let mut loader = crate::Loader::new(frames as u64, channels, rate).expect("memory");
        loader.push(samples);
        loader.finish().expect("complete")
    }

    /// `frame` 番めの波形の、全部の倍音がある段 (前後の点は除く)。
    fn whole(table: &Wavetable, frame: usize) -> Vec<f64> {
        let own = table.step(frame, 0);
        own[BEFORE..own.len() - AFTER]
            .iter()
            .map(|x| f64::from(*x))
            .collect()
    }

    /// 切った表は、もとの点で、もとの値から直流を引いた値を通る: 大きさはそろえず、1 を超えても、段差も、そのまま。
    #[test]
    fn a_cut_sound_keeps_its_level_its_edges_and_what_is_over_full_scale() {
        let square = |at: usize| if at < 700 { 3.0 } else { -1.5 };
        let quiet = |at: usize| (TAU * at as f64 / 2_048.0).sin() * 0.01;
        let mut both: Vec<f64> = (0..WAVETABLE_SIZE).map(square).collect();
        both.extend((0..WAVETABLE_SIZE).map(quiet));
        let table = Wavetable::cut(&sound(1, &both)).expect("two cycles");
        assert_eq!(table.frames(), 2);
        for (frame, wave) in both.chunks(WAVETABLE_SIZE).enumerate() {
            let mean = wave.iter().sum::<f64>() / 2_048.0;
            // ナイキストの成分だけは、表に入らない。
            let top = wave.iter().enumerate();
            let top = top
                .map(|(at, x)| if at % 2 == 0 { *x } else { -x })
                .sum::<f64>()
                / 2_048.0;
            let steps = length_of(0) / WAVETABLE_SIZE;
            let read = whole(&table, frame);
            for (at, x) in wave.iter().enumerate() {
                let odd = if at % 2 == 0 { top } else { -top };
                let far = (read[at * steps] - (x - mean - odd)).abs();
                assert!(far < 1e-5, "{frame} {at}: {far}");
            }
        }
    }

    /// 短い 1 周期は、どの長さでも、同じ倍音のまま伸ばす: もとの点では、もとの値を通る。
    #[test]
    fn a_short_cycle_is_stretched_without_new_harmonics() {
        for count in [16, 17, 100, 600, 1_023, 1_024, 2_047] {
            let wave: Vec<f64> = (0..count)
                .map(|at| {
                    let phase = f64::from(at) / f64::from(count);
                    0.7 * (TAU * phase).sin() - 1.3 * (TAU * phase * 5.0).cos() + 0.4
                })
                .collect();
            let table = Wavetable::cut(&sound(1, &wave)).expect("one cycle");
            assert_eq!(table.frames(), 1);
            let read = whole(&table, 0);
            for (at, value) in read.iter().enumerate() {
                let phase = at as f64 / read.len() as f64;
                let own = 0.7 * (TAU * phase).sin() - 1.3 * (TAU * phase * 5.0).cos();
                assert!((value - own).abs() < 1e-5, "{count} {at}: {value} {own}");
            }
        }
        // 点 2 つで 1 周期の、いちばん上の倍音も、大きさを保つ。
        let wave: Vec<f64> = (0..16)
            .map(|at| if at % 2 == 0 { 1.0 } else { -1.0 })
            .collect();
        let table = Wavetable::cut(&sound(1, &wave)).expect("one cycle");
        let peak = whole(&table, 0).into_iter().fold(0.0, f64::max);
        assert!((peak - 1.0).abs() < 1e-5, "{peak}");
    }

    /// 左右は平均する。直流だけの周期と、打ち消し合う左右は、ちょうど無音。
    #[test]
    fn sides_are_averaged_and_a_level_alone_is_silence() {
        let sides: Vec<f64> = (0..WAVETABLE_SIZE)
            .flat_map(|at| {
                let own = (TAU * at as f64 / 2_048.0).sin();
                [own, own * 0.5]
            })
            .collect();
        let table = Wavetable::cut(&sound(2, &sides)).expect("one cycle");
        let peak = whole(&table, 0).into_iter().fold(0.0, f64::max);
        assert!((peak - 0.75).abs() < 1e-5, "{peak}");
        for level in [0.1, 0.8] {
            for count in [16, 33, 600, 2_047, 2_048] {
                let flat = Wavetable::cut(&sound(1, &vec![level; count])).expect("one cycle");
                assert!(
                    flat.data.iter().chain(&flat.halves).all(|x| *x == 0.0),
                    "{count}"
                );
            }
            let against = [level, -level].repeat(WAVETABLE_SIZE);
            let flat = Wavetable::cut(&sound(2, &against)).expect("one cycle");
            assert!(flat.data.iter().all(|x| *x == 0.0));
        }
    }

    /// 大きさは、読む前に言うとおり。決まりに合わない長さは、切らない。
    #[test]
    fn a_table_takes_the_memory_it_says_and_no_odd_length() {
        for frames in [1, 3] {
            let table =
                Wavetable::cut(&sound(1, &vec![0.0; frames * WAVETABLE_SIZE])).expect("a table");
            let held = (table.data.capacity() + table.halves.capacity()) * 4;
            assert_eq!(held as u64, Wavetable::bytes_of(frames as u64));
        }
        let cut = |len: usize| Wavetable::cut(&sound(1, &vec![0.0; len])).map(drop);
        assert_eq!(cut(3_000), Err(WavetableError::PartialFrame { len: 3_000 }));
        let frames = MAX_WAVETABLE_FRAMES + 1;
        assert_eq!(
            cut(frames * WAVETABLE_SIZE),
            Err(WavetableError::TooManyFrames { frames })
        );
    }

    /// 切り方の決まりは `aoto-core` の表 ([`aoto_core::AssetSource::cycles`]) が持つ。長さと上限が、同じ。
    #[test]
    fn the_model_and_the_table_agree_on_the_sizes() {
        assert_eq!(aoto_core::TABLE_CYCLE_FRAMES, WAVETABLE_SIZE as u64);
        assert_eq!(aoto_core::MAX_TABLE_CYCLES, MAX_WAVETABLE_FRAMES as u64);
    }
}
