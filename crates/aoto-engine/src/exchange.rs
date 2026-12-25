//! 制御側 (コマンドを実行するスレッド) と音声スレッドのあいだの受け渡し。
//!
//! 制御側は新しい値 (アプリでは [`crate::plan::RenderPlan`]) を [`Sender::send`] で渡し、音声スレッドは
//! コールバックの先頭で [`Receiver::latest`] を呼んで、いちばん新しいものを借りる。使い終わった値は
//! 音声スレッドから制御側に戻り、制御側が解放する。
//!
//! ```text
//!  制御側 (Sender)                                          音声スレッド (Receiver)
//!
//!  send(値) ──▶ 待ち (1 つ) ──▶ [ 行きの列: capacity 個 ] ──▶ latest(): 全部取り出し、
//!                 │                                             いちばん新しいものを「いまの値」にする
//!                 └ 新しいものが来たら、ここで解放                  │  ① 切り替えた番号を書く (acknowledged)
//!                                                               ▼  ② 古いものを帰りの列へ
//!  reclaim() ◀──────────────── [ 帰りの列: capacity 個 ] ◀──────┘
//!    └ ここで解放 (制御側のスレッド)
//! ```
//!
//! # 決まり
//!
//! - **音声スレッドは、待たず、確保せず、解放しない。** [`Receiver::latest`] がするのは、2 本の列 (どちらも
//!   送り手 1 人・受け手 1 人の、ロックのない輪) からの出し入れだけで、1 回の仕事は `capacity` に比例する数で終わる。
//!   値を捨てることは決してない: いらなくなった値は、帰りの列に入るまで手もとに持つ。
//! - **いちばん新しいものが勝つ。** コールバックより速く `send` しても、音声スレッドは届いているものをすべて取り出して、
//!   最後のものだけを使う。飛ばされた値は、1 度も使われないまま帰りの列に入る。
//! - **行きの列がいっぱいのとき。** 音声スレッドの手もとにある値 (行きの列、いまの値、帰りの列) は、合わせて `capacity` 個まで。
//!   それを超える `send` は、値を制御側の「待ち」に 1 つだけ置く。待ちがすでにあれば、古いほうをその場で解放する
//!   (音声スレッドには 1 度も渡っていない)。待ちは、次の `send` か [`Sender::reclaim`] が、枠が空きしだい送る。
//!   だから、どれだけ速く送っても、生きている値は `capacity + 1` 個を超えない。
//! - **切り替えの確認。** `send` は値に通し番号をつける (1 から)。音声スレッドは、ある値に切り替えるたびに、
//!   その番号を先に書いてから ([`Sender::acknowledged`])、前の値を帰りの列に入れる。
//!   だから、制御側が前の値を手にする (解放できる) のは、音声スレッドが次の値に切り替えたと分かったあとだけ。
//! - **終わるとき。** [`Receiver`] を捨てると (音声の流れを止めて、コールバックごと捨てるとき。コールバックの中ではない)、
//!   持っている値をすべて帰りの列に入れる。そのあとの `reclaim` (か [`Sender`] を捨てること) が、制御側で解放する。
//!   受け手がいなくなったあとの `send` は、値をその場で解放する。
//!   [`Sender`] を先に捨てた場合だけは、残った値は `Receiver` を捨てるスレッドが解放する (もう返す相手がいない)。
//!   `Receiver` を捨てている最中に `send` が通ると、その値は行きの列に残ることがある (受け手は、もう取り出さない)。
//!   `reclaim` では拾えず ([`Sender::lent`] に数えられたまま)、[`Sender`] を捨てたときに、そのスレッドで解放される。
//!   だから、音声の流れを止めてやり直すときは、`Sender` も捨てて、新しい対を作る。
//! - **容量は 2 以上** ([`Capacity`])。1 つでは、いまの値が枠をふさいで、新しい値が永久に届かない。
//!
//! 列は `rtrb` (送り手 1 人・受け手 1 人の輪。出し入れは待たない)。このモジュール自身は `unsafe` もロックも持たない。
//!
//! # 音声スレッドが持っていたものを、制御側へ返す
//!
//! 音声の流れを止めるとき、コールバックが持っていたもの (エンジン、[`Receiver`]) を、どのスレッドが解放するかは、
//! デバイスの層しだいになる (コールバックを壊すスレッドが解放する)。それを制御側に決めさせるのが [`handback`]:
//! 音声スレッドは、持っていたものを [`Giver::give`] で渡す (待たず、確保せず、解放しない)。制御側は
//! [`Taker::take`] で受け取って、自分で解放する。

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use rtrb::{Consumer, Producer, PushError, RingBuffer};

/// 通し番号つきの値。
struct Sent<T> {
    sequence: u64,
    value: T,
}

