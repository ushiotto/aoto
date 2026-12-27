//! まだ取り込んでいない音の波形の絵と、その控え。
//!
//! 絵の作り方は、プロジェクトの音と同じ ([`aoto_pcm::Outliner`])。違うのは、控えがあること: プロジェクトの音は、読み込んだものが
//! メモリにあるあいだ絵も一緒にあるが、利用者の音は読み込まないので、控えなければ、見るたびに終わりまで読む。
//!
//! # 控えの決まり
//!
//! - 置き場所は、索引と同じフォルダの 16 個のファイル (`outlines-<n>.index`)。決まりは [`Own`] と同じ。どのファイルに入るかは、
//!   しるしの 1 桁めで決まる。1 つ足すときに書き直すのは、そのファイルだけ。
//! - 見出しは、しるし ([`Token`])。音のファイルが変われば、しるしが変わるので、古い絵は出てこない。
//! - 1 つのファイルに [`KEPT`] 個まで。超えたら、**作ったのがいちばん古いもの**から捨てる (見ただけでは、順は変わらない)。
//! - 絵ごとに検査の値を付ける。壊れた絵は、ないのと同じ: 作り直して、置き換える。
//! - 控えられないことは、絵を見せない理由にならない。答えで言うだけ ([`Outline::not_kept`])。

use std::path::PathBuf;

use aoto_pcm::{Outliner, OUTLINE_POINTS};
use sha2::{Digest as _, Sha256};

use super::{SoundError, Token};
use crate::assets::{Original, Task};
use crate::own::{Check, Own, OwnError};
use crate::samples::each_block;
use crate::setting::read_bytes;
use crate::{AssetError, FileError, Files};

/// 1 つのファイルに控える絵の数の上限。
const KEPT: usize = 256;

const FORMAT: &[u8] = b"aoto-sound-outlines ";
/// 控えのファイルの頭。版が違えば、中身はないのと同じ。
const HEAD: &[u8] = b"aoto-sound-outlines 1\n";
/// しるしの長さ。
const KEY: usize = 32;
/// 絵 1 つの、点のほかの長さ: しるし、点の数、検査の値。
const AROUND: usize = KEY + 2 + CHECK;
const CHECK: usize = 8;
/// 控えのファイルの長さの上限。
const LIMIT: usize = HEAD.len() + KEPT * (AROUND + OUTLINE_POINTS * 4);

/// 音 1 つの、波形の絵。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Outline {
    /// チャンネル数、サンプリングレート、長さ (フレーム)。
    pub shape: (u16, u32, u64),
    /// 長さを等分した区間ごとの、最小と最大 ([`aoto_pcm::Pcm::outline`] と同じもの)。
    pub points: Vec<[i16; 2]>,
    /// 絵を控えられなかったなら、その理由。次に見るときも、音を終わりまで読む。
    pub not_kept: Option<String>,
}

/// `sound` の絵。控えがあれば、それ。なければ作って控える。
///
/// # Errors
///
/// 音を読めないとき、読んでいるあいだに変わったとき、やめると言われたとき。
pub(super) fn outline<F: Files>(
    task: &Task<'_, F>,
    sound: &Original,
    seen: &Token,
    index: &Own,
    folders: &[PathBuf],
) -> Result<Outline, OwnError> {
    let shape = sound.shape();
    let own = place(index, seen);
    let kept = read(task, &own).into_iter().find(|kept| kept.seen == *seen);
    if let Some(kept) = kept {
        return Ok(Outline {
            shape,
            points: kept.points,
            not_kept: None,
        });
    }
    let points = draw(task, sound)?;
    let not_kept = match keep(task, &own, folders, seen, &points) {
        Ok(()) | Err(OwnError::File(FileError::NotDurable { .. })) => None,
        Err(OwnError::Cancelled) => return Err(OwnError::Cancelled),
        Err(error) => Some(SoundError::from(error).to_string()),
    };
    Ok(Outline {
        shape,
        points,
        not_kept,
    })
}

