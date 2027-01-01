//! 読み込んだ音 ([`Pcm`]) と、その置き場 ([`Shelf`])、ウェーブテーブルの表 ([`table`])。
//!
//! 音は、作ったあと変わらない。鳴らす側 (計画と、鳴っている発音) は、置き場から借りた手がかり ([`Sample`]) で読む。
//!
//! # 音声スレッドでは解放しない
//!
//! [`Sample`] を作れるのは [`Shelf::insert`] だけで、置き場は、入れた音の手がかりをいつも 1 つ持っている。置き場が音を手放すのは、
//! **ほかに誰も持っていないとき**だけ ([`Shelf::make_room`])。だから、発音が手がかりを写しても捨てても、増減するのは数だけで、
//! 音のメモリの解放は、置き場のあるスレッド (制御側) でしか起きない。音から作った表 ([`Table`]) も、同じ。計画の取り替え、Undo、トラックの削除、プロジェクトの
//! 取り替え、出力の開き直しの、どの順でも同じ: 決まりは、使う側の手順ではなく、型が持っている。
//!
//! 置き場そのものを捨てるとき (アプリの終わり) に、まだ借りられている音は、解放せずに置いていく ([`Shelf`] の `Drop`)。

mod beat;
mod cutter;
mod onsets;
mod outline;
mod peaks;
mod pieces;
mod shelf;
pub mod table;
mod wave_text;

pub use beat::{Beat, BeatFinder, NoBeat, BEAT_TEMPOS};
pub use cutter::{CutError, Cutter, Cutting, CycleLength, OwnCycle};
pub use onsets::HitFinder;
pub use outline::{Outliner, OUTLINE_POINTS, OUTLINE_UNIT};
pub use pieces::{Piece, PieceLoader, Seal, Survey, Surveyor, PIECE_FRAMES};
pub use shelf::{Cut, Refused, Room, Sample, Samples, Shelf, SoundKey, Streamed, Table};
pub use wave_text::{wave_columns, wave_text, WAVE_COLUMNS, WAVE_LETTERS, WAVE_TOP};

use std::ops::Range;

use aoto_core::SampleRate;
use peaks::Peaks;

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
    /// 波形の絵。多くても 4 KiB なので、[`Pcm::bytes`] には数えない。
    outline: Vec<[i16; 2]>,
    /// 範囲を決めた絵 ([`Pcm::outline_of`]) のための表。
    peaks: Peaks,
    /// 打音の頭。
    onsets: Vec<u32>,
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

/// `frames` フレームの音の大きさ (バイト。絵の表を含む)。読み込む前に、台帳の値から求められる。
#[must_use]
pub fn resident_bytes(frames: u64, channels: u16) -> u64 {
    let padded = frames.saturating_add(2 * PAD_FRAMES as u64);
    padded
        .saturating_mul(u64::from(channels.clamp(1, 2)))
        .saturating_mul(size_of::<f32>() as u64)
        .saturating_add(Peaks::bytes(frames))
}

/// 音を受け取って [`Pcm`] を作る。大きさは、はじめに決める (途中で伸ばさない)。
#[derive(Debug)]
pub struct Loader {
    left: Vec<f32>,
    right: Option<Vec<f32>>,
    frames: usize,
    rate: SampleRate,
    broken: u64,
    outliner: Outliner,
    peaks: Peaks,
}

/// 1 度にきれいにするサンプルの数。偶数なので、ステレオの 1 フレームを分けない。
const BATCH: usize = 1024;

