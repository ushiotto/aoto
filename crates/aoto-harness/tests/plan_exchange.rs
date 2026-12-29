//! 計画の受け渡し (`aoto_engine::exchange`) を、2 つのスレッドで使ったときの決まり (ロードマップ R09 / #24)。
//!
//! 制御側が音声スレッドよりずっと速く送り続けても、
//!
//! - 生きている値の数は、決まった上限を超えない。
//! - 音声スレッドが見る値は、新しくなる一方で、最後にはいちばん新しいものに切り替わる。
//! - どの値も、ちょうど 1 度、制御側のスレッドで解放される (音声スレッドでは 1 つも解放されない)。
//!   値ごとに数える (合計だけでは、2 度解放された値と、解放されなかった値が打ち消し合う)。
//! - 終わったあとに、解放されていない値が残らない。
//! - 受け手を捨てるのと同時に送っても、同じ: 行きの列に残った値は、`Sender` を捨てたときに制御側で解放される。
//!
//! スレッドを使うので、ここ (`aoto-harness`) に置く (`aoto-engine` はスレッドを起こせない)。
//! データ競合と解放の検査は `cargo +nightly miri test -p aoto-harness --test plan_exchange` でもできる
//! (Miri では、送る数を減らす)。

#![cfg(test)]

use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::Arc;
use std::thread::ThreadId;
use std::time::{Duration, Instant};

use aoto_engine::exchange::{exchange, Capacity};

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

/// 値ごとの、解放された回数と、作ったスレッド (制御側) ではないところで解放された回数。添字は値の番号。
struct Ledger {
    drops: Vec<AtomicUsize>,
    drops_elsewhere: Vec<AtomicUsize>,
}

impl Ledger {
    /// 番号が `1..=ids` の値のための台帳。
    fn new(ids: u64) -> Arc<Self> {
        let zeros = || (0..=ids).map(|_| AtomicUsize::new(0)).collect();
        Arc::new(Self {
            drops: zeros(),
            drops_elsewhere: zeros(),
        })
    }

    /// 解放された値の数。
    fn dropped(&self) -> usize {
        self.drops
            .iter()
            .filter(|drops| drops.load(Ordering::SeqCst) != 0)
            .count()
    }

    /// 番号が `1..=ids` のどの値も、ちょうど 1 度、制御側のスレッドで解放されたこと。
    fn assert_each_dropped_once_at_home(&self, ids: u64) {
        let count = usize::try_from(ids).expect("fits");
        for (id, drops) in self.drops.iter().enumerate().skip(1).take(count) {
            assert_eq!(
                drops.load(Ordering::SeqCst),
                1,
                "値 {id} が解放された回数 (どの値も、ちょうど 1 度)"
            );
        }
        self.assert_nothing_dropped_elsewhere();
    }

    fn assert_nothing_dropped_elsewhere(&self) {
        for (id, elsewhere) in self.drops_elsewhere.iter().enumerate() {
            assert_eq!(
                elsewhere.load(Ordering::SeqCst),
                0,
                "値 {id} が、制御側ではないスレッドで解放されました"
            );
        }
    }
}

/// 受け渡しで運ぶ値。どのスレッドで解放されたかを記録する。
struct Tracked {
    id: u64,
    home: ThreadId,
    ledger: Arc<Ledger>,
}

impl Drop for Tracked {
    fn drop(&mut self) {
        let id = usize::try_from(self.id).expect("fits");
        self.ledger.drops[id].fetch_add(1, Ordering::SeqCst);
        if std::thread::current().id() != self.home {
            self.ledger.drops_elsewhere[id].fetch_add(1, Ordering::SeqCst);
        }
    }
}

