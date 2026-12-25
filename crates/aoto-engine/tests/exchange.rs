//! 受け渡し (`aoto_engine::exchange`) が守る性質。契約は、モジュール先頭のコメント。
//!
//! ここは 1 つのスレッドで、送る・受け取る・回収するの順を決めて確かめる。2 つのスレッドでの性質
//! (解放するスレッド、終わるときの競合) は `aoto-harness/tests/plan_exchange.rs`。
//!
//! 落ちたら、テストの期待値ではなく `exchange.rs` を直す: 値を解放するのは制御側 (`Sender`) だけ、
//! どの値も解放は 1 度、いちばん新しい値が必ず届く。

#![cfg(test)]

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use aoto_engine::exchange::{exchange, Capacity, CapacityTooSmall};

/// 値ごとの、解放された回数 (添字は値の番号)。合計だけでは、2 度解放された値と、解放されなかった値が打ち消し合う。
struct Ledger {
    drops: Vec<AtomicUsize>,
}

impl Ledger {
    /// 番号が `1..=ids` の値のための台帳。
    fn new(ids: u64) -> Arc<Self> {
        Arc::new(Self {
            drops: (0..=ids).map(|_| AtomicUsize::new(0)).collect(),
        })
    }

    fn value(self: &Arc<Self>, id: u64) -> Counted {
        Counted {
            id,
            ledger: Arc::clone(self),
        }
    }

    fn times_dropped(&self, id: u64) -> usize {
        self.drops[usize::try_from(id).expect("fits")].load(Ordering::SeqCst)
    }

    /// 解放された値の番号 (小さい順)。2 度解放された値があれば、ここで失敗する。
    fn dropped(&self) -> Vec<u64> {
        (0u64..)
            .zip(&self.drops)
            .filter_map(|(id, drops)| match drops.load(Ordering::SeqCst) {
                0 => None,
                1 => Some(id),
                times => panic!("値 {id} が {times} 回解放されました"),
            })
            .collect()
    }
}

/// 受け渡しで運ぶ値。
struct Counted {
    id: u64,
    ledger: Arc<Ledger>,
}

impl Drop for Counted {
    fn drop(&mut self) {
        self.ledger.drops[usize::try_from(self.id).expect("fits")].fetch_add(1, Ordering::SeqCst);
    }
}

/// 容量は 2 以上。1 つでは、いまの値が枠をふさいで、新しい値が永久に届かない。
#[test]
fn a_capacity_below_two_is_refused() {
    assert_eq!(Capacity::new(0), Err(CapacityTooSmall { asked: 0 }));
    assert_eq!(Capacity::new(1), Err(CapacityTooSmall { asked: 1 }));
    assert_eq!(Capacity::new(2), Ok(Capacity::MIN));
    assert_eq!(Capacity::of::<2>(), Capacity::MIN);
    assert_eq!(Capacity::new(16).map(Capacity::get), Ok(16));
    let message = CapacityTooSmall { asked: 1 }.to_string();
    assert!(message.contains("2 以上"), "{message}");
}

/// いちばん小さい容量でも、使っている値の次の値が届く (容量 1 では、ここで永久に 1 のままだった)。
#[test]
fn the_newest_value_arrives_at_the_minimum_capacity() {
    let ledger = Ledger::new(2);
    let (mut sender, mut receiver) = exchange(Capacity::MIN);
    sender.send(ledger.value(1));
    assert_eq!(receiver.latest().expect("value").id, 1);
    sender.send(ledger.value(2));
    let mut rounds = 0;
    while receiver.latest().expect("value").id != 2 {
        sender.reclaim();
        rounds += 1;
        assert!(
            rounds < 1_000,
            "{rounds} 回 reclaim と latest を繰り返しても、2 に切り替わりません"
        );
    }
    assert_eq!(sender.acknowledged(), Some(2));
    assert!(!sender.is_waiting());
    assert_eq!(sender.reclaim(), 1);
    assert_eq!(ledger.dropped(), [1]);
}

