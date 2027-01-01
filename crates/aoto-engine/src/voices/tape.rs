//! 発音が読む音: まるごと置いてあるものか、少しずつ読むもの。
//!
//! 読み方 (補間、つなぎめ、フェード) は、どちらも同じ 1 つのコード ([`super::sampler`])。違うのは、続いた何フレームかを、どこから取ってくるかだけ
//! ([`Tape`])。だから、塊が揃っていれば、まるごとの音と 1 ビットも違わない。
//!
//! 補間が 1 度に取る、続いた範囲は、`2 × PAD_FRAMES` フレームまで。その**真ん中のフレームの入った塊**には、前後の [`PAD_FRAMES`] フレームも
//! 入っているので、範囲がまるごと入っている。読む位置のフレームの入った塊も、同じ。

use std::cell::Cell;

use aoto_core::SampleRate;
use aoto_pcm::{Piece, Sample, SoundKey, Streamed, PAD_FRAMES, PIECE_FRAMES};

use crate::larder::{Larder, Place};

/// 発音が鳴らす音。
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Sound {
    Whole(Sample),
    /// 塊を借りて鳴らす。ワープのないオーディオクリップだけ。
    Pieces(Streamed),
}

impl Sound {
    /// 同じ音か。まるごと置くか、少しずつ読むかは、見ない。
    pub(super) fn is_same(&self, other: &Self) -> bool {
        self.key().is_same_sound(other.key())
    }

    fn key(&self) -> &SoundKey {
        match self {
            Self::Whole(own) => own.key(),
            Self::Pieces(own) => own.key(),
        }
    }

    pub(super) fn frames(&self) -> usize {
        match self {
            Self::Whole(own) => own.frames(),
            Self::Pieces(own) => own.frames(),
        }
    }

    pub(super) fn rate(&self) -> SampleRate {
        match self {
            Self::Whole(own) => own.rate(),
            Self::Pieces(own) => own.rate(),
        }
    }

    pub(super) fn onsets(&self) -> &[u32] {
        match self {
            Self::Whole(own) => own.onsets(),
            Self::Pieces(own) => own.onsets(),
        }
    }

    /// まるごと置いてある音の、左右の列。少しずつ読む音なら、空。
    pub(super) fn whole(&self) -> Whole<'_> {
        match self {
            Self::Whole(own) => {
                let (left, right) = own.padded();
                Whole { left, right }
            }
            Self::Pieces(_) => Whole {
                left: &[],
                right: None,
            },
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Side {
    Left,
    Right,
}

/// 続いた範囲を取ってくるところ。
pub(super) trait Tape {
    fn is_stereo(&self) -> bool;

    /// ファイルの `first` フレームめ (音の外なら負も) からの `count` フレーム (`2 × PAD_FRAMES` まで)。前後の無音も越えるか、
    /// 塊がなければ `None`。
    fn run(&self, side: Side, first: i64, count: usize) -> Option<&[f32]>;
}

/// 前後に無音のついた、まるごとの列。
#[derive(Debug, Clone, Copy)]
pub(super) struct Whole<'a> {
    pub(super) left: &'a [f32],
    pub(super) right: Option<&'a [f32]>,
}

const PAD: i64 = PAD_FRAMES.cast_signed() as i64;
const PIECE: i64 = PIECE_FRAMES.cast_signed() as i64;

impl Tape for Whole<'_> {
    #[inline]
    fn is_stereo(&self) -> bool {
        self.right.is_some()
    }

    #[inline]
    fn run(&self, side: Side, first: i64, count: usize) -> Option<&[f32]> {
        let column = match side {
            Side::Left => self.left,
            Side::Right => self.right?,
        };
        let first = usize::try_from(first + PAD).ok()?;
        column.get(first..first + count)
    }
}

/// `frame` から、次の塊の頭までの長さ (位置の単位。フレームの端数は見ない)。
pub(super) const fn to_next(frame: i64) -> u64 {
    (PIECE - frame.rem_euclid(PIECE)).unsigned_abs() << 32
}

/// ファイルの `frame` フレームめの入った塊の番号。
pub(super) fn place_of(frame: i64) -> Option<usize> {
    usize::try_from(frame / PIECE).ok()
}

/// 塊を引いた答え: 何番めかと、あればその塊。
type Found<'a> = (i64, Option<&'a Piece>);

/// 借りている塊。1 ブロックのあいだだけ使う: そのあいだ、あるものは増えも減りもしない。
#[derive(Debug)]
pub(super) struct Pieces<'a> {
    larder: Option<&'a Larder>,
    sound: &'a Streamed,
    /// 最後に引いた塊。読むところは、たいてい 1 つ、重ねて折り返すところで 2 つなので、偶数番めと奇数番めを 1 つずつ。
    near: [Cell<Option<Found<'a>>>; 2],
}

impl<'a> Pieces<'a> {
    pub(super) const fn new(larder: Option<&'a Larder>, sound: &'a Streamed) -> Self {
        Self {
            larder,
            sound,
            near: [Cell::new(None), Cell::new(None)],
        }
    }

    /// ファイルの `frame` フレームめの入った塊。音の外なら、いちばん近い端のもの。
    fn at(&self, frame: i64) -> Found<'a> {
        let last = self.sound.frames().cast_signed() as i64 - 1;
        let index = frame.clamp(0, last) / PIECE;
        let [even, odd] = &self.near;
        let near = if index % 2 == 0 { even } else { odd };
        if let Some(found) = near.get().filter(|(own, _)| *own == index) {
            return found;
        }
        let piece = usize::try_from(index).ok().and_then(|piece| {
            self.larder?.get(&Place {
                sound: *self.sound.key(),
                piece,
            })
        });
        near.set(Some((index, piece)));
        (index, piece)
    }

    /// `frame` の入った塊が、あと `due` フレームで要る。
    pub(super) fn want(&self, frame: i64, due: u64) {
        if let Some((larder, piece)) = self.larder.zip(place_of(frame)) {
            let sound = *self.sound.key();
            larder.want(Place { sound, piece }, due);
        }
    }

    /// 塊がなくて `frames` フレーム鳴らせなかったと、数えておく。
    pub(super) fn miss(&self, frames: u64) {
        if let Some(larder) = self.larder.filter(|_| frames > 0) {
            larder.miss(*self.sound.key(), frames);
        }
    }

    /// いまのブロックの番号。借りる口がなければ 0。
    pub(super) fn block(&self) -> u64 {
        self.larder.map_or(0, Larder::block)
    }

    pub(super) fn has(&self, frame: i64) -> bool {
        self.at(frame).1.is_some()
    }
}

impl<'a> Tape for Pieces<'a> {
    fn is_stereo(&self) -> bool {
        self.sound.is_stereo()
    }

    fn run(&self, side: Side, first: i64, count: usize) -> Option<&[f32]> {
        let within = |(index, piece): Found<'a>| {
            let (left, right) = piece?.padded();
            let column = match side {
                Side::Left => left,
                Side::Right => right?,
            };
            let first = usize::try_from(first - index * PIECE + PAD).ok()?;
            column.get(first..first + count)
        };
        // 補間の窓 (偶数) の真ん中は、読む位置のフレーム。
        let middle = first + (count.saturating_sub(1) / 2).cast_signed() as i64;
        // 区間の端で窓が切れていると、真ん中が、読む位置とは別の塊に入ることがある。その塊がなくても、読む位置の塊
        // ([`super::sampler::Scout`] が確かめたもの) に、同じ値がある。
        within(self.at(middle))
            .or_else(|| within(self.at(middle - PAD)))
            .or_else(|| within(self.at(middle + PAD)))
    }
}
