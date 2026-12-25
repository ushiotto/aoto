//! 読み込んだ音の置き場。中身の指紋で引く。

use std::collections::BTreeMap;
use std::ops::Deref;
use std::sync::Arc;

use aoto_core::Identity;

use crate::Pcm;

/// 置き場の音 1 つの手がかり。写しても、捨てても、音のメモリは動かない (このモジュールの親の「音声スレッドでは解放しない」)。
///
/// 作れるのは [`Shelf::insert`] だけ。
#[derive(Debug, Clone)]
pub struct Sample(Arc<Pcm>);

impl Deref for Sample {
    type Target = Pcm;

    fn deref(&self) -> &Pcm {
        &self.0
    }
}

/// 同じ音か (中身を 1 サンプルずつは比べない)。
impl PartialEq for Sample {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

/// 置き場から借りた音の組。計画を作る側に渡す。持っているあいだ、置き場は、その音を手放さない。
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Samples(BTreeMap<Identity, Sample>);

impl Samples {
    /// 1 つも借りていない組。
    pub const NONE: Self = Self(BTreeMap::new());

    #[must_use]
    pub fn get(&self, content: &Identity) -> Option<&Sample> {
        self.0.get(content)
    }
}

/// 上限に入らないので、置かなかった。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Refused {
    /// 置くのに要るバイト数 (いま使っている音を含む)。
    pub needed: u64,
    pub limit: u64,
}

#[derive(Debug)]
struct Entry {
    sample: Sample,
    /// 最後に使うと言われた順番 (大きいほど新しい)。
    used: u64,
}

/// 読み込んだ音の置き場 (制御側に 1 つ)。大きさの上限を持つ。
#[derive(Debug)]
pub struct Shelf {
    entries: BTreeMap<Identity, Entry>,
    limit: u64,
    clock: u64,
}

impl Shelf {
    /// 上限が `limit` バイトの、空の置き場。
    #[must_use]
    pub const fn new(limit: u64) -> Self {
        Self {
            entries: BTreeMap::new(),
            limit,
            clock: 0,
        }
    }

    #[must_use]
    pub const fn limit(&self) -> u64 {
        self.limit
    }

    /// 置いてある音の大きさの合計 (バイト)。
    #[must_use]
    pub fn bytes(&self) -> u64 {
        self.entries
            .values()
            .map(|entry| entry.sample.bytes())
            .sum()
    }

    #[must_use]
    pub fn get(&self, content: &Identity) -> Option<&Sample> {
        self.entries.get(content).map(|entry| &entry.sample)
    }

    /// `contents` のうち、置いてあるものを借りる。
    #[must_use]
    pub fn lend<'a>(&self, contents: impl IntoIterator<Item = &'a Identity>) -> Samples {
        let found = |content: &Identity| Some((*content, self.get(content)?.clone()));
        Samples(contents.into_iter().filter_map(found).collect())
    }

    /// 中身が `content` の音を置く。もうあれば、あるものを使う (`pcm` は捨てる)。
    ///
    /// # Errors
    ///
    /// 誰も使っていない音を手放しても、上限に入らないとき。
    pub fn insert(&mut self, content: Identity, pcm: Pcm) -> Result<Sample, Refused> {
        if let Some(sample) = self.get(&content).cloned() {
            return Ok(sample);
        }
        self.make_room(pcm.bytes())?;
        self.clock += 1;
        let sample = Sample(Arc::new(pcm));
        self.entries.insert(
            content,
            Entry {
                sample: sample.clone(),
                used: self.clock,
            },
        );
        Ok(sample)
    }

    /// `contents` を、いま使っているものとして覚える (手放す順で、いちばん後になる)。
    pub fn touch<'a>(&mut self, contents: impl IntoIterator<Item = &'a Identity>) {
        self.clock += 1;
        for content in contents {
            if let Some(entry) = self.entries.get_mut(content) {
                entry.used = self.clock;
            }
        }
    }

    /// あと `bytes` バイト置けるように、**誰も持っていない音**を、長く使っていないものから手放す。
    /// 計画か発音が 1 つでも持っている音は、手放さない。
    ///
    /// # Errors
    ///
    /// それでも上限に入らないとき。そのときは、1 つも手放さない。
    pub fn make_room(&mut self, bytes: u64) -> Result<(), Refused> {
        let (leaving, left) = self.leaving(self.limit.saturating_sub(bytes));
        let needed = left.saturating_add(bytes);
        if needed > self.limit {
            return Err(Refused {
                needed,
                limit: self.limit,
            });
        }
        for content in leaving {
            self.entries.remove(&content);
        }
        Ok(())
    }

    /// 置いてある音の合計が `target` バイトになるまで、誰も持っていない音を、長く使っていないものから手放す。
    /// 持たれている音だけで超えていれば、それは残る。
    pub fn trim(&mut self, target: u64) {
        for content in self.leaving(target).0 {
            self.entries.remove(&content);
        }
    }

    /// 合計を `target` バイト以下にするために手放す音と、そのあとの合計。
    fn leaving(&self, target: u64) -> (Vec<Identity>, u64) {
        let mut total = self.bytes();
        let mut idle: Vec<(u64, Identity, u64)> = (self.entries.iter())
            // 手がかりを写せるのは、手がかりを持っているものだけ。1 つしかなければ、それは置き場のもので、増えようがない。
            .filter(|(_, entry)| Arc::strong_count(&entry.sample.0) == 1)
            .map(|(content, entry)| (entry.used, *content, entry.sample.bytes()))
            .collect();
        idle.sort_unstable();
        let mut leaving = Vec::new();
        for (_, content, size) in idle {
            if total <= target {
                break;
            }
            total -= size;
            leaving.push(content);
        }
        (leaving, total)
    }
}

