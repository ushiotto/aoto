//! 長い音の塊 ([`Piece`]) と、音を持たずに頭から 1 度だけ聞いた記録 ([`Survey`])。
//!
//! メモリにまるごと置けない音を、少しずつ読んで鳴らすためのもの。音を [`PIECE_FRAMES`] フレームごとに分け、1 つの塊には、
//! **前後の [`PAD_FRAMES`] フレームずつも一緒に入れる**。補間が 1 度に読む範囲は、それより狭いので、塊の中の位置なら、
//! 読むのはいつも 1 つの塊だけで済む。音の外は、まるごと読んだ音 ([`crate::Pcm`]) と同じく無音。
//!
//! # 確かめたものだけが鳴る
//!
//! 塊は、ファイルの指紋を確かめたあとで、1 つずつ読み直す。あいだにファイルが書き換わっても、違う音を鳴らさないように、確かめる読み取りの
//! 中で、塊ごとのしるし ([`Seal`]) を取っておき、読み直した塊がそれと同じか ([`Survey::knows`]) を見る。しるしは、ファイルのバイトではなく、
//! 鳴らす値 (前後のぶんも含めて) のもの。計算するのは、ファイルを読む側。

use std::ops::Range;

use aoto_core::SampleRate;

use crate::onsets::most_hits;
use crate::outline::{rounded, OUTLINE_POINTS};
use crate::{in_batches, HitFinder, Outliner, PAD_FRAMES};

/// 塊 1 つのフレーム数 (前後のぶんを除く)。48 kHz で約 0.7 秒、ステレオで 256 KiB。
pub const PIECE_FRAMES: usize = 32_768;
/// [`Survey::outline_of`] の、いちばん細かい刻み (フレーム)。1 時間の音で 0.7 MB。
const GRAIN: usize = 1_024;

/// 塊の中身のしるし。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Seal(pub [u8; 32]);

/// 音の形: どう分けるかは、これだけで決まる。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Shape {
    frames: usize,
    stereo: bool,
}

impl Shape {
    /// 長さがなければ、チャンネルが 1 か 2 でなければ、`None`。
    fn of(frames: u64, channels: u16) -> Option<Self> {
        let frames = usize::try_from(frames).ok().filter(|frames| *frames > 0)?;
        // 前後の無音を足しても、あふれない。
        frames.checked_add(2 * PAD_FRAMES + PIECE_FRAMES)?;
        let stereo = match channels {
            1 => false,
            2 => true,
            _ => return None,
        };
        Some(Self { frames, stereo })
    }

    const fn pieces(self) -> usize {
        self.frames.div_ceil(PIECE_FRAMES)
    }

    /// 塊 `index` の、前後のぶんを除いたフレーム。
    fn inside(self, index: usize) -> Option<Range<usize>> {
        let start = index.checked_mul(PIECE_FRAMES)?;
        (start < self.frames).then(|| start..self.frames.min(start + PIECE_FRAMES))
    }
}

/// 長い音の塊 1 つ。作ったあと変わらない。
#[derive(Debug, PartialEq)]
pub struct Piece {
    index: usize,
    left: Vec<f32>,
    right: Option<Vec<f32>>,
}

impl Piece {
    fn reserve(index: usize, frames: usize, stereo: bool) -> Option<Self> {
        let column = || {
            let mut column = Vec::new();
            column.try_reserve_exact(frames + 2 * PAD_FRAMES).ok()?;
            Some(column)
        };
        Some(Self {
            index,
            left: column()?,
            right: if stereo { Some(column()?) } else { None },
        })
    }

    /// 何番めの塊か (0 から)。頭は、音の `index × PIECE_FRAMES` フレームめ。
    #[must_use]
    pub const fn index(&self) -> usize {
        self.index
    }

    /// 左 (モノラルなら、それだけ) と右の列。塊の `n` フレームめは、添字 `PAD_FRAMES + n` ([`crate::Pcm::padded`] と同じ)。
    #[must_use]
    pub fn padded(&self) -> (&[f32], Option<&[f32]>) {
        (&self.left, self.right.as_deref())
    }

    /// きれいにしてある、チャンネル交互の `samples` を足す。
    fn extend(&mut self, samples: &[f32]) {
        match &mut self.right {
            None => self.left.extend(samples),
            Some(right) => {
                let frames = samples.as_chunks::<2>().0;
                self.left.extend(frames.iter().map(|[l, _]| l));
                right.extend(frames.iter().map(|[_, r]| r));
            }
        }
    }

    fn columns(&mut self) -> impl Iterator<Item = &mut Vec<f32>> {
        std::iter::once(&mut self.left).chain(&mut self.right)
    }

    /// 無音を `frames` フレーム足す。
    fn rest(&mut self, frames: usize) {
        for column in self.columns() {
            column.resize(column.len() + frames, 0.0);
        }
    }
}

/// 塊 1 つぶんの音を受け取って、[`Piece`] にする。[`Survey::piece`] が作る。
#[derive(Debug)]
pub struct PieceLoader {
    piece: Piece,
    /// 受け取るフレーム。
    wanted: Range<usize>,
    /// 終わりに足す無音。
    after: usize,
}