/// 音声スレッドの手もとに同時に置ける値の数。[`Capacity::MIN`] 以上。
///
/// 1 つでは足りない: 音声スレッドがいまの値を使っているあいだ、その 1 枠がふさがったままになり、
/// 次の値を送れない。次の値が届かなければ、いまの値は返ってこない。だから、新しい値が永久に届かなくなる。
/// 2 つあれば、いまの値のほかに次の値を 1 つ送れて、切り替えたあとに前の値が返る。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Capacity(usize);

impl Capacity {
    /// いちばん小さい数 (いまの値と、次の値)。
    pub const MIN: Self = Self(2);

    /// # Errors
    ///
    /// `count` が [`Capacity::MIN`] より小さいとき。
    pub const fn new(count: usize) -> Result<Self, CapacityTooSmall> {
        if count < Self::MIN.0 {
            Err(CapacityTooSmall { asked: count })
        } else {
            Ok(Self(count))
        }
    }

    /// 決まった数 `N`。[`Capacity::MIN`] より小さければ、コンパイルが通らない。
    #[must_use]
    pub const fn of<const N: usize>() -> Self {
        const {
            assert!(
                N >= Capacity::MIN.0,
                "exchange の容量は 2 以上にしてください (1 つでは、新しい値が永久に届きません)"
            );
        }
        Self(N)
    }

    #[must_use]
    pub const fn get(self) -> usize {
        self.0
    }
}

/// [`Capacity::new`] に、小さすぎる数を渡した。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CapacityTooSmall {
    pub asked: usize,
}

impl std::fmt::Display for CapacityTooSmall {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "exchange の容量 {} は小さすぎます。{} 以上にしてください (いまの値と、次の値のぶん)",
            self.asked,
            Capacity::MIN.0
        )
    }
}

impl std::error::Error for CapacityTooSmall {}

/// 受け渡しの口を作る。音声スレッドの手もとに同時に置ける値は `capacity` 個まで。
#[must_use]
pub fn exchange<T>(capacity: Capacity) -> (Sender<T>, Receiver<T>) {
    let capacity = capacity.get();
    let (outgoing, incoming) = RingBuffer::new(capacity);
    let (returning, returned) = RingBuffer::new(capacity);
    let acknowledged = Arc::new(AtomicU64::new(0));
    (
        Sender {
            outgoing,
            returned,
            acknowledged: Arc::clone(&acknowledged),
            waiting: None,
            sequence: 0,
            lent: 0,
            capacity,
        },
        Receiver {
            incoming,
            returning,
            acknowledged,
            current: None,
            outbox: None,
            capacity,
        },
    )
}

/// 制御側の口。値を送り、戻ってきた値を解放する。
pub struct Sender<T> {
    outgoing: Producer<Sent<T>>,
    returned: Consumer<Sent<T>>,
    acknowledged: Arc<AtomicU64>,
    /// 行きの列に入れられなかった、いちばん新しい値。
    waiting: Option<Sent<T>>,
    /// 最後につけた通し番号。
    sequence: u64,
    /// 音声スレッドの手もとにある値の数 (送った数 − 戻ってきた数)。
    lent: usize,
    capacity: usize,
}

impl<T> Sender<T> {
    /// `value` を音声スレッドに渡す。待たない。返すのは、この値の通し番号。
    ///
    /// 戻ってきている値は、ここで解放する。枠が空いていなければ、`value` は待ちに置かれ、
    /// 先に待っていた値は (使われないまま) ここで解放される。
    pub fn send(&mut self, value: T) -> u64 {
        self.sequence += 1;
        self.reclaim_returned();
        self.waiting = Some(Sent {
            sequence: self.sequence,
            value,
        });
        self.forward();
        self.sequence
    }

    /// 戻ってきている値を解放し、待ちがあれば送る。返すのは、解放した数。
    ///
    /// `send` も同じことをするが、次の `send` がいつ来るか分からないので、ときどき呼ぶ
    /// (呼ばないと、待ちの値が届かず、最後に使われた値が解放されないままになる)。
    pub fn reclaim(&mut self) -> usize {
        let reclaimed = self.reclaim_returned();
        self.forward();
        reclaimed
    }

    /// 音声スレッドが最後に切り替えた値の通し番号。まだ何にも切り替えていなければ `None`。
    #[must_use]
    pub fn acknowledged(&self) -> Option<u64> {
        Some(self.acknowledged.load(Ordering::Acquire)).filter(|sequence| *sequence != 0)
    }

    /// 送っていない値が待ちにあるか。
    #[must_use]
    pub const fn is_waiting(&self) -> bool {
        self.waiting.is_some()
    }

    /// 音声スレッドの手もとにある値の数 (行きの列、いまの値、帰りの列の合計)。`capacity` を超えない。
    #[must_use]
    pub const fn lent(&self) -> usize {
        self.lent
    }

    fn reclaim_returned(&mut self) -> usize {
        let mut reclaimed = 0;
        while let Ok(sent) = self.returned.pop() {
            self.lent = self.lent.saturating_sub(1);
            reclaimed += 1;
            drop(sent);
        }
        reclaimed
    }

