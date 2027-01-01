//! 画面への答えに載せる音声ファイルの状態を、決めた時間だけ待つ。
//!
//! 答えないドライブでは、見るだけでも返らない。だから、見るのは、いつも、ここの待っている 1 本のスレッドで、答えは [`PATIENCE`]
//! しか待たない。ふつうのディスクでは、答えに、見えたものが入る。間に合わなければ、「まだ見ている途中」と答え ([`aoto_ipc::OnDisk`])、
//! 見えたら知らせる ([`SoundsSeen`])。
//!
//! - 進んでいる見方は 1 つ、待っているのは多くても 1 つ: 新しい答えの見方は、待っているものに取って代わる。見はじめたものには、
//!   相乗りしない (見えたものが、答えより古いかもしれない)。だから、答えないドライブで 100 回編集しても、止まるスレッドは 1 本。
//! - 進んでいるものが、もう [`PATIENCE`] より長くかかっていたら、待たずに答える: 編集のたびに、同じだけ待たせない。
//! - 文書が別のフォルダに移ったら、前のフォルダで止まっているスレッドを置いて、別のスレッドで見る。残るのは [`MOST`] 本まで。
//! - 「途中」と答えたぶんは、そのあとに見はじめたものが見えたときに、必ず知らせる。

use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use aoto_app::{Looking, Shielded, Sight, Withheld};
use aoto_ipc::{FilesSeen, Looked, SoundsSeen};

/// 答えが、見終わるのを待つ時間。
const PATIENCE: Duration = Duration::from_millis(200);

/// 返らないスレッドが、これだけ残っていたら、もう起こさない: どれかが返るまで、「途中」と答える。
const MOST: usize = 4;

/// 見えたことを画面に知らせる口。
type Tell = Box<dyn Fn(SoundsSeen) + Send + Sync>;

/// 見る側。落とすと、待っているスレッドは終わる (止まっているものは、返ってから)。
pub struct Seeing(Arc<Inside>);

struct Inside {
    patience: Duration,
    state: Mutex<State>,
    /// 見るものか、閉じるものができた。
    asked: Condvar,
    /// 見終えた。
    seen: Condvar,
    tell: OnceLock<Tell>,
}

/// 順番を待っている見方。
struct Waiting {
    ticket: u64,
    sight: Sight,
    looking: Looking,
}

#[derive(Default)]
struct State {
    /// 最後に頼まれた番号。頼まれた順に 1 ずつ増える。
    ticket: u64,
    waiting: Option<Waiting>,
    /// 見ずに手放すもの。手放すのも、止まってよいスレッドで。
    unwanted: Vec<Looking>,
    /// いまのスレッドが、いつから、何を見ているか。前のフォルダを閉じているあいだは、見ているものがない。
    busy: Option<(Instant, Option<Sight>)>,
    done: Option<(u64, Sight, Looked)>,
    /// 「途中」と答えた、いちばん新しい番号。知らせることがなければ 0。
    owed: u64,
    /// いまのスレッドの番号。違う番号のスレッドは、置いていかれたもの。
    shift: u64,
    /// いまの番号のスレッドが、いるか。
    manned: bool,
    /// 残っているスレッドの数。
    threads: usize,
    closed: bool,
}

/// スレッドが、いるあいだ持つもの。見ることが途中で落ちても、次に頼まれたものは、別のスレッドが見る。
struct Leaves<'a> {
    inside: &'a Arc<Inside>,
    shift: u64,
}

impl Drop for Leaves<'_> {
    fn drop(&mut self) {
        let mut state = self.inside.state();
        state.threads = state.threads.saturating_sub(1);
        if state.shift != self.shift {
            return;
        }
        state.manned = false;
        state.busy = None;
        if state.waiting.is_some() && !state.closed {
            // 落ちたものの後ろで、待っている。待っているものは取り出してから見るので、落ち続けても、いつか終わる。
            self.inside.call(&mut state);
        }
    }
}

impl Default for Seeing {
    fn default() -> Self {
        Self::with_patience(PATIENCE)
    }
}

impl Drop for Seeing {
    fn drop(&mut self) {
        self.0.state().closed = true;
        self.0.asked.notify_all();
    }
}

impl Seeing {
    fn with_patience(patience: Duration) -> Self {
        Self(Arc::new(Inside {
            patience,
            state: Mutex::default(),
            asked: Condvar::new(),
            seen: Condvar::new(),
            tell: OnceLock::new(),
        }))
    }

    /// 見えたことを知らせる先。始めるときに 1 度だけ。
    pub fn told_to(&self, tell: impl Fn(SoundsSeen) + Send + Sync + 'static) {
        let _ = self.0.tell.set(Box::new(tell));
    }

    /// 画面への答え (か、知らせ) を取り出す。音声ファイルを見るのは、決めた時間だけ待つ。アプリの錠を放してから呼ぶ。
    pub fn finish<T: Shielded>(&self, withheld: Withheld<T>) -> T {
        let (mut value, looking) = withheld.apart();
        let after = looking.sight().map(|sight| sight.after);
        match self.ask(looking) {
            Some(looked) => value.fill(looked),
            None => value.still_looking(after.unwrap_or_default()),
        }
        value
    }

    /// 残っているスレッドの数。
    #[cfg(test)]
    pub fn threads(&self) -> usize {
        self.0.state().threads
    }