/// いちばん小さい容量で送り続けても、何回かのコールバックと回収で、最後の値に必ず切り替わる。
#[test]
fn a_long_run_at_the_minimum_capacity_always_reaches_the_last_value() {
    const SENDS: u64 = 500;
    let ledger = Ledger::new(SENDS);
    let (mut sender, mut receiver) = exchange(Capacity::MIN);
    for id in 1..=SENDS {
        sender.send(ledger.value(id));
        assert!(sender.lent() <= Capacity::MIN.get());
        // 送るたびにコールバックが来るとは限らない。
        if id % 3 == 0 {
            receiver.latest();
        }
        let alive = usize::try_from(id).expect("fits") - ledger.dropped().len();
        assert!(alive <= Capacity::MIN.get() + 1, "{alive} 個が生きています");
    }
    for _ in 0..3 {
        receiver.latest();
        sender.reclaim();
    }
    assert_eq!(receiver.latest().expect("value").id, SENDS);
    assert_eq!(sender.acknowledged(), Some(SENDS));
    sender.reclaim();
    assert_eq!(
        ledger.dropped(),
        (1..SENDS).collect::<Vec<u64>>(),
        "使っている 1 つだけが残る"
    );
}

/// 速く送っても、いちばん新しいものが勝つ。飛ばされた値は使われないまま戻り、制御側が解放する。
/// 生きている値は、`capacity + 1` 個を超えない。
#[test]
fn the_newest_value_wins_and_memory_stays_bounded() {
    const CAPACITY: usize = 4;
    let ledger = Ledger::new(1_000);
    let (mut sender, mut receiver) = exchange(Capacity::of::<CAPACITY>());
    assert!(receiver.latest().is_none());
    assert_eq!(sender.acknowledged(), None);

    // 行きの列に入るぶん。
    for id in 1..=3 {
        assert_eq!(sender.send(ledger.value(id)), id);
    }
    assert_eq!((sender.lent(), sender.is_waiting()), (3, false));
    assert_eq!(ledger.dropped(), []);
    assert_eq!(receiver.latest().expect("value").id, 3);
    assert_eq!(sender.acknowledged(), Some(3));
    // 飛ばされた 1 と 2 は、戻ってくるまで生きている。解放するのは reclaim。
    assert_eq!(ledger.dropped(), []);
    assert_eq!(sender.reclaim(), 2);
    assert_eq!(ledger.dropped(), [1, 2]);
    assert_eq!(sender.lent(), 1);

    // 音声スレッドが動かないあいだに、たくさん送る。
    for id in 4..=1_000 {
        sender.send(ledger.value(id));
        let alive = usize::try_from(id).expect("fits") - ledger.dropped().len();
        assert!(alive <= CAPACITY + 1, "{alive} 個が生きています");
        assert!(sender.lent() <= CAPACITY);
    }
    assert!(sender.is_waiting());
    // まだ切り替えていないので、前の値を使い続けている。
    assert_eq!(sender.acknowledged(), Some(3));
    assert_eq!(ledger.times_dropped(3), 0);

    // 次のコールバックは、届いているうちでいちばん新しいものに切り替える。待ちの値は、そのあとの reclaim が送る。
    let seen = receiver.latest().expect("value").id;
    assert_eq!(sender.acknowledged(), Some(seen));
    assert!(seen < 1_000);
    sender.reclaim();
    assert!(!sender.is_waiting());
    assert_eq!(receiver.latest().expect("value").id, 1_000);
    assert_eq!(sender.acknowledged(), Some(1_000));
    sender.reclaim();
    assert_eq!(
        ledger.dropped(),
        (1..1_000).collect::<Vec<u64>>(),
        "使っている 1 つだけが残る"
    );
    assert_eq!(sender.lent(), 1);
}

/// 前の値が制御側に戻る (解放できる) のは、音声スレッドが次の値に切り替えたあとだけ。
#[test]
fn a_value_comes_back_only_after_the_audio_side_switched_away_from_it() {
    let ledger = Ledger::new(2);
    let (mut sender, mut receiver) = exchange(Capacity::MIN);
    sender.send(ledger.value(1));
    assert_eq!(receiver.latest().expect("value").id, 1);
    for _ in 0..3 {
        // 使っている値は、何度 reclaim しても戻らない。
        assert_eq!(sender.reclaim(), 0);
        assert_eq!(receiver.latest().expect("value").id, 1);
    }
    sender.send(ledger.value(2));
    // 送っただけでは、まだ切り替わっていない。
    assert_eq!(sender.reclaim(), 0);
    assert_eq!(sender.acknowledged(), Some(1));
    assert_eq!(ledger.dropped(), []);
    assert_eq!(receiver.latest().expect("value").id, 2);
    assert_eq!(sender.acknowledged(), Some(2));
    assert_eq!(sender.reclaim(), 1);
    assert_eq!(ledger.dropped(), [1]);
}

