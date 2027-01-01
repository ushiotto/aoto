//! 少しずつ読む音 (#143) を読むスレッドと、出力の流れのあいだ。決まりは [`aoto_app::Reading`] にあり、ここは、錠とスレッドだけ。
//!
//! この錠は、`app` と `audio` の錠の内側で取ることがある。だから、**持ったまま読まない**: 答えないドライブで止まるのは、読むスレッドだけ。

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use aoto_app::Reading;

/// 曲が動いているとき、読むものがなくなってから、次に見るまで。ふつうは塊 4 つぶん (2.7 秒) 先まで頼まれているが、高くして速く読むクリップは、
/// 次の塊まで 0.04 秒しかないことがある。
const PAUSE: Duration = Duration::from_millis(5);

/// 止まっているか、少しずつ読む音が 1 つもないとき。始まるときも跳ぶときも、呼ばれる ([`LongSounds::wake`])。
const REST: Duration = Duration::from_millis(50);

/// 読み手が止まっていないかを見回る間。
pub const WATCH_INTERVAL: Duration = Duration::from_millis(250);

pub struct LongSounds {
    reading: Mutex<Reading>,
    /// 急ぐものができたか。休んでいるスレッドを起こす。
    rung: Mutex<bool>,
    bell: Condvar,
    /// 曲が動いているか。
    rolls: AtomicBool,
    began: Instant,
}

impl Default for LongSounds {
    fn default() -> Self {
        Self {
            reading: Mutex::default(),
            rung: Mutex::default(),
            bell: Condvar::new(),
            rolls: AtomicBool::new(false),
            began: Instant::now(),
        }
    }
}

impl LongSounds {
    pub fn reading(&self) -> MutexGuard<'_, Reading> {
        self.reading.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// 塊を 1 つ読む。返すのは、次に見るまでの間。諦められていて、代わりがいるなら `None`: このスレッドは、終わる。
    pub fn step(&self) -> Option<Duration> {
        let errand = {
            let mut reading = self.reading();
            let errand = reading.next(self.began.elapsed());
            let Some(errand) = errand else {
                let quiet = reading.is_idle() || !self.rolls.load(Ordering::Relaxed);
                return Some(if quiet { REST } else { PAUSE });
            };
            errand
        };
        let brought = errand.run();
        let goes_on = self.reading().take(brought, self.began.elapsed());
        goes_on.then_some(Duration::ZERO)
    }

    /// 読むスレッドの中身。
    pub fn read(&self) {
        while let Some(pause) = self.step() {
            if !pause.is_zero() {
                self.rest(pause);
            }
        }
    }

    /// `pause` だけ休む。呼ばれたら ([`LongSounds::wake`])、そこまで。見終わってから休むまでのあいだに呼ばれていたら、休まない。
    pub(super) fn rest(&self, pause: Duration) {
        let rung = self.rung.lock().unwrap_or_else(PoisonError::into_inner);
        let woken = self.bell.wait_timeout_while(rung, pause, |rung| !*rung);
        *woken.unwrap_or_else(PoisonError::into_inner).0 = false;
    }

    /// 休んでいるなら、すぐ見させる。待たない。`rolls` は、曲が動いているか。
    pub fn wake(&self, rolls: bool) {
        self.rolls.store(rolls, Ordering::Relaxed);
        *self.rung.lock().unwrap_or_else(PoisonError::into_inner) = true;
        self.bell.notify_all();
    }

    /// 見回る。返すのは、代わりのスレッドを起こすか。
    pub fn tend(&self) -> bool {
        self.reading().tend(self.began.elapsed())
    }
}
