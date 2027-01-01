//! 利用者の音から作ったもの (波形の絵、テンポ) の控え。
//!
//! # 控えの決まり
//!
//! - 置き場所は、索引と同じフォルダの、種類ごとに 16 個のファイル (`<種類>-<n>.index`)。決まりは [`Own`] と同じ。どのファイルに
//!   入るかは、しるしの 1 桁めで決まる。1 つ足すときに書き直すのは、そのファイルだけ。
//! - 見出しは、中身ではなく、しるし ([`Token`])。音のファイルが変われば、しるしが変わるので、古いものは出てこない。
//! - 1 つのファイルに [`KEPT`] 個まで。超えたら、**作ったのがいちばん古いもの**から捨てる (見ただけでは、順は変わらない)。
//! - 1 つごとに検査の値を付ける。壊れたものは、ないのと同じ: 作り直して、置き換える。
//! - 控えられないことは、答えない理由にならない。答えで言うだけ ([`Shelf::keep`])。

use std::path::PathBuf;

use sha2::{Digest as _, Sha256};

use super::{SoundError, Token};
use crate::assets::Task;
use crate::own::{Check, Own, OwnError};
use crate::setting::read_bytes;
use crate::{FileError, Files};

/// 1 つのファイルに控える数の上限。
const KEPT: usize = 256;
/// しるしの長さ。
const KEY: usize = 32;
/// 1 つの、中身のほかの長さ: しるし、中身の長さ、検査の値。
const AROUND: usize = KEY + 2 + CHECK;
const CHECK: usize = 8;

/// 控えの種類。
pub(super) struct Shelf {
    /// ファイルの名前の頭。
    pub(super) name: &'static str,
    /// ファイルの頭。版が違えば、中身はないのと同じ。
    pub(super) head: &'static [u8],
    /// 頭が、どの版でも、この種類のものか。
    pub(super) ours: fn(&[u8]) -> bool,
    /// 中身は、この長さ (バイト) のものが 1 つ以上 `most` 個まで。
    pub(super) unit: usize,
    pub(super) most: usize,
}

/// 控え 1 つ。
struct Kept {
    seen: Token,
    content: Vec<u8>,
}

impl Shelf {
    /// 控えてある、`seen` のもの。
    pub(super) fn find<F: Files>(
        &self,
        task: &Task<'_, F>,
        index: &Own,
        seen: &Token,
    ) -> Option<Vec<u8>> {
        let all = self.read(task, &self.place(index, seen));
        let kept = all.into_iter().find(|kept| kept.seen == *seen);
        kept.map(|kept| kept.content)
    }

    /// `content` を、`seen` のものとして控える。控えられなかったなら、その理由を返す。
    ///
    /// # Errors
    ///
    /// やめると言われたときだけ。
    pub(super) fn keep<F: Files>(
        &self,
        task: &Task<'_, F>,
        index: &Own,
        folders: &[PathBuf],
        seen: &Token,
        content: Vec<u8>,
    ) -> Result<Option<String>, OwnError> {
        let own = self.place(index, seen);
        let add = || {
            // 答えないボリュームにあるほかのフォルダのために、この音の答えを待たせない。
            let claim = own.claim(task, folders, Check::Likely)?;
            let one = Kept {
                seen: seen.clone(),
                content,
            };
            claim.replace(task, &self.encode(&added(self.read(task, &own), one)))
        };
        match add() {
            Ok(()) | Err(OwnError::File(FileError::NotDurable { .. })) => Ok(None),
            Err(OwnError::Cancelled) => Err(OwnError::Cancelled),
            Err(error) => Ok(Some(SoundError::from(error).to_string())),
        }
    }

    /// `seen` のものを控えるファイル。
    fn place(&self, index: &Own, seen: &Token) -> Own {
        let first = seen.as_str().chars().next();
        let number = first.and_then(|it| it.to_digit(16)).unwrap_or(0);
        let name = format!("{}-{number:x}.index", self.name);
        index.beside(&name, self.ours, self.limit() as u64)
    }

    /// ファイルの長さの上限。
    const fn limit(&self) -> usize {
        self.head.len() + KEPT * (AROUND + self.most * self.unit)
    }

    /// 控えにあるもの。作った順。読めないファイルには、ない。
    fn read<F: Files>(&self, task: &Task<'_, F>, own: &Own) -> Vec<Kept> {
        let Ok(Some((file, _))) = own.find() else {
            return Vec::new();
        };
        let bytes = read_bytes(&task.files, file, self.limit() as u64);
        bytes.map_or_else(|_| Vec::new(), |bytes| self.decode(&bytes))
    }