#[test]
fn an_update_storm_against_a_slow_consumer_stays_bounded_and_frees_on_the_control_thread() {
    let ledger = Ledger::new(PUBLISHES);
    let home = std::thread::current().id();
    let (mut sender, mut receiver) = exchange::<Tracked>(Capacity::of::<CAPACITY>());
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
        let alive = usize::try_from(id).expect("fits") - ledger.dropped();
        assert!(
            alive <= CAPACITY + 1,
            "{id} 個めを送ったところで、{alive} 個が生きています (上限 {})",
            CAPACITY + 1
        );
        assert!(sender.lent() <= CAPACITY);
        if id % 256 == 0 {
            ledger.assert_nothing_dropped_elsewhere();
        }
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
    assert_eq!(
        ledger.drops[usize::try_from(PUBLISHES).expect("fits")].load(Ordering::SeqCst),
        0,
        "音声スレッドが最後に使っていた値は、まだ解放されていないはず"
    );
    // 受け手がいなくなったあとの reclaim が、残りをすべて解放する。
    sender.reclaim();
    assert_eq!(sender.lent(), 0);
    drop(sender);
    ledger.assert_each_dropped_once_at_home(PUBLISHES);
}

/// 終わるとき: 音声の流れを止める (受け手を、音声スレッドの側で捨てる) のと同時に、制御側が送り続ける。
///
/// だれが解放するか:
///
/// - 受け手が持っていた値 (いまの値、取り出していない値) は、受け手が帰りの列に入れ、制御側の `reclaim` が解放する。
/// - 受け手がいなくなったあとの `send` の値は、その場 (制御側) で解放される。
/// - 受け手が最後に列を見たあと、口を捨て終わるまでのあいだに通った `send` の値は、行きの列に残る。
///   `reclaim` では拾えず、`Sender` を捨てたときに、そのスレッド (制御側) で解放される。
///
/// どの場合も、音声スレッドの側では 1 つも解放されず、`Sender` を捨てたあとには何も残らない。
#[test]
fn sending_while_the_receiver_goes_away_frees_everything_on_the_control_thread() {
    const ROUNDS: u64 = if cfg!(miri) { 20 } else { 2_000 };
    /// 1 回に送る数の上限。受け手がいなくなったら、あと少しだけ送ってやめる。
    const SENDS: u64 = if cfg!(miri) { 64 } else { 4_096 };
    let home = std::thread::current().id();
    for round in 0..ROUNDS {
        let ledger = Ledger::new(SENDS);
        let (mut sender, mut receiver) = exchange::<Tracked>(Capacity::of::<CAPACITY>());
        let started = Arc::new(AtomicBool::new(false));
        let gone = Arc::new(AtomicBool::new(false));
        let audio = std::thread::spawn({
            let (started, gone) = (Arc::clone(&started), Arc::clone(&gone));
            move || {
                while !started.load(Ordering::SeqCst) {
                    std::hint::spin_loop();
                }
                // 回ごとに、捨てる前のコールバックの数を変える (send のどこに当たるかを散らす)。
                for _ in 0..round % 7 {
                    receiver.latest();
                }
                drop(receiver);
                gone.store(true, Ordering::SeqCst);
            }
        });
        let mut sent = 0;
        let mut after_gone = 0;
        while sent < SENDS && after_gone < 4 {
            sent += 1;
            sender.send(Tracked {
                id: sent,
                home,
                ledger: Arc::clone(&ledger),
            });
            started.store(true, Ordering::SeqCst);
            after_gone += u64::from(gone.load(Ordering::SeqCst));
        }
        audio.join().expect("audio thread");
        // 受け手はもういない。回収できるものは、ここで全部戻る。
        sender.reclaim();
        assert!(!sender.is_waiting(), "受け手がいなければ、待ちは残らない");
        ledger.assert_nothing_dropped_elsewhere();
        // 行きの列に残った値 (受け手が見なかったもの) だけが、まだ生きている。数は、枠の数まで
        // (手元では、2,000 回のうち 800 回ほどで 1 つ以上残る)。
        let alive = usize::try_from(sent).expect("fits") - ledger.dropped();
        assert_eq!(alive, sender.lent(), "{round} 回め");
        assert!(alive <= CAPACITY, "{round} 回め: {alive} 個が残っています");
        drop(sender);
        ledger.assert_each_dropped_once_at_home(sent);
    }
}

