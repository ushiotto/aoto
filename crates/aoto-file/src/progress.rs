//! 長い読み書きの進み具合と、途中でやめる合図。読み書きするスレッドが進め、ほかのスレッドが読む・やめさせる。
//!
//! 進み具合は、仕事を分けた分け前 ([`Part`]) ごとに数える。1 つの分け前は、決めた大きさより多くは進まず、終われば
//! ちょうどその大きさだけ進む (途中で飛ばしても、2 度読んでも)。だから、合計を超えず、終わりには合計に届く。

use std::cell::Cell;
use std::fs::File;
use std::io::Read;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use crate::Files;

/// 進み具合と、やめる合図。
#[derive(Debug, Default)]
pub struct Progress {
    done: AtomicU64,
    /// 合計。0 は、まだ分からない。
    total: AtomicU64,
    /// 見つけたものの数。数えない仕事では 0 のまま。
    found: AtomicU64,
    cancelled: AtomicBool,
}

impl Progress {
    /// やめさせる。読み書きは、次のひとかたまり (256 KiB まで) の前で止まる。取り消せない。
    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::SeqCst);
    }

    #[must_use]
    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::SeqCst)
    }

    /// 済んだバイト数と、合計 (まだ分からなければ `None`)。
    #[must_use]
    pub fn bytes(&self) -> (u64, Option<u64>) {
        let total = self.total.load(Ordering::SeqCst);
        let done = self.done.load(Ordering::SeqCst);
        (done, (total > 0).then_some(total))
    }

    /// 見つけたものの数。
    #[must_use]
    pub fn found(&self) -> u64 {
        self.found.load(Ordering::SeqCst)
    }

    /// 1 つ見つけて、そのために `bytes` バイト読んだ。
    pub(crate) fn find(&self, bytes: u64) {
        self.found.fetch_add(1, Ordering::SeqCst);
        self.done.fetch_add(bytes, Ordering::SeqCst);
    }

    /// 合計を決める。分け前を配る前に、1 度だけ。
    pub(crate) fn expect(&self, total: u64) {
        self.total.store(total, Ordering::SeqCst);
    }

    /// `bytes` バイトの分け前。
    pub(crate) fn part(&self, bytes: u64) -> Part<'_> {
        Part {
            progress: self,
            left: Cell::new(bytes),
        }
    }
}

/// 仕事の分け前 1 つ。手放すと、残りも済んだことになる (やめたときは別)。
pub(crate) struct Part<'a> {
    progress: &'a Progress,
    left: Cell<u64>,
}

impl Part<'_> {
    /// やめると言われていたら、失敗する。
    pub(crate) fn check(&self) -> std::io::Result<()> {
        if self.progress.is_cancelled() {
            return Err(std::io::Error::other("cancelled"));
        }
        Ok(())
    }

    fn advance(&self, bytes: u64) {
        let taken = bytes.min(self.left.get());
        self.left.set(self.left.get().saturating_sub(taken));
        self.progress.done.fetch_add(taken, Ordering::SeqCst);
    }
}

impl Drop for Part<'_> {
    fn drop(&mut self) {
        if !self.progress.is_cancelled() {
            self.advance(self.left.get());
        }
    }
}

/// 読んだぶんだけ分け前を進め、やめると言われたら止まる、音声ファイルの読み手。
pub(crate) struct Metered<'a, F: ?Sized> {
    files: &'a F,
    file: File,
    part: &'a Part<'a>,
}

impl<'a, F: Files + ?Sized> Metered<'a, F> {
    pub(crate) fn new(files: &'a F, file: File, part: &'a Part<'a>) -> Self {
        Self { files, file, part }
    }
}

impl<F: Files + ?Sized> Read for Metered<'_, F> {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        self.part.check()?;
        let read = self.files.read(&mut self.file, buffer)?;
        self.part.advance(read as u64);
        Ok(read)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_progress_never_passes_the_total_and_reaches_it_at_the_end() {
        let progress = Progress::default();
        assert_eq!(progress.bytes(), (0, None));
        progress.expect(30);
        let first = progress.part(10);
        first.advance(7);
        assert_eq!(progress.bytes(), (7, Some(30)));
        // 同じものを 2 度読んでも、分け前を超えない。
        first.advance(7);
        assert_eq!(progress.bytes(), (10, Some(30)));
        drop(first);
        // 飛ばした分け前も、済んだことになる。
        drop(progress.part(20));
        assert_eq!(progress.bytes(), (30, Some(30)));
    }

    #[test]
    fn a_cancelled_part_stops_reading_and_does_not_claim_the_rest() {
        let progress = Progress::default();
        progress.expect(10);
        let part = progress.part(10);
        part.advance(3);
        progress.cancel();
        part.check().expect_err("cancelled");
        drop(part);
        assert_eq!(progress.bytes(), (3, Some(10)));
    }
}
