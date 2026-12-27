//! 音のどの範囲でも、長さによらない手間で、波形の絵にするための表。
//!
//! [`BLOCK`] フレームごとと、それを [`BLOCK`] 個まとめたものごとの、最小と最大を持つ。絵の 1 点は、端の半端なところだけを音そのものから
//! 読み、あいだは表から読む。どちらも外側へ丸めてから比べるので、音をじかに読んだ絵と、1 点も違わない。

use std::ops::Range;

use crate::outline::rounded;

/// 表の 1 つぶんのフレーム数。
const BLOCK: usize = 64;
/// 1 度に比べるサンプルの数。
const LANES: usize = 8;

/// 何も読んでいない点。
const NOTHING: [i16; 2] = [i16::MAX, i16::MIN];

fn wider([low, high]: [i16; 2], [other_low, other_high]: [i16; 2]) -> [i16; 2] {
    [low.min(other_low), high.max(other_high)]
}

/// 音の `samples` の、最小と最大。`f32::min` は数でない値も見るので遅い: ここには来ないので、比べるだけにする。
fn heard(samples: &[f32]) -> [i16; 2] {
    let lesser = |a: f32, b: f32| if b < a { b } else { a };
    let greater = |a: f32, b: f32| if b > a { b } else { a };
    let (chunks, rest) = samples.as_chunks::<LANES>();
    let (mut lows, mut highs) = ([f32::INFINITY; LANES], [f32::NEG_INFINITY; LANES]);
    for chunk in chunks {
        for ((low, high), sample) in lows.iter_mut().zip(&mut highs).zip(chunk) {
            (*low, *high) = (lesser(*low, *sample), greater(*high, *sample));
        }
    }
    let low = lows.iter().chain(rest).copied().reduce(lesser);
    let high = highs.iter().chain(rest).copied().reduce(greater);
    match low.zip(high) {
        Some((low, high)) if low <= high => rounded([low, high]),
        _ => NOTHING,
    }
}

/// 表の `blocks` をまとめたもの。
fn widest(blocks: &[[i16; 2]]) -> [i16; 2] {
    let (chunks, rest) = blocks.as_chunks::<LANES>();
    let mut lanes = [NOTHING; LANES];
    for chunk in chunks {
        for (lane, block) in lanes.iter_mut().zip(chunk) {
            *lane = wider(*lane, *block);
        }
    }
    let rest = rest.iter().copied().fold(NOTHING, wider);
    lanes.into_iter().fold(rest, wider)
}

/// `range` を、`BLOCK` ごとに区切れる真ん中 (区切りの番号) と、その前後の半端に分ける。真ん中が無ければ、すべて前に入る。
fn split(range: &Range<usize>) -> (Range<usize>, Range<usize>, Range<usize>) {
    let (first, last) = (range.start.div_ceil(BLOCK), range.end / BLOCK);
    if first >= last {
        return (range.clone(), 0..0, range.end..range.end);
    }
    (
        range.start..first * BLOCK,
        first..last,
        last * BLOCK..range.end,
    )
}

/// 音 1 つの表。左右を合わせてある (絵も、合わせて 1 つなので)。
#[derive(Debug)]
pub(crate) struct Peaks {
    fine: Vec<[i16; 2]>,
    coarse: Vec<[i16; 2]>,
}

/// 前後の無音を除いた、左 (モノラルなら、それだけ) と右の列。
pub(crate) type Sides<'a> = (&'a [f32], Option<&'a [f32]>);

/// 左右の `range` の、最小と最大。
fn both((left, right): Sides<'_>, range: &Range<usize>) -> [i16; 2] {
    let side = |samples: &[f32]| heard(samples.get(range.clone()).unwrap_or_default());
    let left = side(left);
    right.map_or(left, |right| wider(left, side(right)))
}

impl Peaks {
    /// `frames` フレームの音の表の大きさ (バイト)。
    pub(crate) const fn bytes(frames: u64) -> u64 {
        let fine = frames.div_ceil(BLOCK as u64);
        (fine + fine.div_ceil(BLOCK as u64)) * size_of::<[i16; 2]>() as u64
    }

