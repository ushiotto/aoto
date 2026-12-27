//! ディスクが答えているか。
//!
//! 「答えた」は、頼んだ読み書きが 1 つ終わること。失敗して終わるのも、答え。どの読み書きも [`Disk`] を通るので、ヘッダーも、控えも、
//! 索引も、同じに数える ([`Heard`])。
//!
//! 「答えない」は、[`STUCK_AFTER`] のあいだ見ていて、1 つも終わらないこと ([`Answering`])。見ていなかった時間 (スリープ、遅れた見回り) は
//! 数えない。1 度そうみなしたら、あとから何かが届いても、その読み込みのあいだは変えない: 届いたのが最後の 1 つかもしれない。

use std::ffi::OsStr;
use std::fs::File;
use std::io::Result;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use aoto_file::removal::Permit;
use aoto_file::{Dir, Files, Replace};

use crate::jobs::Disk;

/// 頼んだ読み書きが 1 つも終わらないまま、これだけたったら、ディスクが答えないとみなす。
pub const STUCK_AFTER: Duration = Duration::from_secs(5);

/// 見回りの間がこれより空いたら、そのあいだは見ていなかったことにする。
const LONGEST_STEP: Duration = Duration::from_millis(500);

/// 終わった読み書きを数えるディスク。
struct Heard {
    files: Disk,
    answers: Arc<AtomicU64>,
}

/// `files` と同じことをして、終わった読み書きを数えるディスクと、その数。
pub(crate) fn heard(files: Disk) -> (Disk, Arc<AtomicU64>) {
    let answers = Arc::default();
    let heard = Heard {
        files,
        answers: Arc::clone(&answers),
    };
    (Arc::new(heard), answers)
}

impl Heard {
    fn answered<T>(&self, answer: Result<T>) -> Result<T> {
        self.answers.fetch_add(1, Ordering::SeqCst);
        answer
    }
}

impl Files for Heard {
    fn create(&self, dir: &Dir, name: &OsStr, mode: u32) -> Result<File> {
        self.answered(self.files.create(dir, name, mode))
    }

    fn read(&self, file: &mut File, buffer: &mut [u8]) -> Result<usize> {
        self.answered(self.files.read(file, buffer))
    }

    fn write(&self, file: &mut File, bytes: &[u8]) -> Result<()> {
        self.answered(self.files.write(file, bytes))
    }

    fn sync(&self, file: &File) -> Result<()> {
        self.answered(self.files.sync(file))
    }

    fn rename(&self, dir: &Dir, from: &OsStr, to: &OsStr, replace: Replace) -> Result<()> {
        self.answered(self.files.rename(dir, from, to, replace))
    }

    fn sync_dir(&self, dir: &Dir) -> Result<()> {
        self.answered(self.files.sync_dir(dir))
    }

    fn relocate(&self, from: &Dir, name: &OsStr, to: &Dir, new: &OsStr) -> Result<()> {
        self.answered(self.files.relocate(from, name, to, new))
    }

    fn unlink(&self, dir: &Dir, name: &OsStr, permit: Permit) -> Result<()> {
        self.answered(self.files.unlink(dir, name, permit))
    }

    fn now(&self) -> SystemTime {
        self.files.now()
    }
}

/// 1 つの読み込みを見ていて分かったこと。
#[derive(Debug, Default)]
pub(crate) struct Answering {
    /// 前に見たときの、終わった読み書きの数。
    answers: u64,
    /// 前に見た時刻。まだ見ていなければ `None`。
    looked: Option<Duration>,
    /// そこから 1 つも終わらないまま、見ていた時間。
    quiet: Duration,
    given_up: bool,
}

impl Answering {
    /// 時刻 `now` に見たら、終わった読み書きは `answers` だった。
    pub(crate) fn look(&mut self, now: Duration, answers: u64) {
        let before = self.looked.unwrap_or(now);
        let step = now.saturating_sub(before);
        self.looked = Some(now.max(before));
        if answers != self.answers {
            self.answers = answers;
            self.quiet = Duration::ZERO;
        } else if step <= LONGEST_STEP {
            self.quiet = self.quiet.saturating_add(step);
        }
        self.given_up |= self.quiet >= STUCK_AFTER;
    }

    /// 答えないとみなしたか。
    pub(crate) const fn has_given_up(&self) -> bool {
        self.given_up
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const START: Duration = Duration::from_secs(100);

    /// 時刻 (ミリ秒、[`START`] から) と、そのときまでに終わった数を、順に見せる。
    fn after(looks: impl IntoIterator<Item = (u64, u64)>) -> Answering {
        let mut answering = Answering::default();
        for (at, answers) in looks {
            answering.look(START + Duration::from_millis(at), answers);
        }
        answering
    }

    /// `from` から `to` まで、500 ms ごとに見て、何も終わっていない。
    fn quiet(from: u64, to: u64) -> impl Iterator<Item = (u64, u64)> {
        (from..=to).step_by(500).map(|at| (at, 0))
    }

    #[test]
    fn five_seconds_without_an_answer_are_enough_and_less_are_not() {
        assert!(!after(quiet(0, 4_500)).has_given_up());
        assert!(!after(quiet(0, 4_500).chain([(4_999, 0)])).has_given_up());
        assert!(after(quiet(0, 5_000)).has_given_up());
    }

    /// 起動してから、はじめて見るまでの時間は、この読み込みのものではない。
    #[test]
    fn the_time_before_the_first_look_does_not_count() {
        let mut answering = Answering::default();
        answering.look(LONGEST_STEP, 0);
        assert_eq!(answering.quiet, Duration::ZERO);
    }

    #[test]
    fn an_answer_starts_the_count_again() {
        let answered = quiet(0, 4_500).chain([(4_900, 1)]);
        let quiet_again = (5_400..=9_400).step_by(500).map(|at| (at, 1));
        let mut answering = after(answered.chain(quiet_again));
        assert!(!answering.has_given_up());
        answering.look(START + Duration::from_millis(9_900), 1);
        assert!(answering.has_given_up());
    }

    #[test]
    fn once_given_up_no_answer_takes_it_back() {
        let late = [(5_050, 1), (5_100, 2)];
        assert!(after(quiet(0, 5_000).chain(late)).has_given_up());
    }

    /// 見回りが 500 ms より遅れたら、その間は数えない。ちょうどなら、数える。
    #[test]
    fn time_in_which_nobody_looked_does_not_count() {
        for late in [501, 2_000, 3_600_000] {
            let seen = after(quiet(0, 4_500).chain([(4_500 + late, 0)]));
            assert_eq!(seen.quiet, Duration::from_millis(4_500), "{late}");
            assert!(!seen.has_given_up());
        }
        let resumed = [(4_500, 0), (3_604_500, 0), (3_605_000, 0)];
        assert!(after(quiet(0, 4_000).chain(resumed)).has_given_up());
    }

    /// 時計が戻っても、もう数えた時間を、もう 1 度は数えない。
    #[test]
    fn a_clock_that_goes_back_does_not_move_the_base() {
        let seen = after([(0, 0), (400, 0), (0, 0), (300, 0), (400, 0), (500, 0)]);
        assert_eq!(seen.quiet, Duration::from_millis(500));
    }
}