/// チャンネル交互の `samples` を、鳴らせる値にして、ひとかたまりずつ `each` に渡す。
///
/// 数でない値 (NaN) と無限大は 0 にして、`broken` に数える: 1 つでも混ざると、あとのエフェクトの状態が壊れる。
pub(crate) fn in_batches(samples: &[f64], broken: &mut u64, mut each: impl FnMut(&[f32])) {
    let mut batch = [0.0; BATCH];
    for samples in samples.chunks(BATCH) {
        for (clean, sample) in batch.iter_mut().zip(samples) {
            #[expect(
                clippy::cast_possible_truncation,
                reason = "32-bit float に丸める。入らない大きさは無限大になり、次の行で 0 になる"
            )]
            let sample = *sample as f32;
            *clean = if sample.is_finite() {
                sample
            } else {
                *broken += 1;
                0.0
            };
        }
        each(batch.get(..samples.len()).unwrap_or_default());
    }
}

impl Loader {
    /// `frames` フレーム、`channels` チャンネル (1 か 2) の音の置き場を、絵の表まで含めて確保する。確保できなければ `None`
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
            outliner: Outliner::new(frames as u64, channels)?,
            peaks: Peaks::reserve(frames)?,
        })
    }

    /// チャンネル交互の `samples` を足す。決めた長さを超えるぶんは、捨てる。
    ///
    /// 数でない値 (NaN) と無限大は 0 にして、数える ([`Pcm::broken_samples`])。
    pub fn push(&mut self, samples: &[f64]) {
        let Self {
            left,
            right,
            broken,
            outliner,
            ..
        } = self;
        let channels = if right.is_some() { 2 } else { 1 };
        let room = (PAD_FRAMES + self.frames).saturating_sub(left.len());
        let taken = room.min(samples.len() / channels) * channels;
        let samples = samples.get(..taken).unwrap_or_default();
        in_batches(samples, broken, |samples| {
            outliner.push_clean(samples);
            match right {
                None => left.extend(samples),
                Some(right) => {
                    let frames = samples.as_chunks::<2>().0;
                    left.extend(frames.iter().map(|[l, _]| l));
                    right.extend(frames.iter().map(|[_, r]| r));
                }
            }
        });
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
            outliner,
            mut peaks,
        } = self;
        if left.len() != PAD_FRAMES + frames || frames == 0 {
            return None;
        }
        left.resize(left.len() + PAD_FRAMES, 0.0);
        if let Some(right) = &mut right {
            right.resize(right.len() + PAD_FRAMES, 0.0);
        }
        peaks.fill(sounding(&left, right.as_deref(), frames));
        Some(Pcm {
            onsets: onsets::find(&left, right.as_deref(), frames, rate),
            outline: outliner.finish()?,
            peaks,
            left,
            right,
            frames,
            rate,
            broken,
        })
    }
}

/// `frames` フレームの音の範囲 `span` を、多くても `points` 個に等分する。1 つは、1 フレームより短くしない。
pub(crate) fn even_parts(
    span: &Range<usize>,
    frames: usize,
    points: usize,
) -> impl Iterator<Item = Range<usize>> {
    let start = span.start;
    let length = span.end.min(frames).saturating_sub(start);
    let points = points.min(length);
    let edge = move |point: usize| {
        let whole = length as u128 * point as u128 / points.max(1) as u128;
        start + usize::try_from(whole).unwrap_or(length)
    };
    (0..points).map(move |point| edge(point)..edge(point + 1))
}