    fn encode(&self, all: &[Kept]) -> Vec<u8> {
        let mut bytes = self.head.to_vec();
        for Kept { seen, content } in all {
            let mut one = seen.as_str().as_bytes().to_vec();
            let count = u16::try_from(content.len() / self.unit).unwrap_or(0);
            one.extend(count.to_le_bytes());
            one.extend(content);
            bytes.extend(check(&one));
            bytes.extend(one);
        }
        bytes
    }

    /// 頭から順に読む。検査の値の合わないものは飛ばし、長さの分からなくなったところで終わる。
    fn decode(&self, bytes: &[u8]) -> Vec<Kept> {
        let mut all = Vec::new();
        let Some(mut bytes) = bytes.strip_prefix(self.head) else {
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
            let Some(content) = take(count * self.unit) else {
                break;
            };
            let mut one = seen.to_vec();
            one.extend([low, high]);
            one.extend(content);
            let whole = check == self::check(&one) && (1..=self.most).contains(&count);
            if let (true, Ok(seen)) = (whole, std::str::from_utf8(seen)) {
                all.push(Kept {
                    seen: seen.into(),
                    content: content.to_vec(),
                });
            }
        }
        all
    }
}

/// `all` に `one` を、いちばん新しいものとして足す。多すぎれば、古いほうから捨てる。
fn added(mut all: Vec<Kept>, one: Kept) -> Vec<Kept> {
    all.retain(|kept| kept.seen != one.seen);
    all.push(one);
    let extra = all.len().saturating_sub(KEPT);
    all.drain(..extra);
    all
}

/// 1 つの検査の値。
fn check(one: &[u8]) -> [u8; CHECK] {
    let mut check = [0; CHECK];
    for (check, byte) in check.iter_mut().zip(Sha256::digest(one)) {
        *check = byte;
    }
    check
}

#[cfg(test)]
mod tests {
    use super::super::outlines::OUTLINES;
    use super::super::tempos::TEMPOS;
    use super::*;

    fn all(count: usize) -> Vec<Kept> {
        (0..count)
            .map(|n| Kept {
                seen: format!("{n:032x}").as_str().into(),
                content: vec![0x80; (OUTLINES.most - n) * OUTLINES.unit],
            })
            .collect()
    }

    fn names(kept: &[Kept]) -> Vec<&str> {
        kept.iter().map(|it| it.seen.as_str()).collect()
    }

    #[test]
    fn what_is_kept_is_read_back_and_a_damaged_one_does_not_take_the_others_along() {
        let some = all(4);
        let bytes = OUTLINES.encode(&some);
        let read = OUTLINES.decode(&bytes);
        assert_eq!(names(&read), names(&some));
        assert!(read.iter().zip(&some).all(|(a, b)| a.content == b.content));
        // 3 つめの点を 1 ビットだけ変える。
        let third = OUTLINES.encode(&some[..2]).len();
        let mut damaged = bytes.clone();
        damaged[third + AROUND + 100] ^= 1;
        let left = OUTLINES.decode(&damaged);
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
            let whole = OUTLINES.decode(&bytes[..cut]);
            assert_eq!(names(&whole), names(&some[..whole.len()]), "{cut}");
        }
        assert_eq!(OUTLINES.decode(&bytes[..third]).len(), 2);
        // 別の版は、ないのと同じ。
        let mut other = bytes;
        other[OUTLINES.head.len() - 2] = b'9';
        assert!(OUTLINES.decode(&other).is_empty());
        assert!((OUTLINES.ours)(&other));
    }

    /// 捨てるのは、作ったのがいちばん古いものから。作り直したものは、新しい。
    #[test]
    fn the_one_made_longest_ago_goes_first() {
        // docs/architecture.md に書いた数。
        assert_eq!(KEPT, 256);
        let one = |n: usize| Kept {
            seen: format!("{n:032x}").as_str().into(),
            content: vec![0; 4],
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

    /// いちばん長いものが、控えられるだけ入っても、読む長さの上限に収まる。
    #[test]
    fn a_full_file_fits_the_limit() {
        for shelf in [OUTLINES, TEMPOS] {
            let full: Vec<Kept> = (0..KEPT)
                .map(|n| Kept {
                    seen: format!("{n:032x}").as_str().into(),
                    content: vec![1; shelf.most * shelf.unit],
                })
                .collect();
            let bytes = shelf.encode(&full);
            assert_eq!(bytes.len(), shelf.limit(), "{}", shelf.name);
            assert_eq!(shelf.decode(&bytes).len(), KEPT, "{}", shelf.name);
            assert!((shelf.ours)(shelf.head), "{}", shelf.name);
        }
    }
}