/// 音を頭から 1 度だけ読んで、絵にする。持つのは、ひとかたまりと点だけ。
fn draw<F: Files>(task: &Task<'_, F>, sound: &Original) -> Result<Vec<[i16; 2]>, OwnError> {
    let path = sound.path();
    let progress = task.progress;
    progress.expect(sound.length());
    let part = progress.part(sound.length());
    let (channels, _, frames) = sound.shape();
    let broken = || AssetError::Broken {
        path: path.to_owned(),
    };
    let input = sound.reader(&task.files, &part)?;
    let drawn = aoto_audiofile::WavReader::forward(input).and_then(|wav| {
        let mut outliner = Outliner::new(frames, channels);
        each_block(wav, |samples| {
            if let Some(outliner) = &mut outliner {
                outliner.push(samples);
            }
        })?;
        Ok(outliner.and_then(Outliner::finish))
    });
    if progress.is_cancelled() {
        return Err(OwnError::Cancelled);
    }
    // 途中で変わったための失敗を、音のせいにしない。
    if !sound.is_untouched().map_err(FileError::io(path))? {
        let path = path.to_owned();
        return Err(FileError::from(AssetError::SoundChanged { path }).into());
    }
    match drawn {
        Ok(points) => Ok(points.ok_or_else(broken).map_err(FileError::from)?),
        Err(aoto_audiofile::Error::Io(error))
            if error.kind() != std::io::ErrorKind::UnexpectedEof =>
        {
            Err(FileError::io(path)(error).into())
        }
        Err(_) => Err(FileError::from(broken()).into()),
    }
}

/// 控えの絵 1 つ。
struct Kept {
    seen: Token,
    points: Vec<[i16; 2]>,
}

/// `seen` の絵を控えるファイル。
fn place(index: &Own, seen: &Token) -> Own {
    let first = seen.as_str().chars().next();
    let number = first.and_then(|it| it.to_digit(16)).unwrap_or(0);
    let name = format!("outlines-{number:x}.index");
    index.beside(&name, |head| head.starts_with(FORMAT), LIMIT as u64)
}

/// `points` を控える。
fn keep<F: Files>(
    task: &Task<'_, F>,
    own: &Own,
    folders: &[PathBuf],
    seen: &Token,
    points: &[[i16; 2]],
) -> Result<(), OwnError> {
    // 答えないボリュームにあるほかのフォルダのために、この音の絵を待たせない。
    let claim = own.claim(task, folders, Check::Likely)?;
    let one = Kept {
        seen: seen.clone(),
        points: points.to_vec(),
    };
    claim.replace(task, &encode(&added(read(task, own), one)))
}

/// `all` に `one` を、いちばん新しいものとして足す。多すぎれば、古いほうから捨てる。
fn added(mut all: Vec<Kept>, one: Kept) -> Vec<Kept> {
    all.retain(|kept| kept.seen != one.seen);
    all.push(one);
    let extra = all.len().saturating_sub(KEPT);
    all.drain(..extra);
    all
}

/// 控えにある絵。作った順。読めないファイルには、ない。
fn read<F: Files>(task: &Task<'_, F>, own: &Own) -> Vec<Kept> {
    let Ok(Some((file, _))) = own.find() else {
        return Vec::new();
    };
    let bytes = read_bytes(&task.files, file, LIMIT as u64);
    bytes.map_or_else(|_| Vec::new(), |bytes| decode(&bytes))
}

fn encode(all: &[Kept]) -> Vec<u8> {
    let mut bytes = HEAD.to_vec();
    for Kept { seen, points } in all {
        let mut one = seen.as_str().as_bytes().to_vec();
        one.extend(u16::try_from(points.len()).unwrap_or(0).to_le_bytes());
        for value in points.as_flattened() {
            one.extend(value.to_le_bytes());
        }
        bytes.extend(check(&one));
        bytes.extend(one);
    }
    bytes
}