/// ラックのあるプロジェクトを編集し続け、その計画を、鳴らしている別のスレッドへ送る。道の遅れをそろえる線も、つなぎのあいだの前の並びも、
/// 計画と一緒にスレッドをまたぐ。最後の編集まで届き、どのサンプルも有限で、鳴り続ける。
#[test]
fn plans_with_racks_cross_the_threads_while_they_sound() {
    use aoto_core::strategies::RackSeed;
    use aoto_core::{Command, DeviceKind, Generation, Host, HostRef, Session};
    use aoto_engine::plan::{Planner, RenderPlan};
    use aoto_engine::Engine;
    use aoto_pcm::Samples;

    const EDITS: usize = if cfg!(miri) { 4 } else { 400 };
    let insert = |track: HostRef, position, kind| Command::DeviceInsert {
        track,
        position,
        kind,
        chain: None,
    };
    let mut session = Session::demo();
    for command in [
        insert(1.into(), 2, DeviceKind::Limiter),
        insert(1.into(), 3, DeviceKind::Reverb),
        insert(Host::Master, 1, DeviceKind::Saturator),
        insert(Host::Master, 2, DeviceKind::Delay),
        Command::SceneLaunch { scene: 3.into() },
    ] {
        session.dispatch(&command).expect("edit");
    }
    let master = session.project().tracks.len();
    // 置く、外に挿す、中を抜く、また置く: Undo と Redo で、その間を行き来する。
    RackSeed::of(0, 0, &[1, 2, 0])
        .turned(&[3, 1])
        .place(&mut session)
        .expect("a rack");
    RackSeed::of(master, 0, &[1, 1])
        .turned(&[2])
        .place(&mut session)
        .expect("a rack");
    let removed = Command::DeviceRemove {
        track: 1.into(),
        device: 2.into(),
    };
    session.dispatch(&removed).expect("remove");
    let steps = 3;

    let (mut sender, mut receiver) = exchange::<RenderPlan>(Capacity::of::<CAPACITY>());
    let stop = Arc::new(AtomicBool::new(false));
    let audio = std::thread::spawn({
        let stop = Arc::clone(&stop);
        move || {
            let mut engine = Engine::new(48_000);
            let mut out = [0.0f32; 256];
            let (mut loud, mut plans) = (0usize, 0usize);
            while !stop.load(Ordering::SeqCst) {
                let Some(plan) = receiver.latest() else {
                    std::thread::yield_now();
                    continue;
                };
                engine.render(plan, &mut out);
                assert!(out.iter().all(|x| x.is_finite()));
                loud += usize::from(out.iter().any(|x| x.abs() > 1e-3));
                plans += 1;
            }
            (loud, plans)
        }
    });
    let mut planner = Planner::new(48_000);
    let mut sent = 0;
    for edit in 0..EDITS {
        let back = edit / steps % 2 == 0;
        let command = if back { Command::Undo } else { Command::Redo };
        session.dispatch(&command).expect("undo and redo");
        // 長い履歴の置き場が、返ってくるのを待つ。
        wait_until("計画を作れる", || {
            sender.reclaim();
            let (project, runtime) = (session.project(), session.runtime());
            let made = planner.plan_with(Generation::FIRST, project, runtime, &Samples::NONE);
            made.map(|plan| sent = sender.send(plan)).is_ok()
        });
    }
    wait_until("最後の計画に切り替わる", || {
        sender.reclaim();
        sender.acknowledged() == Some(sent)
    });
    stop.store(true, Ordering::SeqCst);
    let (loud, blocks) = audio.join().expect("audio thread");
    assert!(loud * 2 > blocks && blocks > 0, "{loud} of {blocks}");
}