    /// `frames` フレームの音の表の場所を確保する。確保できなければ `None`。
    pub(crate) fn reserve(frames: usize) -> Option<Self> {
        let empty = |length| {
            let mut table = Vec::new();
            table.try_reserve_exact(length).ok()?;
            Some(table)
        };
        let fine = frames.div_ceil(BLOCK);
        Some(Self {
            fine: empty(fine)?,
            coarse: empty(fine.div_ceil(BLOCK))?,
        })
    }

    /// `sides` の表を、確保しておいた場所に作る。
    pub(crate) fn fill(&mut self, sides: Sides<'_>) {
        let frames = sides.0.len();
        let starts = (0..frames).step_by(BLOCK);
        let blocks = starts.map(|start| both(sides, &(start..frames.min(start + BLOCK))));
        self.fine.extend(blocks);
        self.coarse.extend(self.fine.chunks(BLOCK).map(widest));
    }

    /// `sides` (表を作ったもの) の `range` の、最小と最大。
    pub(crate) fn over(&self, sides: Sides<'_>, range: &Range<usize>) -> [i16; 2] {
        let fine = |range: Range<usize>| widest(self.fine.get(range).unwrap_or_default());
        let (before, blocks, after) = split(range);
        let (left, whole, right) = split(&blocks);
        let coarse = widest(self.coarse.get(whole).unwrap_or_default());
        [both(sides, &after), fine(left), coarse, fine(right)]
            .into_iter()
            .fold(both(sides, &before), wider)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Loader, Pcm, OUTLINE_POINTS};
    use aoto_core::SampleRate;
    use proptest::prelude::*;

    /// でたらめな音。大きさは場所ごとに違い、フルスケールも超える。
    fn sound(frames: usize, channels: u16, seed: u32) -> Pcm {
        let rate = SampleRate::new(48_000).expect("rate");
        let mut noise = seed | 1;
        let samples: Vec<f64> = (0..frames * usize::from(channels))
            .map(|at| {
                noise = noise.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                let loud = (at % 5_000) as f64 / 4_000.0;
                (f64::from(noise >> 16) / 32_768.0 - 1.0) * loud
            })
            .collect();
        let mut loader = Loader::new(frames as u64, channels, rate).expect("room");
        loader.push(&samples);
        loader.finish().expect("complete")
    }

    /// 表を使わずに、1 フレームずつ読んだ絵。
    fn plainly(pcm: &Pcm, span: &Range<usize>, points: usize) -> Vec<[i16; 2]> {
        let length = span.end - span.start;
        let points = points.min(length);
        (0..points)
            .map(|point| {
                let edge = |point: usize| span.start + length * point / points;
                let values = (edge(point)..edge(point + 1)).flat_map(|at| pcm.frame(at));
                let ends = values.fold([f32::INFINITY, f32::NEG_INFINITY], |[low, high], it| {
                    [low.min(it), high.max(it)]
                });
                rounded(ends)
            })
            .collect()
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(200))]
        #[test]
        fn the_picture_of_any_range_is_the_one_read_frame_by_frame(
            frames in 1_usize..40_000,
            channels in 1_u16..=2,
            seed: u32,
            (a, b) in (0_usize..40_000, 0_usize..40_000),
            points in prop_oneof![1_usize..6, 1_usize..3_000],
        ) {
            let pcm = sound(frames, channels, seed);
            let (a, b) = (a % frames, b % frames);
            let span = a.min(b)..a.max(b) + 1;
            prop_assert_eq!(pcm.outline_of(&span, points), plainly(&pcm, &span, points));
        }
    }

    #[test]
    fn the_whole_sound_is_pictured_as_when_it_was_loaded() {
        for frames in [1, 63, 64, 1_024, 4_095, 4_096, 300_001] {
            for channels in [1, 2] {
                let pcm = sound(frames, channels, 7);
                assert_eq!(pcm.outline_of(&(0..frames), OUTLINE_POINTS), pcm.outline());
            }
        }
    }

    #[test]
    fn a_range_outside_the_sound_has_no_points_and_one_over_its_end_is_cut() {
        let pcm = sound(1_000, 1, 3);
        for (span, points) in [(1_000..2_000, 10), (5..5, 10), (0..1_000, 0)] {
            assert_eq!(pcm.outline_of(&span, points).len(), 0);
        }
        assert_eq!(
            pcm.outline_of(&(900..5_000), 10),
            pcm.outline_of(&(900..1_000), 10)
        );
        assert_eq!(pcm.outline_of(&(10..20), 100).len(), 10);
    }
}
