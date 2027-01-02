//! 長い読み書きの進み具合と、途中でやめる合図。読み書きするスレッドが進め、ほかのスレッドが読む・やめさせる。
//!
//! 進み具合は、仕事を分けた分け前 ([`Part`]) ごとに数える。1 つの分け前は、決めた大きさより多くは進まず、終われば
//! ちょうどその大きさだけ進む (途中で飛ばしても、2 度読んでも)。だから、合計を超えず、終わりには合計に届く。

use std::cell::Cell;
use std::fs::File;
use std::io::Read;
use std::sync::atomic::{AtomicU64, AtomicU8, Ordering};
use std::sync::Arc;

use crate::Files;

/// 進み具合と、やめる合図。
#[derive(Debug, Default)]
pub struct Progress {
    done: AtomicU64,
    /// 合計。0 は、まだ分からない。
    total: AtomicU64,
    /// 終わった読み書きの数。どれだけ進んだかではなく、ディスクが答えているかを見るためのもの。
    answers: AtomicU64,
    /// 読む側の都合で休んだ回数。
    rests: AtomicU64,
    /// 見つけたものの数。数えない仕事では 0 のまま。
    found: AtomicU64,
    /// [`GOING`]・[`CANCELLED`]・[`COMMITTED`] のどれか。`GOING` から、1 度だけ変わる。
    outcome: AtomicU8,
    /// これを含む仕事。
    job: Option<Arc<Progress>>,
}

const GOING: u8 = 0;
/// やめると言われた。もう確定しない。
const CANCELLED: u8 = 1;
/// 確定する瞬間を過ぎた。もうやめられない。
const COMMITTED: u8 = 2;

impl Progress {
    /// 仕事 `job` の中の、べつに数える一部。`job` がやめられたら、これもやめる。
    #[must_use]
    pub fn within(job: &Arc<Self>) -> Self {
        Self {
            job: Some(Arc::clone(job)),
            ..Self::default()
        }
    }

    /// やめさせる。読み書きは、次のひとかたまり (256 KiB まで) の前で止まる。取り消せない。
    /// 返すのは、やめさせられたか: 確定する瞬間 ([`Progress::commit`]) を過ぎていれば、何もせず `false`。
    pub fn cancel(&self) -> bool {
        self.settle(CANCELLED)
    }

    /// ここから先は、やめられない。結果が本当になる操作 (名前の付け替え) の直前に、1 度だけ呼ぶ。
    /// 返すのは、進めてよいか: 先にやめると言われていれば `false`。
    pub fn commit(&self) -> bool {
        self.settle(COMMITTED)
    }

    /// まだどちらでもなければ `outcome` に決める。返すのは、決まったのが `outcome` か。
    fn settle(&self, outcome: u8) -> bool {
        let settled =
            self.outcome
                .compare_exchange(GOING, outcome, Ordering::SeqCst, Ordering::SeqCst);
        settled.map_or_else(|already| already == outcome, |_| true)
    }

    #[must_use]
    pub fn is_cancelled(&self) -> bool {
        self.outcome.load(Ordering::SeqCst) == CANCELLED
            || self.job.as_ref().is_some_and(|job| job.is_cancelled())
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

    /// 終わった読み書きと、休んだ回数。失敗して終わった読み書きも数える。ふつうの仕事では 0 のまま ([`crate::Heard`])。
    #[must_use]
    pub fn answers(&self) -> u64 {
        self.answers.load(Ordering::SeqCst) + self.rests()
    }

    /// 読む側の都合で休んだ回数 ([`Progress::rest`])。
    #[must_use]
    pub fn rests(&self) -> u64 {
        self.rests.load(Ordering::SeqCst)
    }

    /// 読むのを、読む側の都合で休んでいる。そのあいだも、ディスクが答えないとはみなされないように、答えたことにする。
    pub fn rest(&self) {
        self.rests.fetch_add(1, Ordering::SeqCst);
    }

    /// 読み書きが 1 つ終わったか、読んだもので長い計算を進めた。
    pub fn answer(&self) {
        self.answers.fetch_add(1, Ordering::SeqCst);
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

    /// 合計のうち、`bytes` バイトが済んだ。
    pub fn advance(&self, bytes: u64) {
        self.done.fetch_add(bytes, Ordering::SeqCst);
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

    pub(crate) fn advance(&self, bytes: u64) {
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

/// 飛ばしたところは、読んだ数に入れない (分け前は、手放すときに済んだことになる)。
impl<F: ?Sized> std::io::Seek for Metered<'_, F> {
    fn seek(&mut self, to: std::io::SeekFrom) -> std::io::Result<u64> {
        self.file.seek(to)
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

    /// やめるのと確定するのは、先に言ったほうだけが通る。
    #[test]
    fn a_job_is_cancelled_or_committed_and_never_both() {
        let committed = Progress::default();
        assert!(committed.commit());
        assert!(!committed.cancel(), "確定したものを、やめたと言った");
        assert!(!committed.is_cancelled());
        assert!(committed.commit());
        let cancelled = Progress::default();
        assert!(cancelled.cancel());
        assert!(!cancelled.commit(), "やめたものを、確定した");
        assert!(cancelled.cancel());
        assert!(cancelled.is_cancelled());
    }

    /// 仕事をやめれば、その一部もやめる。数は、べつ。
    #[test]
    fn cancelling_a_job_cancels_what_is_within_it() {
        let job = Arc::new(Progress::default());
        let part = Progress::within(&job);
        part.expect(10);
        part.advance(4);
        assert_eq!((job.bytes(), part.is_cancelled()), ((0, None), false));
        job.cancel();
        assert!(part.is_cancelled());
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