    /// 待ちの値を、枠があれば行きの列に入れる。受け手がもういなければ、ここで解放する。
    fn forward(&mut self) {
        if self.outgoing.is_abandoned() {
            self.waiting = None;
            return;
        }
        if self.lent >= self.capacity {
            return;
        }
        let Some(sent) = self.waiting.take() else {
            return;
        };
        match self.outgoing.push(sent) {
            Ok(()) => self.lent += 1,
            Err(PushError::Full(sent)) => self.waiting = Some(sent),
        }
    }
}

impl<T> Drop for Sender<T> {
    /// 戻ってきている値を、ここ (制御側) で解放する。
    fn drop(&mut self) {
        self.reclaim_returned();
    }
}

/// 音声スレッドの口。いちばん新しい値を借りる。
pub struct Receiver<T> {
    incoming: Consumer<Sent<T>>,
    returning: Producer<Sent<T>>,
    acknowledged: Arc<AtomicU64>,
    /// いま使っている値。
    current: Option<Sent<T>>,
    /// 使い終わって、帰りの列に入るのを待っている値。
    outbox: Option<Sent<T>>,
    capacity: usize,
}

impl<T> Receiver<T> {
    /// 届いている値のうち、いちばん新しいもの。まだ 1 つも届いていなければ `None`。
    ///
    /// コールバックの先頭で 1 度呼ぶ。待たず、確保せず、解放しない。
    /// 新しい値に切り替えたら、その通し番号を書いてから、前の値を帰りの列に入れる。
    pub fn latest(&mut self) -> Option<&T> {
        // 1 回のコールバックでする仕事に上限をつける (送る側が同時に送り続けても、ここを回り続けない)。
        for _ in 0..self.capacity {
            // 前の値を返せるまでは、次を受け取らない (手もとに置ける「返すもの」は 1 つ)。
            if !self.flush() {
                break;
            }
            let Ok(next) = self.incoming.pop() else {
                break;
            };
            self.acknowledged.store(next.sequence, Ordering::Release);
            self.outbox = self.current.replace(next);
        }
        self.flush();
        self.current.as_ref().map(|sent| &sent.value)
    }

    /// 返すものを帰りの列に入れる。手もとに残らなければ真。
    fn flush(&mut self) -> bool {
        let Some(sent) = self.outbox.take() else {
            return true;
        };
        match self.returning.push(sent) {
            Ok(()) => true,
            Err(PushError::Full(sent)) => {
                self.outbox = Some(sent);
                false
            }
        }
    }
}

impl<T> Drop for Receiver<T> {
    /// 持っている値をすべて帰りの列に入れる (制御側が解放する)。
    /// 帰りの列には必ず入る: 手もとの値は、帰りの列の中身と合わせて `capacity` 個まで。
    fn drop(&mut self) {
        self.flush();
        self.outbox = self.current.take();
        self.flush();
        while let Ok(sent) = self.incoming.pop() {
            self.outbox = Some(sent);
            self.flush();
        }
    }
}

/// 音声スレッドが持っていたものを 1 つ、制御側へ返す口を作る ([`Giver`] が渡し、[`Taker`] が受け取る)。
#[must_use]
pub fn handback<T>() -> (Giver<T>, Taker<T>) {
    let (giving, taking) = RingBuffer::new(1);
    (Giver { giving }, Taker { taking })
}

/// [`handback`] の、音声スレッドの口。
pub struct Giver<T> {
    giving: Producer<T>,
}

impl<T> Giver<T> {
    /// `value` を制御側へ渡す。待たず、確保せず、解放しない (値を、前もって確保してある 1 つぶんの枠へ移すだけ)。
    ///
    /// 渡せるのは 1 つ。2 つめ (前のものを、まだ制御側が受け取っていない) は渡せず、そのまま返る
    /// (ここで捨てると、音声スレッドで解放が起きる。呼ぶ側が持ち続ける)。
    ///
    /// # Errors
    ///
    /// 枠がふさがっているとき。`value` が、そのまま返る。
    pub fn give(&mut self, value: T) -> Result<(), T> {
        self.giving
            .push(value)
            .map_err(|PushError::Full(value)| value)
    }
}

/// [`handback`] の、制御側の口。
pub struct Taker<T> {
    taking: Consumer<T>,
}

impl<T> Taker<T> {
    /// 渡されたものを受け取る。まだ渡されていなければ `None`。
    pub fn take(&mut self) -> Option<T> {
        self.taking.pop().ok()
    }

    /// 音声スレッドの口 ([`Giver`]) が、もう捨てられたか。真なら、このあと [`Taker`] を捨てるスレッドが、枠を解放する
    /// (偽のうちに捨てると、枠を解放するのは、あとで [`Giver`] を捨てるスレッドになる)。
    #[must_use]
    pub fn is_released(&self) -> bool {
        self.taking.is_abandoned()
    }
}
