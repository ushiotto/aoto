//! まだ取り込んでいない音の、推定したテンポと 1 拍め ([`aoto_pcm::BeatFinder`])。
//!
//! 絵とは別に頼む: 一緒に作ると、絵が半分以上遅くなる。控えの決まりは [`super::kept`]。

use std::path::PathBuf;

use aoto_core::SampleRate;
use aoto_pcm::{Beat, BeatFinder, NoBeat};

use super::kept::Shelf;
use super::outlines::listen;
use super::Token;
use crate::assets::{Original, Task};
use crate::own::{Own, OwnError};
use crate::Files;

/// テンポの控え。推定のしかたを変えたら、頭の版を上げる (忘れれば `versions.rs` が落ちる)。
pub(super) const TEMPOS: Shelf = Shelf {
    name: "tempos",
    head: b"aoto-sound-tempos 1\n",
    ours: |head| head.starts_with(b"aoto-sound-tempos "),
    unit: LENGTH,
    most: 1,
};

/// 控え 1 つの中身: 種類、2 つの数、1 拍めのフレーム。
const LENGTH: usize = 1 + 3 * 8;
/// 1 拍めが分からない。
const NOWHERE: u64 = u64::MAX;

/// 音 1 つの、推定したテンポ。
#[derive(Debug, Clone, PartialEq)]
pub struct Tempo {
    /// チャンネル数、サンプリングレート、長さ (フレーム)。
    pub shape: (u16, u32, u64),
    /// 推定。分からなければ、そのわけ。
    pub beat: Result<Beat, NoBeat>,
    /// 控えられなかったなら、その理由。次に聞くときも、音を終わりまで読む。
    pub not_kept: Option<String>,
}

/// `sound` のテンポ。控えがあれば、それ。なければ推定して控える。
///
/// # Errors
///
/// 音を読めないとき、読んでいるあいだに変わったとき、やめると言われたとき。
pub(super) fn tempo<F: Files>(
    task: &Task<'_, F>,
    sound: &Original,
    seen: &Token,
    index: &Own,
    folders: &[PathBuf],
) -> Result<Tempo, OwnError> {
    let shape = sound.shape();
    let (channels, sample_rate, _) = shape;
    let kept = TEMPOS.find(task, index, seen);
    if let Some(beat) = kept.and_then(|kept| decode(&kept)) {
        return Ok(Tempo {
            shape,
            beat,
            not_kept: None,
        });
    }
    let rate = SampleRate::new(sample_rate).ok();
    let mut finder = rate.and_then(|rate| BeatFinder::new(channels, rate));
    listen(task, sound, seen, |samples| {
        if let Some(finder) = &mut finder {
            finder.push(samples);
        }
    })?;
    // 取り込める音なら、チャンネル数もレートも、推定できる範囲にある。
    let beat = finder.map_or(Err(NoBeat::NoPulse), BeatFinder::finish);
    let not_kept = TEMPOS.keep(task, index, folders, seen, encode(&beat))?;
    Ok(Tempo {
        shape,
        beat,
        not_kept,
    })
}

pub(super) fn encode(beat: &Result<Beat, NoBeat>) -> Vec<u8> {
    let (kind, one, other, first) = match *beat {
        Ok(Beat { bpm, first, steady }) => (u8::from(!steady), bpm, 0.0, first.unwrap_or(NOWHERE)),
        Err(NoBeat::TooShort) => (2, 0.0, 0.0, 0),
        Err(NoBeat::NoPulse) => (3, 0.0, 0.0, 0),
        Err(NoBeat::Soft) => (4, 0.0, 0.0, 0),
        Err(NoBeat::Torn { one, other }) => (5, one, other, 0),
        Err(NoBeat::Wandering) => (6, 0.0, 0.0, 0),
    };
    let mut bytes = vec![kind];
    bytes.extend(one.to_le_bytes());
    bytes.extend(other.to_le_bytes());
    bytes.extend(first.to_le_bytes());
    bytes
}

/// 読めなければ `None`: ないのと同じ。
fn decode(bytes: &[u8]) -> Option<Result<Beat, NoBeat>> {
    let (kind, rest) = bytes.split_first()?;
    let ([one, other, first], []) = rest.as_chunks::<8>() else {
        return None;
    };
    let (one, other) = (f64::from_le_bytes(*one), f64::from_le_bytes(*other));
    let first = u64::from_le_bytes(*first);
    Some(match kind {
        0 | 1 => Ok(Beat {
            bpm: one,
            first: (first != NOWHERE).then_some(first),
            steady: *kind == 0,
        }),
        2 => Err(NoBeat::TooShort),
        3 => Err(NoBeat::NoPulse),
        4 => Err(NoBeat::Soft),
        5 => Err(NoBeat::Torn { one, other }),
        6 => Err(NoBeat::Wandering),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// どの答えも、控えから同じものが出る。
    #[test]
    fn every_answer_comes_back_from_the_cache() {
        let beat = |bpm, first, steady| Ok(Beat { bpm, first, steady });
        for answer in [
            beat(174.03, Some(0), true),
            beat(174.03, Some(6_336), false),
            beat(60.0, None, true),
            beat(219.999, None, false),
            Err(NoBeat::TooShort),
            Err(NoBeat::NoPulse),
            Err(NoBeat::Soft),
            Err(NoBeat::Torn {
                one: 120.0,
                other: 160.5,
            }),
            Err(NoBeat::Wandering),
        ] {
            let bytes = encode(&answer);
            assert_eq!(bytes.len(), LENGTH);
            assert_eq!(decode(&bytes), Some(answer));
        }
        assert_eq!(decode(&[7; LENGTH]), None);
        assert_eq!(decode(&[0; LENGTH - 1]), None);
        assert_eq!(decode(&[]), None);
    }
}