impl Drop for Shelf {
    /// まだ借りられている音は、解放せずに置いていく: 借りているのが音声スレッドなら、最後に捨てるのもそこになってしまう。
    fn drop(&mut self) {
        for (_, entry) in std::mem::take(&mut self.entries) {
            if Arc::strong_count(&entry.sample.0) > 1 {
                #[expect(
                    clippy::mem_forget,
                    reason = "置き場より長く鳴る音を、音声スレッドに解放させない。起きるのは、アプリの終わりだけ"
                )]
                std::mem::forget(entry);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use aoto_core::SampleRate;
    use proptest::prelude::*;

    use super::*;
    use crate::{resident_bytes, Loader};

    fn sound(frames: u64) -> Pcm {
        let rate = SampleRate::new(48_000).expect("rate");
        let mut loader = Loader::new(frames, 1, rate).expect("memory");
        loader.push(&vec![0.5; usize::try_from(frames).expect("small")]);
        loader.finish().expect("complete")
    }

    fn name(n: u8) -> Identity {
        Identity::from_digest(100, [n; 32])
    }

    #[test]
    fn trimming_drops_the_oldest_idle_sounds_and_keeps_the_lent_ones() {
        let one = resident_bytes(100, 1);
        let mut shelf = Shelf::new(4 * one);
        for n in 0..4 {
            shelf.insert(name(n), sound(100)).expect("room");
        }
        let lent = shelf.lend(&[name(0), name(9)]);
        assert!(lent.get(&name(0)).is_some() && lent.get(&name(9)).is_none());
        shelf.trim(4 * one);
        assert_eq!(shelf.bytes(), 4 * one);
        shelf.trim(3 * one - 1);
        assert!(shelf.get(&name(0)).is_some() && shelf.get(&name(3)).is_some());
        assert_eq!(shelf.bytes(), 2 * one);
        shelf.trim(0);
        assert_eq!(shelf.bytes(), one, "借りられている音は残る");
        drop(lent);
        shelf.trim(0);
        assert_eq!(shelf.bytes(), 0);
    }

    #[test]
    fn idle_sounds_leave_oldest_first_and_borrowed_sounds_stay() {
        let one = resident_bytes(100, 1);
        let mut shelf = Shelf::new(3 * one);
        for n in 0..3 {
            shelf.insert(name(n), sound(100)).expect("room");
        }
        shelf.touch([&name(0)]);
        let borrowed = shelf.get(&name(1)).cloned().expect("there");
        shelf.insert(name(3), sound(100)).expect("room");
        let there = |shelf: &Shelf| {
            (0..5)
                .map(|n| shelf.get(&name(n)).is_some())
                .collect::<Vec<_>>()
        };
        assert_eq!(there(&shelf), [true, true, false, true, false]);
        // 入らないものは断り、そのとき何も手放さない。
        let refused = shelf.insert(name(4), sound(2_000)).expect_err("too big");
        assert_eq!(refused.limit, 3 * one);
        assert_eq!(there(&shelf), [true, true, false, true, false]);
        drop(borrowed);
        shelf.make_room(3 * one).expect("everything is idle");
        assert_eq!(shelf.bytes(), 0);
    }

    #[test]
    fn a_sound_outlives_the_shelf_while_someone_reads_it() {
        let mut shelf = Shelf::new(1 << 20);
        let sample = shelf.insert(name(0), sound(10)).expect("room");
        let watch = Arc::downgrade(&sample.0);
        drop(shelf);
        assert_eq!(sample.frame(3), [0.5; 2]);
        drop(sample);
        assert!(watch.upgrade().is_some(), "借りていた側が、解放してしまう");
    }

    #[test]
    fn the_same_content_is_kept_once() {
        let mut shelf = Shelf::new(1 << 20);
        let first = shelf.insert(name(0), sound(10)).expect("room");
        let second = shelf.insert(name(0), sound(10)).expect("room");
        assert_eq!(first, second);
        assert_eq!(shelf.bytes(), first.bytes());
    }

    proptest! {
        /// どんな順で置き、借り、返し、手放しても: 借りている音はいつも置き場にあり (だから、返しても解放は起きない)、
        /// 合計は上限を超えない。
        #[test]
        fn a_borrowed_sound_never_leaves(steps in prop::collection::vec((0u8..4, 0u8..6, 1u64..400), 1..60)) {
            let limit = 4_000;
            let mut shelf = Shelf::new(limit);
            let mut borrowed: Vec<(Identity, Sample)> = Vec::new();
            for (step, n, frames) in steps {
                match step {
                    0 => {
                        if let Ok(sample) = shelf.insert(name(n), sound(frames)) {
                            borrowed.push((name(n), sample));
                        }
                    }
                    1 => borrowed.extend(shelf.get(&name(n)).cloned().map(|sample| (name(n), sample))),
                    2 if !borrowed.is_empty() => {
                        borrowed.swap_remove(usize::from(n) % borrowed.len());
                    }
                    _ => {
                        let _ = shelf.make_room(frames * 4);
                    }
                }
                prop_assert!(shelf.bytes() <= limit);
                for (content, sample) in &borrowed {
                    prop_assert_eq!(shelf.get(content), Some(sample));
                    prop_assert!(Arc::strong_count(&sample.0) >= 2);
                }
            }
        }
    }
}
