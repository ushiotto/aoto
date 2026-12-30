//! 背景の仕事の 1 回ぶんが panic したのを受け止めて、次の 1 回へ進ませる。

use std::cell::Cell;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::Once;

use crate::report;

thread_local! {
    /// このスレッドの次の panic を、標準エラーに書かないか。
    static HUSHED: Cell<bool> = const { Cell::new(false) };
}

/// 背景の仕事 1 本が、これまでに panic した回数。
pub struct Falls {
    name: String,
    count: u64,
}

impl Falls {
    pub fn of(name: &str) -> Self {
        Self {
            name: name.to_owned(),
            count: 0,
        }
    }

    /// `step` を 1 度進める。panic したら、受け止めて知らせる。返すのは、終わりまで進んだか。
    ///
    /// 毎回 panic する仕事が標準エラーを埋めないように、書くのは 1・2・4・8… 回めだけ (panic そのものの文も)。
    ///
    /// 受け止めたあとも、同じ `App` で続ける: 錠は、panic したスレッドのあとも、ほかのスレッドが取って進んでいる
    /// ([`crate::state::AppState::app`])。
    pub fn guard(&mut self, step: impl FnOnce()) -> bool {
        let next = self.count.saturating_add(1);
        HUSHED.set(!is_told(next));
        let done = catch_unwind(AssertUnwindSafe(step)).is_ok();
        HUSHED.set(false);
        if !done {
            self.count = next;
            if is_told(next) {
                report(format_args!(
                    "{} panicked (time {next}) and went on",
                    self.name
                ));
            }
        }
        done
    }

    #[cfg(test)]
    pub const fn count(&self) -> u64 {
        self.count
    }
}

/// `count` 回めの panic を知らせるか。
pub const fn is_told(count: u64) -> bool {
    count.is_power_of_two()
}

/// 知らせない回の panic の文を、書かせないようにする。ほかのスレッドの panic は、前のとおり書かれる。
pub fn hush_the_repeated() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        let usual = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            if !HUSHED.get() {
                usual(info);
            }
        }));
    });
}
