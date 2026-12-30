//! MIDI の割り当てを当てるスレッドと、機器のコールバックのあいだ。
//!
//! 決めごと (どれを受け取り、何を実行するか) は、すべて [`aoto_app::surface`] にある。ここにあるのは、錠と、起こし方だけ:
//!
//! - 機器のコールバックは [`Deck::receive`] を呼ぶ。取るのは [`Deck`] の錠だけで、`App` を待たない: 編集の実行中も、
//!   デバイスを開き直しているあいだも、すぐに返る。
//! - 当てるスレッド ([`keep_playing`]) は、押したらすぐ、値だけなら [`VALUES_EVERY`] に 1 度起きて、届いた順に当てる
//!   ([`AppState::play_deck`])。1 度に `App` を持つのは、[`STEPS_AT_ONCE`] 個を当てるあいだだけ: たくさんたまっても、画面と CLI の
//!   依頼は、あいだに入れる。
//! - 通った依頼は、画面の外から来た依頼として、起きた順に画面に知らせる (CLI の依頼と同じ `external_change`)。知らせは曲の写しを
//!   持つので、[`MAX_NOTICES`] 個たまったら、知らせ終わるまで続きを当てない。
//!
//! 錠の順番は `App` → [`Operator`] → [`Deck`]、`midi::Controller` → [`Deck`]。[`Deck`] を持ったまま、ほかの錠は取らない。

use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use aoto_app::surface::{Due, Input, Operator, Portion, Surface};
use aoto_app::{App, Withheld};
use aoto_core::MidiMessage;
use aoto_ipc::{Numbered, Request};
use tauri::Manager;

use crate::{AppState, Held};

/// 値を当てる間隔。画面の 1 コマぶん: これより細かくしても、見えず、エンジンが値をならすので聞こえもしない。
pub const VALUES_EVERY: Duration = Duration::from_millis(16);
/// `App` を 1 度持つあいだに当てる数。1 つが、多くても依頼 1 つ。
pub const STEPS_AT_ONCE: usize = 4;
/// 画面に知らせるのを待てる依頼の数。
pub const MAX_NOTICES: usize = 64;
/// 続きを当てる前に、`App` を待っているほかのスレッドに譲る時間。錠は公平ではないので、放すだけでは、すぐに取り返してしまう。
const REST: Duration = Duration::from_micros(200);

#[derive(Default)]
struct Inside {
    surface: Surface,
    /// 当てた依頼のうち、まだ画面に知らせていないもの。
    done: Vec<(Withheld<Numbered>, Request)>,
}

/// 届いたものの置き場 ([`Surface`]) と、当てるスレッドを起こす合図。
pub struct Deck {
    inside: Mutex<Inside>,
    wake: Condvar,
    started: Instant,
}

impl Default for Deck {
    fn default() -> Self {
        Self {
            inside: Mutex::default(),
            wake: Condvar::new(),
            started: Instant::now(),
        }
    }
}

impl Deck {
    fn inside(&self) -> MutexGuard<'_, Inside> {
        self.inside.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// 届いた時刻を数える時計 (ナノ秒)。
    fn now(&self) -> u64 {
        u64::try_from(self.started.elapsed().as_nanos()).unwrap_or(u64::MAX)
    }

    /// 届いたメッセージを渡す ([`Surface::receive`])。真なら、弾いた音にはしない。
    pub fn receive(&self, input: &Input, at: Option<u64>, message: MidiMessage) -> bool {
        let now = self.now();
        let mut inside = self.inside();
        let taken = inside.surface.receive(input, at, now, message);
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

    /// まだ画面に知らせていない、当てた依頼。`App` を持ったまま呼ばない。
    pub fn take_done(&self) -> Vec<(Numbered, Request)> {
        let done = std::mem::take(&mut self.inside().done);
        let done = done.into_iter();
        done.map(|(view, request)| (view.as_news(), request))
            .collect()
    }
}

/// 当てる側。`App` を持ってから取る。
#[derive(Default)]
pub struct Hand {
    operator: Mutex<Operator>,
}

/// 当て終えたこと。
#[must_use = "通らなかった理由を、錠を放してから知らせる"]
pub struct Applied {
    /// 続きを当ててよいか。
    room: bool,
    failed: Vec<aoto_app::Error>,
}

impl Applied {
    /// 通らなかった理由を知らせて、続きを当ててよいかを返す。`App` の錠を放してから呼ぶ。
    pub fn told(self) -> bool {
        for error in self.failed {
            crate::report(format_args!("a MIDI mapping did nothing: {error}"));
        }
        self.room
    }
}

impl AppState {
    /// たまったものを、いまの文書に当てる。通った依頼は、画面に知らせるまで [`Deck`] に残る。知らせがたまりすぎたら、残りは
    /// 当てるスレッドが続ける。
    pub fn play_deck(&self) {
        // 当てているあいだに届いたものは、次に起きたときに。続けて届くつまみに、ずっと付き合わない。
        let mut left = self.deck.with(|surface| surface.len());
        while left > 0 && self.play_some(left.min(STEPS_AT_ONCE)) {
            left = left.saturating_sub(STEPS_AT_ONCE);
            std::thread::sleep(REST);
        }
    }

    /// `App` を 1 度持って、`steps` 個までを当てる。まだ当ててよければ真。
    fn play_some(&self, steps: usize) -> bool {
        let mut app = self.app();
        let ran = self.apply(&mut app, |surface, app, now| {
            Some(surface.take(app, steps, now))
        });
        drop(app);
        ran.is_none_or(Applied::told)
    }

    /// 再生位置を動かす依頼 `request` を実行する前に、もう届いているつまみの動きを当てる ([`App::after_moves`])。当てたなら、`request` の
    /// 代わりに実行するものを返す。届くのを待つことはない。
    pub fn play_before(&self, app: &mut Held, request: &Request) -> Option<(Request, Applied)> {
        let after = app.after_moves(request)?;
        let applied = self.apply(app, Surface::take_turn)?;
        Some((after, applied))
    }

    /// `take` が取り出したものを、`app` に当てる。
    fn apply(
        &self,
        app: &mut Held,
        take: impl for<'a> FnOnce(&mut Surface, &'a mut App, u64) -> Option<Portion<'a>>,
    ) -> Option<Applied> {
        let mut operator = self
            .hand
            .operator
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let now = self.deck.now();
        let portion = self.deck.with(|surface| take(surface, app, now))?;
        let ran = operator.run(portion);
        // `app` を放す前に、当てた順に番号を付ける。
        let done = app.number(ran.done);
        let room = {
            let mut inside = self.deck.inside();
            inside.surface.settle(&operator);
            inside.done.extend(done);
            inside.done.len() < MAX_NOTICES
        };
        self.deck.wake.notify_one();
        Some(Applied {
            room,
            failed: ran.failed,
        })
    }
}

/// 当てるものができるまで待って、当てて、画面に知らせるものを返す。`last` は、前に当てたとき。
pub fn next(state: &AppState, last: &mut Instant) -> Vec<(Numbered, Request)> {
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