impl PieceLoader {
    /// 受け取る、音のフレーム。前後のぶんも入る。
    #[must_use]
    pub fn frames(&self) -> Range<u64> {
        self.wanted.start as u64..self.wanted.end as u64
    }

    /// [`PieceLoader::frames`] の、チャンネル交互の続きを足す。1 フレームの途中では切らない。多すぎるぶんは捨てる。
    pub fn push(&mut self, samples: &[f64]) {
        let step = if self.piece.right.is_some() { 2 } else { 1 };
        let left = self.wanted.len().min(samples.len() / step);
        self.wanted.start += left;
        let samples = samples.get(..left * step).unwrap_or_default();
        in_batches(samples, &mut 0, |samples| self.piece.extend(samples));
    }

    /// 仕上げる。足りなければ `None`。中身が確かめたものかは、まだ分からない ([`Survey::knows`])。
    #[must_use]
    pub fn finish(mut self) -> Option<Piece> {
        if !self.wanted.is_empty() {
            return None;
        }
        self.piece.rest(self.after);
        Some(self.piece)
    }
}

/// 長い音を頭から 1 度だけ聞いた記録。音そのものは持たない。
#[derive(Debug, PartialEq)]
pub struct Survey {
    shape: Shape,
    rate: SampleRate,
    broken: u64,
    outline: Vec<[i16; 2]>,
    /// [`GRAIN`] フレームごとの、最小と最大。
    grains: Vec<[i16; 2]>,
    onsets: Vec<u32>,
    seals: Vec<Seal>,
}

impl Survey {
    /// 長さ `frames`、レート `rate` の音の記録の大きさ (バイト) の上限。
    #[must_use]
    pub fn bytes_of(frames: u64, rate: u32) -> u64 {
        let grains = frames.div_ceil(GRAIN as u64) + OUTLINE_POINTS as u64;
        grains * size_of::<[i16; 2]>() as u64
            + frames.div_ceil(PIECE_FRAMES as u64) * size_of::<Seal>() as u64
            + most_hits(frames, rate) * size_of::<u32>() as u64
    }

    /// 持っている値の大きさ (バイト)。
    #[must_use]
    pub fn bytes(&self) -> u64 {
        let bytes = size_of_val(self.outline())
            + size_of_val(self.grains.as_slice())
            + size_of_val(self.onsets())
            + size_of_val(self.seals.as_slice());
        bytes as u64
    }

    /// 長さ (フレーム)。1 以上。
    #[must_use]
    pub const fn frames(&self) -> usize {
        self.shape.frames
    }

    /// もとのファイルのサンプルレート。
    #[must_use]
    pub const fn rate(&self) -> SampleRate {
        self.rate
    }

    #[must_use]
    pub const fn is_stereo(&self) -> bool {
        self.shape.stereo
    }

    /// 0 に置き換えた、数でない値の数。
    #[must_use]
    pub const fn broken_samples(&self) -> u64 {
        self.broken
    }

    /// 塊の数。
    #[must_use]
    pub const fn pieces(&self) -> usize {
        self.seals.len()
    }

    /// 打音の頭。[`crate::Pcm::onsets`] と同じ。
    #[must_use]
    pub fn onsets(&self) -> &[u32] {
        &self.onsets
    }

    /// 全体の波形の絵。[`crate::Pcm::outline`] と同じ。
    #[must_use]
    pub fn outline(&self) -> &[[i16; 2]] {
        &self.outline
    }

    /// 範囲 `span` の絵。分け方は [`crate::Pcm::outline_of`] と同じで、点は [`GRAIN`] フレームの刻みへ、外側に広げて見る:
    /// まるごと読んだ音の絵より狭くなることはない。
    #[must_use]
    pub fn outline_of(&self, span: &Range<usize>, points: usize) -> Vec<[i16; 2]> {
        let parts = crate::even_parts(span, self.shape.frames, points);
        let wide = |part: Range<usize>| {
            let grains = part.start / GRAIN..part.end.div_ceil(GRAIN);
            let grains = self.grains.get(grains).unwrap_or_default();
            let low = grains.iter().map(|[low, _]| *low).min();
            let high = grains.iter().map(|[_, high]| *high).max();
            [low.unwrap_or(0), high.unwrap_or(0)]
        };
        parts.map(wide).collect()
    }

    /// 塊 `index` を受け取る用意をする。その番号の塊がないか、メモリを確保できなければ `None`。
    #[must_use]
    pub fn piece(&self, index: usize) -> Option<PieceLoader> {
        let inside = self.shape.inside(index)?;
        let mut piece = Piece::reserve(index, inside.len(), self.shape.stereo)?;
        let end = inside.end + PAD_FRAMES;
        let wanted = inside.start.saturating_sub(PAD_FRAMES)..end.min(self.shape.frames);
        piece.rest(PAD_FRAMES.saturating_sub(inside.start));
        Some(PieceLoader {
            piece,
            after: end - wanted.end,
            wanted,
        })
    }