/// 前後の無音を除いた、左右の列。
fn sounding<'a>(left: &'a [f32], right: Option<&'a [f32]>, frames: usize) -> peaks::Sides<'a> {
    let inner = |padded: &'a [f32]| {
        let inside = PAD_FRAMES..PAD_FRAMES + frames;
        padded.get(inside).unwrap_or_default()
    };
    (inner(left), right.map(inner))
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

    /// 打音の頭のフレーム (増える順)。どこを頭とみなすかは [`onsets`]。
    ///
    /// 仕上げるとき ([`Loader::finish`]) に 1 度だけ探す。音と一緒に届くので、「音はあるが、頭はまだ」ということがない。隣とは
    /// 50 ms 以上離れるので、どんな音でも、大きさは音の 1/100 に届かない ([`Pcm::bytes`] には数えない)。
    #[must_use]
    pub fn onsets(&self) -> &[u32] {
        &self.onsets
    }

    /// 範囲 `span` (フレーム。音の外は捨てる) の、テンポと 1 拍め ([`BeatFinder`])。1 拍めは、範囲の頭から数える。
    ///
    /// 尋ねるたびに、範囲を読み直す。音声スレッドでも、錠の中でも呼ばない。
    ///
    /// # Errors
    ///
    /// はっきりしないとき。わけは [`NoBeat`]。
    pub fn beat(&self, span: &Range<usize>) -> Result<Beat, NoBeat> {
        let channels = if self.is_stereo() { 2 } else { 1 };
        let mut finder = BeatFinder::new(channels, self.rate).ok_or(NoBeat::TooShort)?;
        let end = span.end.min(self.frames);
        let mut block = Vec::with_capacity(BATCH);
        let mut from = span.start;
        while from < end {
            let to = end.min(from + BATCH / 2);
            block.clear();
            for frame in from..to {
                let [left, right] = self.frame(frame).map(f64::from);
                block.push(left);
                if channels == 2 {
                    block.push(right);
                }
            }
            finder.push(&block);
            from = to;
        }
        finder.finish()
    }

    /// 波形の絵: 長さを等分した区間 (多くても [`OUTLINE_POINTS`] 個) ごとの、最小と最大 (左右を合わせて)。
    ///
    /// 値は、フルスケール (1.0) を [`OUTLINE_UNIT`] とする整数で、外側へ丸めてある (0 でない音は、0 に見えない)。
    /// 読み込みながら 1 度だけ作ったもの ([`Outliner`]) で、尋ねるたびに音を読み直さない。
    #[must_use]
    pub fn outline(&self) -> &[[i16; 2]] {
        &self.outline
    }

    /// 範囲 `span` (フレーム。音の外は捨てる) を、多くても `points` 個に等分した絵。1 点は、1 フレームより短くしない。
    ///
    /// 全体を [`OUTLINE_POINTS`] 個にしたものは、[`Pcm::outline`] と同じ。手間は、点の数だけで決まる ([`peaks`])。
    #[must_use]
    pub fn outline_of(&self, span: &Range<usize>, points: usize) -> Vec<[i16; 2]> {
        let sides = sounding(&self.left, self.right.as_deref(), self.frames);
        even_parts(span, self.frames, points)
            .map(|part| self.peaks.over(sides, &part))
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
        // 音の列と、絵の表の 2 段に 1 つずつ。
        let bytes = (left.len() + right.len()) * 4 + 2 * 4;
        assert_eq!(pcm.bytes(), bytes as u64);
        assert_eq!(pcm.outline(), [[-250, 250], [0, 500], [0, 0]]);
    }

    /// 長い音でも点は増えず、どのサンプルも、どれか 1 つの点に入る。
    #[test]
    fn an_outline_is_bounded_and_misses_no_sample() {
        let frames = OUTLINE_POINTS * 3 + 7;
        for at in [0, 1, 2, 3, 1_500, frames - 1] {
            let mut loader = Loader::new(frames as u64, 1, rate()).expect("memory");
            let mut samples = vec![0.0; frames];
            samples[at] = -0.000_01;
            loader.push(&samples);
            let pcm = loader.finish().expect("complete");
            assert_eq!(pcm.outline().len(), OUTLINE_POINTS);
            let hit: Vec<_> = pcm.outline().iter().filter(|it| **it != [0, 0]).collect();
            assert_eq!(hit, [&[-1, 0]], "{at}");
        }
    }

    #[test]
    fn an_outline_shows_what_is_over_full_scale() {
        let mut loader = Loader::new(2, 1, rate()).expect("memory");
        loader.push(&[2.5, -1e30]);
        let pcm = loader.finish().expect("complete");
        assert_eq!(pcm.outline(), [[2_500, 2_500], [i16::MIN, i16::MIN]]);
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
