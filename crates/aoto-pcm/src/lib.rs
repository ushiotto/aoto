//! 読み込んだ音 ([`Pcm`]) と、その置き場 ([`Shelf`])。
//!
//! 音は、作ったあと変わらない。鳴らす側 (計画と、鳴っている発音) は、置き場から借りた手がかり ([`Sample`]) で読む。
//!
//! # 音声スレッドでは解放しない
//!
//! [`Sample`] を作れるのは [`Shelf::insert`] だけで、置き場は、入れた音の手がかりをいつも 1 つ持っている。置き場が音を手放すのは、
//! **ほかに誰も持っていないとき**だけ ([`Shelf::make_room`])。だから、発音が手がかりを写しても捨てても、増減するのは数だけで、
//! 音のメモリの解放は、置き場のあるスレッド (制御側) でしか起きない。計画の取り替え、Undo、トラックの削除、プロジェクトの
//! 取り替え、出力の開き直しの、どの順でも同じ: 決まりは、使う側の手順ではなく、型が持っている。
//!
//! 置き場そのものを捨てるとき (アプリの終わり) に、まだ借りられている音は、解放せずに置いていく ([`Shelf`] の `Drop`)。

mod shelf;

pub use shelf::{Refused, Room, Sample, Samples, Shelf, SoundKey};

use aoto_core::SampleRate;

/// 音の前後に置く、無音のフレーム数。補間が端の外を読むとき、場合分けをせずに 0 を読めるようにする。
pub const PAD_FRAMES: usize = 192;

/// 読み込んだ音 1 つ (32-bit float、チャンネルごとの列、もとのファイルのレートのまま)。
pub struct Pcm {
    /// 左 (モノラルなら、それだけ) と右。どちらも前後に [`PAD_FRAMES`] の 0 がつく。
    left: Vec<f32>,
    right: Option<Vec<f32>>,
    frames: usize,
    rate: SampleRate,
    broken: u64,
}

/// 長さだけを書く (中身は長い)。
impl std::fmt::Debug for Pcm {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let channels = if self.is_stereo() { 2 } else { 1 };
        write!(
            f,
            "Pcm({} x {channels}, {} Hz)",
            self.frames,
            self.rate.hz()
        )
    }
}

/// `frames` フレームの音の大きさ (バイト)。読み込む前に、台帳の値から求められる。
#[must_use]
pub fn resident_bytes(frames: u64, channels: u16) -> u64 {
    let padded = frames.saturating_add(2 * PAD_FRAMES as u64);
    padded
        .saturating_mul(u64::from(channels.clamp(1, 2)))
        .saturating_mul(size_of::<f32>() as u64)
}

/// 音を受け取って [`Pcm`] を作る。大きさは、はじめに決める (途中で伸ばさない)。
#[derive(Debug)]
pub struct Loader {
    left: Vec<f32>,
    right: Option<Vec<f32>>,
    frames: usize,
    rate: SampleRate,
    broken: u64,
}

impl Loader {
    /// `frames` フレーム、`channels` チャンネル (1 か 2) の音の置き場を確保する。確保できなければ `None`
    /// (メモリが足りないときに、プロセスごと落ちない)。
    #[must_use]
    pub fn new(frames: u64, channels: u16, rate: SampleRate) -> Option<Self> {
        let frames = usize::try_from(frames).ok()?;
        let reserve = || {
            let mut samples: Vec<f32> = Vec::new();
            let whole = frames.checked_add(2 * PAD_FRAMES)?;
            samples.try_reserve_exact(whole).ok()?;
            samples.resize(PAD_FRAMES, 0.0);
            Some(samples)
        };
        let (left, right) = match channels {
            1 => (reserve()?, None),
            2 => (reserve()?, Some(reserve()?)),
            _ => return None,
        };
        Some(Self {
            left,
            right,
            frames,
            rate,
            broken: 0,
        })
    }

    /// チャンネル交互の `samples` を足す。決めた長さを超えるぶんは、捨てる。
    ///
    /// 数でない値 (NaN) と無限大は 0 にして、数える ([`Pcm::broken_samples`]): 1 つでも混ざると、あとのエフェクトの状態が壊れる。
    pub fn push(&mut self, samples: &[f64]) {
        let end = PAD_FRAMES + self.frames;
        let broken = &mut self.broken;
        let mut clean = |sample: f64| {
            #[expect(
                clippy::cast_possible_truncation,
                reason = "32-bit float に丸める。入らない大きさは無限大になり、次の行で 0 になる"
            )]
            let sample = sample as f32;
            if sample.is_finite() {
                sample
            } else {
                *broken += 1;
                0.0
            }
        };
        let left = &mut self.left;
        match &mut self.right {
            None => {
                let room = end.saturating_sub(left.len());
                left.extend(samples.iter().take(room).map(|sample| clean(*sample)));
            }
            Some(right) => {
                let room = end.saturating_sub(left.len());
                for [l, r] in samples.as_chunks::<2>().0.iter().take(room) {
                    left.push(clean(*l));
                    right.push(clean(*r));
                }
            }
        }
    }

    /// 音を仕上げる。決めた長さに足りなければ `None`。
    #[must_use]
    pub fn finish(self) -> Option<Pcm> {
        let Self {
            mut left,
            mut right,
            frames,
            rate,
            broken,
        } = self;
        if left.len() != PAD_FRAMES + frames || frames == 0 {
            return None;
        }
        left.resize(left.len() + PAD_FRAMES, 0.0);
        if let Some(right) = &mut right {
            right.resize(right.len() + PAD_FRAMES, 0.0);
        }
        Some(Pcm {
            left,
            right,
            frames,
            rate,
            broken,
        })
    }
}