    /// しるしが `seal` の `piece` が、聞いたときのものと同じか。
    #[must_use]
    pub fn knows(&self, piece: &Piece, seal: Seal) -> bool {
        self.seals.get(piece.index) == Some(&seal)
    }
}

/// 音を頭から受け取って [`Survey`] を作る。持つのは、塊 1 つぶんまで。
#[derive(Debug)]
pub struct Surveyor {
    shape: Shape,
    rate: SampleRate,
    /// いま集めている塊。
    piece: Piece,
    taken: usize,
    broken: u64,
    outliner: Outliner,
    hits: HitFinder,
    grains: Vec<[i16; 2]>,
    /// いま見ている刻みの、最小と最大。
    grain: [f32; 2],
    seals: Vec<Seal>,
}

/// まだ何も見ていない刻み。
const NOTHING: [f32; 2] = [f32::INFINITY, f32::NEG_INFINITY];

impl Surveyor {
    /// `frames` フレーム、`channels` チャンネル (1 か 2) の音のもの。長さがないか、メモリを確保できなければ `None`。
    #[must_use]
    pub fn new(frames: u64, channels: u16, rate: SampleRate) -> Option<Self> {
        let shape = Shape::of(frames, channels)?;
        let mut piece = Piece::reserve(0, PIECE_FRAMES, shape.stereo)?;
        piece.rest(PAD_FRAMES);
        let (mut grains, mut seals) = (Vec::new(), Vec::new());
        (grains.try_reserve_exact(shape.frames.div_ceil(GRAIN))).ok()?;
        seals.try_reserve_exact(shape.pieces()).ok()?;
        Some(Self {
            shape,
            rate,
            piece,
            taken: 0,
            broken: 0,
            outliner: Outliner::new(frames, channels)?,
            hits: HitFinder::new(channels, rate)?,
            grains,
            grain: NOTHING,
            seals,
        })
    }

    /// チャンネル交互の、次の `samples` を聞く。1 フレームの途中では切らない。決めた長さを超えるぶんは、捨てる。
    /// 塊が 1 つ揃うたびに、`seal` にしるしを作ってもらう。
    pub fn push(&mut self, samples: &[f64], mut seal: impl FnMut(&Piece) -> Seal) {
        let step = if self.shape.stereo { 2 } else { 1 };
        let left = (self.shape.frames - self.taken).min(samples.len() / step);
        let samples = samples.get(..left * step).unwrap_or_default();
        let mut broken = 0;
        in_batches(samples, &mut broken, |samples| {
            self.outliner.push_clean(samples);
            self.hits.push_clean(samples);
            self.measure(samples, step);
            let mut rest = samples;
            while !rest.is_empty() {
                let room = PIECE_FRAMES + 2 * PAD_FRAMES - self.piece.left.len();
                let (now, later) = rest.split_at(rest.len().min(room * step));
                self.piece.extend(now);
                self.turn(&mut seal);
                rest = later;
            }
        });
        self.broken += broken;
    }

    /// 刻みごとの、最小と最大を取る。
    fn measure(&mut self, samples: &[f32], step: usize) {
        for frame in samples.chunks(step) {
            for sample in frame {
                let [low, high] = self.grain;
                self.grain = [low.min(*sample), high.max(*sample)];
            }
            self.taken += 1;
            if self.taken.is_multiple_of(GRAIN) || self.taken == self.shape.frames {
                self.grains.push(rounded(self.grain));
                self.grain = NOTHING;
            }
        }
    }

    /// 塊が揃っていれば、しるしを取って、次の塊へ移る。次の塊の頭は、この塊の終わりと重なる。
    fn turn(&mut self, seal: &mut impl FnMut(&Piece) -> Seal) {
        if self.piece.left.len() == PIECE_FRAMES + 2 * PAD_FRAMES {
            self.seals.push(seal(&self.piece));
            self.piece.index += 1;
            for column in self.piece.columns() {
                column.drain(..PIECE_FRAMES);
            }
        }
    }

    /// 仕上げる。決めた長さに足りなければ `None`。
    #[must_use]
    pub fn finish(mut self, mut seal: impl FnMut(&Piece) -> Seal) -> Option<Survey> {
        let mut after = PAD_FRAMES;
        while after > 0 {
            let room = PIECE_FRAMES + 2 * PAD_FRAMES - self.piece.left.len();
            let now = after.min(room);
            self.piece.rest(now);
            self.turn(&mut seal);
            after -= now;
        }
        // 前の塊と重なるところしかなければ、もう塊はない。
        if self.piece.left.len() > 2 * PAD_FRAMES {
            self.seals.push(seal(&self.piece));
        }
        (self.taken == self.shape.frames).then_some(Survey {
            outline: self.outliner.finish()?,
            shape: self.shape,
            rate: self.rate,
            broken: self.broken,
            grains: self.grains,
            onsets: self.hits.finish(),
            seals: self.seals,
        })
    }
}

#[cfg(test)]
mod tests;