/// 制御側が止まっているあいだ (send も reclaim も来ない)、音声スレッドは最後に届いた値を使い続け、何も捨てない。
/// 制御側が戻れば、待ちにあったいちばん新しい値が届く。
#[test]
fn reclaiming_resumes_after_the_control_side_was_stopped() {
    let ledger = Ledger::new(5);
    let (mut sender, mut receiver) = exchange(Capacity::MIN);
    sender.send(ledger.value(1));
    assert_eq!(receiver.latest().expect("value").id, 1);
    // 枠は、音声スレッドが使っている 1 と、次の 2 でいっぱい。3 と 4 は待ちに置かれ、3 は送られないまま制御側で解放される。
    for id in 2..=4 {
        sender.send(ledger.value(id));
    }
    assert!(sender.is_waiting());
    assert_eq!(ledger.dropped(), [3]);

    // 制御側が止まる。コールバックは来続ける: 届いていた 2 に切り替わり、そのまま使い続ける。
    for _ in 0..100 {
        assert_eq!(receiver.latest().expect("value").id, 2);
    }
    assert_eq!(sender.acknowledged(), Some(2));
    assert_eq!(ledger.dropped(), [3], "音声スレッドは、何も解放しない");
    assert_eq!(sender.lent(), 2, "1 は帰りの列で、回収を待っている");

    // 制御側が戻る: 回収が 1 を解放して、待ちの 4 を送る。次のコールバックが切り替える。
    assert_eq!(sender.reclaim(), 1);
    assert!(!sender.is_waiting());
    assert_eq!(ledger.dropped(), [1, 3]);
    assert_eq!(receiver.latest().expect("value").id, 4);
    assert_eq!(sender.acknowledged(), Some(4));
    // そのあとも、ふつうに続く。
    sender.send(ledger.value(5));
    assert_eq!(receiver.latest().expect("value").id, 5);
    assert_eq!(sender.reclaim(), 1);
    assert_eq!(ledger.dropped(), [1, 2, 3, 4]);
}

/// 終わるとき: 受け手を先に捨てれば、持っていた値はすべて制御側に戻る。そのあとの send は、その場で解放する。
#[test]
fn dropping_the_receiver_hands_everything_back() {
    let ledger = Ledger::new(4);
    let (mut sender, mut receiver) = exchange(Capacity::of::<4>());
    sender.send(ledger.value(1));
    receiver.latest();
    sender.send(ledger.value(2));
    sender.send(ledger.value(3));
    drop(receiver);
    assert_eq!(ledger.dropped(), [], "受け手は解放しない");
    assert_eq!(sender.reclaim(), 3);
    assert_eq!(ledger.dropped(), [1, 2, 3]);
    assert_eq!(sender.lent(), 0);
    sender.send(ledger.value(4));
    assert_eq!(ledger.dropped(), [1, 2, 3, 4]);
    assert!(!sender.is_waiting());
}

/// 終わるとき: どちらを先に捨てても、漏れない (どの値も、ちょうど 1 度解放される)。
#[test]
fn nothing_leaks_whichever_side_goes_first() {
    for sender_first in [false, true] {
        let ledger = Ledger::new(9);
        let (mut sender, mut receiver) = exchange(Capacity::of::<3>());
        for id in 1..=2 {
            sender.send(ledger.value(id));
        }
        receiver.latest();
        for id in 3..=9 {
            sender.send(ledger.value(id));
        }
        if sender_first {
            drop(sender);
            drop(receiver);
        } else {
            drop(receiver);
            drop(sender);
        }
        assert_eq!(
            ledger.dropped(),
            (1..=9).collect::<Vec<u64>>(),
            "sender_first = {sender_first}"
        );
    }
}

/// 音声スレッドが持っていたものを制御側へ返す口: 渡すのは 1 つ (2 つめは、捨てずに返る)。受け取った側が解放する。
/// 音声スレッドの口が捨てられたかどうかを、制御側が知れる。
#[test]
fn a_value_handed_back_is_freed_by_whoever_takes_it() {
    use aoto_engine::exchange::handback;

    let ledger = Ledger::new(2);
    let (mut giver, mut taker) = handback();
    assert!(taker.take().is_none());
    assert!(!taker.is_released());
    assert!(giver.give(ledger.value(0)).is_ok());
    // 2 つめは渡せない。捨てられずに、そのまま返ってくる。
    let refused = giver
        .give(ledger.value(1))
        .expect_err("the slot is received");
    assert_eq!(ledger.dropped(), Vec::<u64>::new());
    drop(giver);
    assert!(taker.is_released());
    assert_eq!(ledger.dropped(), Vec::<u64>::new());
    let received = taker.take().expect("the value");
    assert!(taker.take().is_none());
    drop(received);
    drop(refused);
    assert_eq!(ledger.times_dropped(0), 1);
    assert_eq!(ledger.times_dropped(1), 1);
}
