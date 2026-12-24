//! 計画の受け渡し (`aoto_engine::exchange`) を、2 つのスレッドで使ったときの決まり (ロードマップ R09 / #24)。
//!
//! 制御側が音声スレッドよりずっと速く送り続けても、
//!
//! - 生きている値の数は、決まった上限を超えない。
//! - 音声スレッドが見る値は、新しくなる一方で、最後にはいちばん新しいものに切り替わる。
//! - どの値も、ちょうど 1 度、制御側のスレッドで解放される (音声スレッドでは 1 つも解放されない)。
//! - 終わったあとに、解放されていない値が残らない。
//!
//! スレッドを使うので、ここ (`aoto-harness`) に置く (`aoto-engine` はスレッドを起こせない)。
//! データ競合と解放の検査は `cargo +nightly miri test -p aoto-harness --test plan_exchange` でもできる
//! (Miri では、送る数を減らす)。

#![cfg(test)]

use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::Arc;
use std::thread::ThreadId;
use std::time::{Duration, Instant};

use aoto_engine::exchange::exchange;

/// 送る数。
const PUBLISHES: u64 = if cfg!(miri) { 300 } else { 10_000 };
const CAPACITY: usize = 8;
/// 待つ上限。過ぎたら、止まったままにせずに失敗にする。
const PATIENCE: Duration = Duration::from_secs(if cfg!(miri) { 600 } else { 60 });

/// `done` が真を返すまで、繰り返し呼ぶ。[`PATIENCE`] を過ぎたら失敗。
fn wait_until(what: &str, mut done: impl FnMut() -> bool) {
    let started = Instant::now();
    while !done() {
        assert!(
            started.elapsed() < PATIENCE,
            "{what} まで待ちましたが、{PATIENCE:?} たっても進みません。\
             音声スレッドが値を返していないか (exchange::Receiver::latest)、制御側が待ちの値を送っていません (Sender::reclaim)"
        );
        std::thread::yield_now();
    }
}

#[derive(Default)]
struct Ledger {
    dropped: AtomicUsize,
    /// 作ったスレッド (制御側) ではないところで解放された数。
    dropped_elsewhere: AtomicUsize,
}

/// 受け渡しで運ぶ値。どのスレッドで解放されたかを記録する。
struct Tracked {
    id: u64,
    home: ThreadId,
    ledger: Arc<Ledger>,
}

impl Drop for Tracked {
    fn drop(&mut self) {
        self.ledger.dropped.fetch_add(1, Ordering::SeqCst);
        if std::thread::current().id() != self.home {
            self.ledger.dropped_elsewhere.fetch_add(1, Ordering::SeqCst);
        }
    }
}

#[test]
fn an_update_storm_against_a_slow_consumer_stays_bounded_and_frees_on_the_control_thread() {
    let ledger = Arc::new(Ledger::default());
    let home = std::thread::current().id();
    let (mut sender, mut receiver) = exchange::<Tracked>(CAPACITY);
    let stop = Arc::new(AtomicBool::new(false));
    let seen = Arc::new(AtomicU64::new(0));

    // 音声スレッドの役: ときどきしか来ないコールバック。見た値の番号が戻らないことを確かめる。
    let audio = std::thread::spawn({
        let (stop, seen) = (Arc::clone(&stop), Arc::clone(&seen));
        move || {
            let mut last = 0;
            let mut callbacks = 0u64;
            while !stop.load(Ordering::SeqCst) {
                if let Some(value) = receiver.latest() {
                    assert!(
                        value.id >= last,
                        "古い値に戻りました: {} -> {}",
                        last,
                        value.id
                    );
                    last = value.id;
                    seen.store(last, Ordering::SeqCst);
                }
                callbacks += 1;
                // 送る側より遅くする。
                for _ in 0..50 {
                    std::thread::yield_now();
                }
            }
            // 音の流れを止めるとき: 受け手をここ (音声スレッドの側) で捨てる。値は解放されずに、制御側へ戻る。
            drop(receiver);
            callbacks
        }
    });

    for id in 1..=PUBLISHES {
        let sequence = sender.send(Tracked {
            id,
            home,
            ledger: Arc::clone(&ledger),
        });
        assert_eq!(sequence, id);
        let alive = usize::try_from(id).expect("fits") - ledger.dropped.load(Ordering::SeqCst);
        assert!(
            alive <= CAPACITY + 1,
            "{id} 個めを送ったところで、{alive} 個が生きています (上限 {})",
            CAPACITY + 1
        );
        assert!(sender.lent() <= CAPACITY);
        assert_eq!(
            ledger.dropped_elsewhere.load(Ordering::SeqCst),
            0,
            "{id} 個めを送ったところで、制御側ではないスレッドで解放された値があります"
        );
        if let Some(acknowledged) = sender.acknowledged() {
            assert!(acknowledged <= id);
        }
    }

    // 送り終えたら、いちばん新しいものが勝つ: 待ちに残った値も、reclaim が送り、音声スレッドが切り替える。
    wait_until(
        "音声スレッドが最後の値に切り替える",
        || {
            sender.reclaim();
            sender.acknowledged() == Some(PUBLISHES)
        },
    );
    assert!(!sender.is_waiting());
    wait_until("音声スレッドが最後の値を見る", || {
        seen.load(Ordering::SeqCst) == PUBLISHES
    });

    stop.store(true, Ordering::SeqCst);
    let callbacks = audio.join().expect("audio thread");
    assert!(callbacks > 0);
    assert!(
        u64::try_from(ledger.dropped.load(Ordering::SeqCst)).expect("fits") < PUBLISHES,
        "音声スレッドが最後に使っていた値は、まだ解放されていないはず"
    );
    // 受け手がいなくなったあとの reclaim が、残りをすべて解放する。
    sender.reclaim();
    assert_eq!(sender.lent(), 0);
    drop(sender);
    assert_eq!(
        u64::try_from(ledger.dropped.load(Ordering::SeqCst)).expect("fits"),
        PUBLISHES,
        "どの値も、ちょうど 1 度解放される"
    );
    assert_eq!(
        ledger.dropped_elsewhere.load(Ordering::SeqCst),
        0,
        "制御側ではないスレッドで解放された値があります"
    );
}