impl Pcm {
    /// 長さ (フレーム)。1 以上。
    #[must_use]
    pub const fn frames(&self) -> usize {
        self.frames
    }

    /// もとのファイルのサンプルレート。
    #[must_use]
    pub const fn rate(&self) -> SampleRate {
        self.rate
    }

    #[must_use]
    pub const fn is_stereo(&self) -> bool {
        self.right.is_some()
    }

    /// 0 に置き換えた、数でない値の数。
    #[must_use]
    pub const fn broken_samples(&self) -> u64 {
        self.broken
    }

    /// 使っているメモリ (バイト)。
    #[must_use]
    pub fn bytes(&self) -> u64 {
        resident_bytes(self.frames as u64, if self.is_stereo() { 2 } else { 1 })
    }

    /// 左 (モノラルなら、それだけ) と右の列。前後に [`PAD_FRAMES`] の 0 がついていて、フレーム `n` は添字 `PAD_FRAMES + n`。
    #[must_use]
    pub fn padded(&self) -> (&[f32], Option<&[f32]>) {
        (&self.left, self.right.as_deref())
    }

    /// フレーム `frame` の値 (モノラルなら左右に同じ値)。外は 0。
    #[must_use]
    pub fn frame(&self, frame: usize) -> [f32; 2] {
        let at = |samples: &[f32]| {
            let index = frame.saturating_add(PAD_FRAMES);
            samples.get(index).copied().unwrap_or(0.0)
        };
        let left = at(&self.left);
        [left, self.right.as_deref().map_or(left, at)]
    }

    /// 波形の絵のための、`buckets` 個に等分した区間ごとの最小と最大 (左右を合わせて)。
    #[must_use]
    pub fn outline(&self, buckets: usize) -> Vec<[f32; 2]> {
        let buckets = buckets.min(self.frames);
        let edge = |bucket: usize| {
            let whole = bucket as u128 * self.frames as u128 / buckets.max(1) as u128;
            PAD_FRAMES + usize::try_from(whole).unwrap_or(self.frames)
        };
        let columns = [Some(self.left.as_slice()), self.right.as_deref()];
        (0..buckets)
            .map(|bucket| {
                let range = edge(bucket)..edge(bucket + 1);
                let columns = columns.iter().flatten();
                let samples = columns.filter_map(|column| column.get(range.clone()));
                samples
                    .flatten()
                    .fold([f32::INFINITY, f32::NEG_INFINITY], |[low, high], x| {
                        [low.min(*x), high.max(*x)]
                    })
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rate() -> SampleRate {
        SampleRate::new(48_000).expect("rate")
    }

    #[test]
    fn a_stereo_sound_is_split_and_padded_and_broken_values_become_silence() {
        let mut loader = Loader::new(3, 2, rate()).expect("memory");
        loader.push(&[0.25, -0.25, f64::NAN, 0.5]);
        // 決めた長さを超えるぶんは、捨てる。
        loader.push(&[f64::INFINITY, 1e300, 0.9, 0.9]);
        let pcm = loader.finish().expect("complete");
        assert_eq!(pcm.frames(), 3);
        assert_eq!(pcm.broken_samples(), 3);
        assert_eq!(
            [0, 1, 2, 3].map(|n| pcm.frame(n)),
            [[0.25, -0.25], [0.0, 0.5], [0.0, 0.0], [0.0, 0.0],]
        );
        let (left, right) = pcm.padded();
        let right = right.expect("stereo");
        assert_eq!(left.len(), 3 + 2 * PAD_FRAMES);
        assert_eq!(right.len(), left.len());
        assert!(left[..PAD_FRAMES].iter().all(|x| *x == 0.0));
        let bytes = (left.len() + right.len()) * 4;
        assert_eq!(pcm.bytes(), bytes as u64);
        assert_eq!(
            pcm.outline(100),
            vec![[-0.25, 0.25], [0.0, 0.5], [0.0, 0.0]]
        );
        assert_eq!(pcm.outline(1), vec![[-0.25, 0.5]]);
    }

    #[test]
    fn a_short_or_impossible_sound_is_not_made() {
        let mut loader = Loader::new(3, 1, rate()).expect("memory");
        loader.push(&[0.1, 0.2]);
        assert!(loader.finish().is_none());
        assert!(Loader::new(0, 1, rate()).and_then(Loader::finish).is_none());
        assert!(Loader::new(1, 3, rate()).is_none());
        assert!(Loader::new(u64::MAX, 1, rate()).is_none());
        assert!(Loader::new(1 << 60, 1, rate()).is_none());
    }
}
