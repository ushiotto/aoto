//! MIDI の割り当てを当てるスレッドと、機器のコールバックのあいだ。
//!
//! 決めごと (どれを受け取り、何を実行するか) は、すべて [`aoto_app::surface`] にある。ここにあるのは、錠と、起こし方だけ:
//!
//! - 機器のコールバックは [`Deck::receive`] を呼ぶ。取るのは [`Deck`] の錠だけで、`App` を待たない: 編集の実行中も、
//!   デバイスを開き直しているあいだも、すぐに返る。
//! - 当てるスレッド ([`keep_playing`]) は、押したらすぐ、値だけなら [`VALUES_EVERY`] に 1 度起きて、`App` を持ったまま、
//!   たまったものをすべて当てる ([`AppState::play_deck`])。
//! - 通った依頼は、画面の外から来た依頼として、起きた順に画面に知らせる (CLI の依頼と同じ `external_change`)。
//!
//! 錠の順番は `App` → [`Operator`] → [`Deck`]、`midi::Controller` → [`Deck`]。[`Deck`] を持ったまま、ほかの錠は取らない。

use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use aoto_app::surface::{Due, Operator, Surface};
use aoto_core::MidiMessage;
use aoto_ipc::{Request, View};
use tauri::Manager;

use crate::AppState;

/// 値を当てる間隔。画面の 1 コマぶん: これより細かくしても、見えず、エンジンが値をならすので聞こえもしない。
pub const VALUES_EVERY: Duration = Duration::from_millis(16);

#[derive(Default)]
struct Inside {
    surface: Surface,
    /// 当てた依頼のうち、まだ画面に知らせていないもの。
    done: Vec<(View, Request)>,
}

/// 届いたものの置き場 ([`Surface`]) と、当てるスレッドを起こす合図。
#[derive(Default)]
pub struct Deck {
    inside: Mutex<Inside>,
    wake: Condvar,
}

impl Deck {
    fn inside(&self) -> MutexGuard<'_, Inside> {
        self.inside.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// 届いたメッセージを渡す ([`Surface::receive`])。真なら、弾いた音にはしない。
    pub fn receive(&self, input: Option<&Arc<str>>, at: Option<u64>, message: MidiMessage) -> bool {
        let mut inside = self.inside();
        let taken = inside.surface.receive(input, at, message);
        if inside.surface.due() != Due::Nothing {
            self.wake.notify_one();
        }
        taken
    }

    /// 置き場に触る (すぐに放すこと: 機器のコールバックが待つ)。
    pub fn with<T>(&self, change: impl FnOnce(&mut Surface) -> T) -> T {
        change(&mut self.inside().surface)
    }

    /// 当てるものか、知らせるものができるまで待つ。値だけなら、`last` から [`VALUES_EVERY`] たつまで。
    fn wait(&self, last: Instant) {
        let mut inside = self.inside();
        loop {
            let left = match inside.surface.due() {
                _ if !inside.done.is_empty() => return,
                Due::Now => return,
                Due::Values => VALUES_EVERY.saturating_sub(last.elapsed()),
                Due::Nothing => Duration::MAX,
            };
            if left.is_zero() {
                return;
            }
            inside = if left == Duration::MAX {
                self.wake
                    .wait(inside)
                    .unwrap_or_else(PoisonError::into_inner)
            } else {
                let woken = self.wake.wait_timeout(inside, left);
                woken.unwrap_or_else(PoisonError::into_inner).0
            };
        }
    }

    /// まだ画面に知らせていない、当てた依頼。
    pub fn take_done(&self) -> Vec<(View, Request)> {
        std::mem::take(&mut self.inside().done)
    }
}

/// 当てる側。`App` を持ってから取る。
pub struct Hand {
    operator: Mutex<Operator>,
    started: Instant,
}

impl Default for Hand {
    fn default() -> Self {
        Self {
            operator: Mutex::default(),
            started: Instant::now(),
        }
    }
}

impl AppState {
    /// たまったものを、いまの文書に当てる。通った依頼は、画面に知らせるまで [`Deck`] に残る。
    pub fn play_deck(&self) {
        let mut app = self.app();
        let mut operator = self
            .hand
            .operator
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let taken = self.deck.with(Surface::take);
        let now = u64::try_from(self.hand.started.elapsed().as_nanos()).unwrap_or(u64::MAX);
        let ran = operator.run(&mut app, taken, now);
        {
            let mut inside = self.deck.inside();
            inside.surface.wait_for(operator.waiting());
            inside.done.extend(ran.done);
        }
        self.deck.wake.notify_one();
        drop(operator);
        drop(app);
        for error in ran.failed {
            crate::report(format_args!("a MIDI mapping did nothing: {error}"));
        }
    }
}

/// 当てるものができるまで待って、当てて、画面に知らせるものを返す。`last` は、前に当てたとき。
pub fn next(state: &AppState, last: &mut Instant) -> Vec<(View, Request)> {
    state.deck.wait(*last);
    *last = Instant::now();
    if state.deck.with(|surface| surface.due()) != Due::Nothing {
        state.play_deck();
    }
    state.deck.take_done()
}

/// 当てるスレッドを起こす。アプリが終わるまで続く。
pub fn keep_playing(handle: tauri::AppHandle) {
    std::thread::spawn(move || {
        let state = handle.state::<AppState>();
        let mut last = Instant::now();
        loop {
            for (view, request) in next(&state, &mut last) {
                crate::notify_window(&handle, view, request);
            }
        }
    });
}
