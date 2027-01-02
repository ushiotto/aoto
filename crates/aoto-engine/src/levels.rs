//! 出てくる音の数: 内部の 64-bit float から、出力の 32-bit float への変え方と、書き出した音の要約。

use serde::Serialize;

use crate::chain::Frame;

/// トラックとマスターの出力の、大きさの上限 (約 +720 dB)。上限の数のトラックを足しても、32-bit float に入る。
const LOUDEST: f64 = 1e36;

/// トラックの音 `wet` を、`chunk` に足す。
pub(crate) fn mix(wet: &[Frame], chunk: &mut [f32]) {
    for (frame, [left, right]) in chunk.as_chunks_mut::<2>().0.iter_mut().zip(wet) {
        frame[0] += to_sample(*left);
        frame[1] += to_sample(*right);
    }
}

/// 出力形式の 32-bit float にする。大きさは止めない (0 dBFS を超えてもそのまま)。
/// 32-bit float の非正規化数 (約 1.2e-38 より小さい、-758 dB) になる値は、0 にする: 余韻が消えたあとの出力は、ちょうど 0。
/// [`LOUDEST`] を超える値は、そこに寄せる: 上限いっぱいの EQ を何段も重ねると 32-bit float に入らない大きさになり、
/// 無限大どうしの和は数でなくなる。-0.0 と、数でないもの (NaN) は、そのまま。
#[expect(
    clippy::cast_possible_truncation,
    reason = "出力は f32 と決まっている。ここで桁を落とすのがこの関数の役目"
)]
pub(crate) fn to_sample(x: f64) -> f32 {
    let sample = x.clamp(-LOUDEST, LOUDEST) as f32;
    if sample.is_subnormal() {
        return 0.0;
    }
    sample
}

/// 書き出した音の要約。AI が音を「数値で」確認するために使う。
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Stats {
    pub frames: usize,
    pub seconds: f64,
    /// ピーク (dBFS)。0 を超えていれば割れている。無音は null。
    pub peak_db: Option<f64>,
    /// RMS (dBFS)。無音は null。
    pub rms_db: Option<f64>,
    /// 0 dBFS を超えたサンプル数。
    pub samples_over_0db: usize,
}

#[must_use]
pub fn analyze(samples: &[f32], sample_rate: u32) -> Stats {
    let mut levels = Levels::default();
    levels.add(samples);
    levels.stats(sample_rate)
}

/// 少しずつ渡された音の音量 ([`analyze`] と同じもの)。
#[derive(Debug, Clone, Default)]
pub struct Levels {
    peak: f64,
    sum_sq: f64,
    over: usize,
    count: usize,
}

impl Levels {
    /// ステレオ interleaved の続き。
    pub fn add(&mut self, samples: &[f32]) {
        self.count += samples.len();
        for s in samples {
            let a = f64::from(s.abs());
            self.peak = self.peak.max(a);
            self.sum_sq += a * a;
            self.over += usize::from(a > 1.);
        }
    }
    #[must_use]
    pub fn stats(self, sample_rate: u32) -> Stats {
        let Self {
            peak,
            sum_sq,
            over,
            count,
        } = self;
        let to_db = |v: f64| (v > 0.0).then(|| 20.0 * v.log10());
        let rms = if count == 0 {
            0.0
        } else {
            (sum_sq / count as f64).sqrt()
        };
        let frames = count / 2;
        Stats {
            frames,
            seconds: frames as f64 / f64::from(sample_rate),
            peak_db: to_db(peak),
            rms_db: to_db(rms),
            samples_over_0db: over,
        }
    }
}