    fn ask(&self, looking: Looking) -> Option<Looked> {
        if looking.is_idle() {
            return None;
        }
        let inside = &self.0;
        let mut state = inside.state();
        let Some(sight) = looking.sight() else {
            state.unwanted.push(looking);
            inside.call(&mut state);
            return None;
        };
        state.ticket = state.ticket.saturating_add(1);
        let ticket = state.ticket;
        let waiting = Waiting {
            ticket,
            sight: sight.clone(),
            looking,
        };
        if let Some(before) = state.waiting.replace(waiting) {
            if !sight.serves(&before.sight) {
                // その答えには使えない。見えたら、知らせる。
                state.owed = state.owed.max(before.ticket);
            }
            state.unwanted.push(before.looking);
        }
        inside.call(&mut state);
        if sight.is_empty() {
            return None;
        }
        inside.wait(state, ticket, &sight)
    }
}

impl Inside {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// 番号 `ticket` の見方か、そのあとのものが見えるまで、決めた時間だけ待つ。
    fn wait(
        self: &Arc<Self>,
        mut state: MutexGuard<'_, State>,
        ticket: u64,
        sight: &Sight,
    ) -> Option<Looked> {
        let since = Instant::now();
        loop {
            if let Some((_, seen, looked)) = state.done.as_ref().filter(|done| done.0 >= ticket) {
                // 違うものを見ていたら、知らせることになっている ([`Seeing::ask`])。
                return seen.serves(sight).then(|| looked.clone());
            }
            let left = self.patience.saturating_sub(since.elapsed());
            if left.is_zero() || self.is_stuck(&state, sight) {
                state.owed = state.owed.max(ticket);
                // 前のフォルダで止まっているあいだに、時間が来たのかもしれない。
                self.call(&mut state);
                return None;
            }
            let woken = self.seen.wait_timeout(state, left);
            state = woken.unwrap_or_else(PoisonError::into_inner).0;
        }
    }

    /// 同じフォルダを見ているスレッドが、もう長くかかっているか。
    fn is_stuck(&self, state: &State, sight: &Sight) -> bool {
        state.busy.as_ref().is_some_and(|(since, now)| {
            let same = now.as_ref().is_some_and(|now| now.is_same_place(sight));
            same && since.elapsed() >= self.patience
        })
    }

    /// 頼まれたことを、スレッドに知らせる。いなければ起こす。別のことで止まっていれば、置いて、別のものを起こす。
    fn call(self: &Arc<Self>, state: &mut State) {
        let stuck = state.busy.as_ref().is_some_and(|(since, now)| {
            let wanted = state.waiting.as_ref().map(|waiting| &waiting.sight);
            let elsewhere = wanted
                .is_some_and(|sight| now.as_ref().is_none_or(|now| !now.is_same_place(sight)));
            elsewhere && since.elapsed() >= self.patience
        });
        if (state.manned && !stuck) || state.threads >= MOST {
            self.asked.notify_all();
            return;
        }
        state.shift = state.shift.saturating_add(1);
        state.busy = None;
        state.threads = state.threads.saturating_add(1);
        state.manned = self.start(state.shift);
        if !state.manned {
            // 起こせなかった。次に頼まれたときに、また試す。
            state.threads = state.threads.saturating_sub(1);
        }
    }

    #[expect(
        clippy::disallowed_methods,
        reason = "ひとりで終わる。アプリを終えるときも待たない: 見るだけで、何も書かない"
    )]
    fn start(self: &Arc<Self>, shift: u64) -> bool {
        let own = Arc::clone(self);
        let thread = std::thread::Builder::new().name("aoto looks at sounds".to_owned());
        thread.spawn(move || own.work(shift)).is_ok()
    }

    fn work(self: &Arc<Self>, shift: u64) {
        // どう終わっても、いなくなったことにする。錠より先に作るので、錠を放してから動く。
        let _leaves = Leaves {
            inside: self,
            shift,
        };
        let mut state = self.state();
        while !state.closed && state.shift == shift {
            if let Some(waiting) = state.waiting.take() {
                let Waiting {
                    ticket,
                    sight,
                    looking,
                } = waiting;
                state.busy = Some((Instant::now(), Some(sight.clone())));
                drop(state);
                looking.run(|looked| self.saw(shift, ticket, sight, looked));
            } else if !state.unwanted.is_empty() {
                let unwanted = std::mem::take(&mut state.unwanted);
                state.busy = Some((Instant::now(), None));
                drop(state);
                drop(unwanted);
            } else {
                let woken = self.asked.wait(state);
                state = woken.unwrap_or_else(PoisonError::into_inner);
                continue;
            }
            state = self.state();
            if state.shift == shift {
                state.busy = None;
            }
        }
    }

    /// 見えた。待っている答えに渡し、「途中」と答えたものがあれば、知らせる。
    fn saw(&self, shift: u64, ticket: u64, sight: Sight, looked: Looked) {
        let mut state = self.state();
        if state.shift != shift {
            // 置いていかれた: 前のフォルダのもの。
            return;
        }
        // このあとは、前のフォルダを閉じるだけ。
        state.busy = Some((Instant::now(), None));
        let owed = (1..=ticket).contains(&state.owed);
        if owed {
            state.owed = 0;
        }
        let document = sight.document;
        let told = looked.clone();
        state.done = Some((ticket, sight, looked));
        drop(state);
        self.seen.notify_all();
        let tell = self.tell.get().filter(|_| owed);
        if let Some((tell, look)) = tell.zip(told.look) {
            tell(SoundsSeen {
                document,
                seen: FilesSeen {
                    look,
                    files: told.assets,
                    folder: told.asset_folder,
                    help: told.asset_help,
                },
            });
        }
    }
}