/// 頭から順に読む。検査の値の合わない絵は飛ばし、長さの分からなくなったところで終わる。
fn decode(bytes: &[u8]) -> Vec<Kept> {
    let mut all = Vec::new();
    let Some(mut bytes) = bytes.strip_prefix(HEAD) else {
        return all;
    };
    while !bytes.is_empty() {
        let mut take = |length: usize| {
            let (taken, rest) = bytes.split_at_checked(length)?;
            bytes = rest;
            Some(taken)
        };
        let (Some(check), Some(seen), Some(&[low, high])) = (take(CHECK), take(KEY), take(2))
        else {
            break;
        };
        let count = usize::from(u16::from_le_bytes([low, high]));
        let Some(points) = take(count * 4) else {
            break;
        };
        let mut one = seen.to_vec();
        one.extend([low, high]);
        one.extend(points);
        let whole = check == self::check(&one) && (1..=OUTLINE_POINTS).contains(&count);
        if let (true, Ok(seen)) = (whole, std::str::from_utf8(seen)) {
            let points = points.as_chunks::<4>().0.iter();
            all.push(Kept {
                seen: seen.into(),
                points: points
                    .map(|[a, b, c, d]| {
                        [i16::from_le_bytes([*a, *b]), i16::from_le_bytes([*c, *d])]
                    })
                    .collect(),
            });
        }
    }
    all
}

/// 絵 1 つの検査の値。
fn check(one: &[u8]) -> [u8; CHECK] {
    let mut check = [0; CHECK];
    for (check, byte) in check.iter_mut().zip(Sha256::digest(one)) {
        *check = byte;
    }
    check
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all(count: usize) -> Vec<Kept> {
        (0..count)
            .map(|n| Kept {
                seen: format!("{n:032x}").as_str().into(),
                points: vec![[i16::MIN, i16::MAX]; OUTLINE_POINTS - n],
            })
            .collect()
    }

    fn names(kept: &[Kept]) -> Vec<&str> {
        kept.iter().map(|it| it.seen.as_str()).collect()
    }

    #[test]
    fn what_is_kept_is_read_back_and_a_damaged_one_does_not_take_the_others_along() {
        let some = all(4);
        let bytes = encode(&some);
        let read = decode(&bytes);
        assert_eq!(names(&read), names(&some));
        assert!(read.iter().zip(&some).all(|(a, b)| a.points == b.points));
        // 3 つめの点を 1 ビットだけ変える。
        let third = encode(&some[..2]).len();
        let mut damaged = bytes.clone();
        damaged[third + AROUND + 100] ^= 1;
        let left = decode(&damaged);
        assert_eq!(
            names(&left),
            [
                some[0].seen.as_str(),
                some[1].seen.as_str(),
                some[3].seen.as_str()
            ]
        );
        // どこで切れていても、それより前は残る。
        for cut in 0..bytes.len() {
            let whole = decode(&bytes[..cut]);
            assert_eq!(names(&whole), names(&some[..whole.len()]), "{cut}");
        }
        assert_eq!(decode(&bytes[..third]).len(), 2);
        // 別の版は、ないのと同じ。
        let mut other = bytes;
        other[HEAD.len() - 2] = b'2';
        assert!(decode(&other).is_empty());
        assert!(other.starts_with(FORMAT));
    }

    /// 捨てるのは、作ったのがいちばん古いものから。作り直したものは、新しい。
    #[test]
    fn the_one_made_longest_ago_goes_first() {
        let one = |n: usize| Kept {
            seen: format!("{n:032x}").as_str().into(),
            points: vec![[0, 1]],
        };
        let mut kept = Vec::new();
        for n in 0..KEPT {
            kept = added(kept, one(n));
        }
        assert_eq!(kept.len(), KEPT);
        kept = added(kept, one(5));
        assert_eq!(kept.len(), KEPT, "同じ音の絵は 1 つ");
        kept = added(kept, one(KEPT));
        assert_eq!(kept.len(), KEPT);
        let order: Vec<usize> = (1..5).chain(6..KEPT).chain([5, KEPT]).collect();
        let order: Vec<String> = order.iter().map(|n| format!("{n:032x}")).collect();
        assert_eq!(names(&kept), order);
    }

    /// いちばん長い絵が、控えられるだけ入っても、読む長さの上限に収まる。
    #[test]
    fn a_full_file_fits_the_limit() {
        let full: Vec<Kept> = (0..KEPT)
            .map(|n| Kept {
                seen: format!("{n:032x}").as_str().into(),
                points: vec![[1, 2]; OUTLINE_POINTS],
            })
            .collect();
        assert_eq!(encode(&full).len(), LIMIT);
    }
}
