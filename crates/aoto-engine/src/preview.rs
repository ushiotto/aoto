//! 取り込む前に聞く音 (試し聞き) の声。曲のものではない: 計画にも、書き出しにも、録音にも、マスターのメーターにも入らず、
//! アプリの出力のコールバックが、エンジンの出力のあとで足す ([`Stage::mix`])。
//!
//! ```text
//!  読む側    Feeder::pour ─▶ [ 音の列 (2 秒) ] ─┐
//!  制御側    Booth::play ──▶ [ 頼みの列 ] ──────┴▶ Stage::mix  出力のコールバック
//!            Booth::stop ──▶ 鳴らしてよい番号 ───▶
//!            Dial::set_level ─▶ 音ごとの大きさ ──▶
//!            Booth::reclaim ◀── [ 帰りの列 ] ◀──── 終わったもの (解放は制御側)
//! ```
//!
//! [`Stage::mix`] は、待たず、確保せず、解放せず、I/O をしない。鳴らすものがなければ、出力に触らない。
//!
//! # どの列を、いつ読むか
//!
//! 声は 1 つ。鳴っている声がまだ鳴ってよいかは、呼ばれるたびに、頭で 1 度見る。
//!
//! 1. 鳴っている声の番号がまだよければ、その声の列だけを読む。
//! 2. よくなければ (別の音・停止・別の文書)、[`FALL`] で下げきる。そのあいだも読むのは、その声の列だけ。頼みの列は見ない。
//! 3. 声が終わったら、帰りの列へ入れ、頼みの列の先頭を見る。番号の古いものは、1 フレームも鳴らさずに帰りの列へ移す。よい番号のものは、
//!    **そのフレームから**鳴らす。その文書の計画がまだ届いていなければ、列に置いたまま待つ。
//!
//! だから、下げている途中に何度頼まれても、下げ直さない。1 度のコールバックのあいだに 3 度頼まれたら、鳴るのは最後の 1 つだけ。
//!
//! 番号は増えるだけで、使い回さない。止めるのは番号を替えるだけなので、読む側が止まっていても、必ず止まる。
//!
//! 頼みの列では、先頭を見てから、いまの番号を読む。逆だと、読んだあとに入った新しい頼みを、古いものとして捨てる。止めるのが
//! 間に合う境は、その番号を読むところ: それより前なら、1 フレームも鳴らない。あとなら、鳴り始めたすぐあとに止めたのと同じで、
//! 次に呼ばれたときから下げる。1 度の呼び出しで取り出すのは [`LENT`] 個まで:
//! 制御側がどれだけ速く入れ直しても、コールバックは終わる。
//!
//! # 音が足りないとき
//!
//! 残りが下げきるのに要る長さになったら、その残りで下げきって黙り、1 度を [`Look::gaps`] に数える。[`READY`] ぶんたまったら、続きから鳴らす。
//! 終わりまで入った音は、残りがどれだけ短くても鳴らしきる。
//!
//! # 0 dBFS を超えて鳴らない
//!
//! **許し (`over`) のない音は、どのフレームも、大きさを掛けたあとで 0 dBFS を超えない。** 判断するのは、列へ入れる前に値を見ている
//! 読む側 ([`Feeder::pour`]) と、大きさを変えようとする制御側 ([`Dial::set_level`])。声は判断せず、値も曲げない: 掛けて足し、
//! ピークと超えた数を数えるだけ ([`Look`])。
//!
//! そのために、大きさは音ごとに持つ ([`Limits`])。次の音の大きさは、下げている前の音には届かない。そして、判断に使う大きさは、
//! 頼んだ値ではなく、**声がこのあと使いうる、いちばん大きい値** (天井)。
//!
//! - 上げるときは、もう見た値のどれも超えないと確かめてから、天井と一緒に上げる。超えるなら、断って、何も変えない。
//! - 下げるときは、天井を残す。声が新しい大きさに移りきったと言ってきたら ([`Limits::reached`])、天井も下げる。それまでに来た、
//!   新しい大きさなら鳴らせるが天井では超える値は、列に入れずに待つ。
//! - 読む側と制御側が同時でも、片方は必ずもう片方を見る: 読む側はピークを書いてから天井を読み、制御側は天井を書いてからピークを
//!   読む (どちらも `SeqCst`)。
//!
//! 読む側で掛けてから列に入れる形にはしない: 列には 2 秒ぶん入っているので、大きさを変えても、聞こえるのがそれだけ遅れる。直すには
//! 列の中のフレームごとに掛けた値を覚えて割り戻すことになり、判断した値と鳴る値が、また 2 つになる。
//!
//! # 曲の境界を待つ
//!
//! 頼みに格子が付いていれば ([`Booth::play_on`])、声は、鳴らせるだけたまってから、次の境界を待つ ([`Stage::awaits`])。境界がどのフレームに
//! 来るかを知っているのはエンジンで ([`crate::boundary`])、コールバックが両方をつなぐ。待っているあいだに止めれば、1 フレームも鳴らない。
//!
//! 待っている声をやめさせたい制御側 ([`Booth::withdraw`]) と、鳴り始める声は、同じ番号を 1 度の比較と交換で取り合う: 声は [`BEGUN`] を付け、
//! 制御側は 0 にする。勝つのはどちらか 1 つなので、鳴り始めた音を、まだ待っていると思って切ることはない。
//!
//! 黙っているあいだは、大きさは移らずに、すぐ替わる: 移っていくところが、聞こえない。

use std::sync::atomic::{AtomicU32, AtomicU64, AtomicU8, Ordering};
use std::sync::Arc;

use aoto_core::{Beats, Generation, SampleRate};
use rtrb::{Consumer, Producer, RingBuffer};

use crate::boundary::Call;
use crate::chain::db_to_gain;
use crate::to_sample;

mod shift;

pub use shift::Shift;

/// 音の列の長さ (秒)。
const HELD: u32 = 2;
/// 鳴り始めに上げる長さ (1 秒の、これ分の 1)。打音の頭を削らないように、短い。
const RISE: u32 = 1_000;
/// 下げきる長さと、大きさを替える長さ (1 秒の、これ分の 1)。
const FALL: u32 = 200;
/// 鳴り始めるのに、たまっているべき長さ (1 秒の、これ分の 1)。
const READY: u32 = 20;
/// 制御側へまだ戻っていない音の数の上限。頼みの列も帰りの列もこの大きさなので、コールバックが返せなくなることはない。
pub const LENT: usize = 4;

/// 大きさ (dB)。ファイルより大きくはしない。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Level(f64);

impl Level {
    pub(crate) const MIN_DB: f64 = -70.0;
    pub(crate) const MAX_DB: f64 = 0.0;
    pub const DEFAULT: Self = Self(-12.0);

    /// 範囲の外か、数でなければ `None`。
    #[must_use]
    pub fn new(db: f64) -> Option<Self> {
        (Self::MIN_DB..=Self::MAX_DB)
            .contains(&db)
            .then_some(Self(db))
    }

    #[must_use]
    pub const fn db(self) -> f64 {
        self.0
    }

    /// 倍率。丸めで大きくしない: ちょうど 0 dBFS になる音を、超えると言わないように。
    fn gain(self) -> f32 {
        let exact = db_to_gain(self.0);
        let gain = to_sample(exact);
        if f64::from(gain) > exact {
            gain.next_down()
        } else {
            gain
        }
    }
}

impl Default for Level {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// 音 1 つの、いまの段階。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Phase {
    /// まだ鳴り始めていないか、足りなくて黙っている。
    Waiting = 0,
    Playing = 1,
    /// 終わった。鳴らずに終わったものは [`Look::frames`] が 0。
    Over = 2,
}

/// 音 1 つについて、コールバックが書き、制御側が読む数。大きさを掛ける前の、ファイルの値のこと。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Look {
    pub phase: Phase,
    /// 列から読んだフレーム数。
    pub frames: u64,
    /// ここまでのピーク (1.0 が 0 dBFS)。
    pub peak: f32,
    /// 0 dBFS を超えた値の数。
    pub over: u64,
    /// 足りずに黙った回数。
    pub gaps: u32,
}

#[derive(Debug, Default)]
struct Notes {
    phase: AtomicU8,
    frames: AtomicU64,
    peak: AtomicU32,
    over: AtomicU64,
    gaps: AtomicU32,
    /// 待っている境界の拍 (tick)。分からなければ [`NOWHERE`]。
    due: AtomicU64,
}

/// 鳴らしてよい番号に付ける印: 曲の境界を待っていた声が、鳴り始めた。番号は、ここまで増えない。
const BEGUN: u64 = 1 << 63;

/// [`Notes::due`] が、まだ分からないこと。この拍まで続く曲はない。
const NOWHERE: u64 = u64::MAX;

/// 何度めに決めた、いくつの倍率か。1 つの数にして、別々に見えることをなくす。
#[derive(Debug, Clone, Copy)]
struct Order {
    turn: u32,
    gain: f32,
}

impl Order {
    fn bits(self) -> u64 {
        u64::from(self.turn) << 32 | u64::from(self.gain.to_bits())
    }

    const fn of(bits: u64) -> Self {
        Self {
            turn: (bits >> 32) as u32,
            gain: f32::from_bits((bits & 0xFFFF_FFFF) as u32),
        }
    }
}

/// 音 1 つを、どの大きさで鳴らし、どこまで鳴らしてよいか。
#[derive(Debug)]
struct Limits {
    /// 頼まれている倍率 ([`Order`])。書くのは制御側だけ。
    order: AtomicU64,
    /// 声が、`turn` に移りきるまでに使いうる、いちばん大きい倍率 ([`Order`])。書くのは制御側だけ。
    ceiling: AtomicU64,
    /// 声が移りきった `turn`。このあと声は、それより前のものを使わない。書くのはコールバックだけ。
    reached: AtomicU32,
    /// 読む側がここまでに見た、いちばん大きい値 (`f32` のビット)。書くのは読む側だけ。
    peak: AtomicU32,
    /// 0 dBFS を超えてもよい。
    over: bool,
}

impl Limits {
    fn new(gain: f32, over: bool) -> Self {
        let first = Order { turn: 0, gain }.bits();
        Self {
            order: AtomicU64::new(first),
            ceiling: AtomicU64::new(first),
            reached: AtomicU32::new(0),
            peak: AtomicU32::new(0),
            over,
        }
    }

    fn order(&self) -> Order {
        Order::of(self.order.load(Ordering::Acquire))
    }

    fn peak(&self) -> f32 {
        f32::from_bits(self.peak.load(Ordering::SeqCst))
    }

    /// 声がこのあと使いうる、いちばん大きい倍率。
    fn ceiling(&self) -> f32 {
        let until = Order::of(self.ceiling.load(Ordering::SeqCst));
        let reached = self.reached.load(Ordering::Acquire);
        highest(until, reached, self.order())
    }

    fn fits(&self, value: f32, gain: f32) -> bool {
        self.over || f64::from(value) * f64::from(gain) <= 1.0
    }
}

/// 天井 `until`・声が移りきった番号 `reached`・頼まれている倍率 `order` を、この順に読んだときの、声がこのあと使いうる、
/// いちばん大きい倍率。
///
/// 3 つを読むあいだにも、制御側は大きさを変える。たとえば、声が 0 dB (番号 0) を使っているところで:
///
/// 1. 読む側が、天井 (0 番、0 dB) と、移りきった番号 (0) を読む。
/// 2. 制御側が、-40 dB (1 番) に下げる。
/// 3. 読む側が、頼まれている倍率 (1 番、-40 dB) を読む。
///
/// 声は、まだ 0 dB を使っている。移りきったのは 0 番なので、1 番の倍率を天井にしてはいけない。
fn highest(until: Order, reached: u32, order: Order) -> f32 {
    // 最後の番号は使い回すので、移りきったと言われても、どの大きさへのことか分からない。天井を残す。
    let is_reached = reached == until.turn && until.turn != u32::MAX;
    if is_reached && order.turn == until.turn {
        order.gain
    } else {
        until.gain
    }
}

/// 許しのない音が、頼まれた大きさでは 0 dBFS を超える。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TooLoud;

/// 音 1 つの数を読み、大きさを変える、制御側の口。
#[derive(Debug)]
pub struct Dial {
    notes: Arc<Notes>,
    limits: Arc<Limits>,
}

impl Dial {
    #[must_use]
    pub fn look(&self) -> Look {
        let notes = &self.notes;
        // 段階を先に読む: 終わりが見えたら、残りの数も終わりのもの。
        let phase = match notes.phase.load(Ordering::Acquire) {
            0 => Phase::Waiting,
            1 => Phase::Playing,
            _ => Phase::Over,
        };
        Look {
            phase,
            frames: notes.frames.load(Ordering::Relaxed),
            peak: f32::from_bits(notes.peak.load(Ordering::Relaxed)),
            over: notes.over.load(Ordering::Relaxed),
            gaps: notes.gaps.load(Ordering::Relaxed),
        }
    }

    /// 鳴らせるだけたまって、曲の境界を待っているなら、その拍。頭出しやテンポの変化で動く。鳴り始めたあとは、始まった拍のまま。
    #[must_use]
    pub fn due(&self) -> Option<Beats> {
        let ticks = self.notes.due.load(Ordering::Relaxed);
        (ticks != NOWHERE).then(|| Beats::from_ticks(ticks))
    }

    /// 読む側がここまでに見た値のピーク。鳴っているところ ([`Look::peak`]) より先で、超えるので入れなかった値も入る。
    #[must_use]
    pub fn seen(&self) -> f32 {
        self.limits.peak()
    }

    /// 大きさを変える。鳴っていれば、[`FALL`] で移る。
    ///
    /// # Errors
    /// もう見た値が、それで 0 dBFS を超える。何も変えない。
    pub fn set_level(&mut self, level: Level) -> Result<(), TooLoud> {
        let limits = &*self.limits;
        let (now, gain) = (limits.order(), level.gain());
        if now.gain.to_bits() == gain.to_bits() {
            return Ok(());
        }
        let next = Order {
            turn: now.turn.saturating_add(1),
            gain,
        };
        let highest = Order {
            gain: limits.ceiling().max(gain),
            ..next
        };
        let before = limits.ceiling.swap(highest.bits(), Ordering::SeqCst);
        if !limits.fits(limits.peak(), gain) {
            limits.ceiling.store(before, Ordering::SeqCst);
            return Err(TooLoud);
        }
        limits.order.store(next.bits(), Ordering::Release);
        Ok(())
    }
}

/// 音の列に、このあとも入るか。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
enum Supply {
    Open = 0,
    /// 終わりまで入った。
    Whole = 1,
    /// 途中で、入れるのをやめた。
    Cut = 2,
}

/// [`Feeder::pour`] の結果。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Poured {
    /// 頭から何フレーム入れたか。すべてではなく、`too_loud` でもなければ、少し待って、残りをもう 1 度渡す。
    pub frames: usize,
    /// その次のフレームは、頼まれている大きさでは 0 dBFS を超える。
    pub too_loud: bool,
}

/// 読む側の口。捨てると、途中でやめたことになる (残りで下げきって終わる)。
#[derive(Debug)]
pub struct Feeder {
    frames: Producer<[f32; 2]>,
    limits: Arc<Limits>,
    supply: Arc<AtomicU8>,
    end: Supply,
}

impl Feeder {
    /// いま入る数。
    #[must_use]
    pub fn room(&self) -> usize {
        self.frames.slots()
    }

    /// 出力のレートの音を、鳴らしてよいところまで、入るだけ入れる。数でない値と無限大は 0 にする。
    pub fn pour(&mut self, frames: &[[f32; 2]]) -> Poured {
        let limits = &*self.limits;
        let sizes = frames.iter().map(|frame| size(*frame));
        let peak = sizes.clone().fold(limits.peak(), f32::max);
        limits.peak.store(peak.to_bits(), Ordering::SeqCst);
        let ceiling = limits.ceiling();
        let safe = sizes.clone().take_while(|size| limits.fits(*size, ceiling));
        let safe = safe.count();
        let count = safe.min(self.room());
        let next = sizes.clone().nth(count).filter(|_| count == safe);
        let too_loud = next.is_some_and(|size| !limits.fits(size, limits.order().gain));
        let Ok(chunk) = self.frames.write_chunk_uninit(count) else {
            return Poured {
                frames: 0,
                too_loud: false,
            };
        };
        let frames = chunk.fill_from_iter(frames.iter().map(|frame| frame.map(clean)));
        Poured { frames, too_loud }
    }

    /// 終わりまで入れた。
    pub fn finish(mut self) {
        self.end = Supply::Whole;
    }
}

const fn clean(value: f32) -> f32 {
    if value.is_finite() {
        value
    } else {
        0.0
    }
}

fn size(frame: [f32; 2]) -> f32 {
    let [left, right] = frame.map(|value| clean(value).abs());
    left.max(right)
}

impl Drop for Feeder {
    fn drop(&mut self) {
        // 最後に入れた音のあと: これが見えたら、音もすべて見えている。
        self.supply.store(self.end as u8, Ordering::Release);
    }
}

/// 鳴らす音 1 つ。[`Booth::play`] に渡す。
#[derive(Debug)]
pub struct Reel {
    frames: Consumer<[f32; 2]>,
    supply: Arc<AtomicU8>,
    notes: Arc<Notes>,
    limits: Arc<Limits>,
    rate: SampleRate,
}

impl Reel {
    fn supply(&self) -> Supply {
        match self.supply.load(Ordering::Acquire) {
            0 => Supply::Open,
            1 => Supply::Whole,
            _ => Supply::Cut,
        }
    }
}

/// 鳴らし始められなかったわけ。何も変わっていない: 鳴っていた音は、鳴ったまま。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refused {
    /// 別のレートの流れのために用意した音。
    Rate,
    /// 前に渡した音が、まだ [`LENT`] 個戻っていない。
    Busy,
}

/// 番号と文書の付いた音。
#[derive(Debug)]
struct Errand {
    turn: u64,
    document: Generation,
    /// 曲のどの境界を待つか。
    wait: Option<Call>,
    reel: Reel,
}

/// 制御側の口。流れ 1 つに 1 つ。
#[derive(Debug)]
pub struct Booth {
    errands: Producer<Errand>,
    back: Consumer<Reel>,
    /// 鳴らしてよい番号。0 なら、どれも鳴らさない。
    allowed: Arc<AtomicU64>,
    rate: SampleRate,
    /// 最後に使った番号。
    turn: u64,
    /// 渡して、まだ戻っていない数。
    lent: usize,
}

/// `rate` で動く流れのための組を作る。コールバックの側の確保は、すべてここで済む。
#[must_use]
pub fn preview(rate: SampleRate) -> (Booth, Stage) {
    let allowed = Arc::new(AtomicU64::new(0));
    let (errands, asked) = RingBuffer::new(LENT);
    let (back, returned) = RingBuffer::new(LENT);
    let booth = Booth {
        errands,
        back: returned,
        allowed: Arc::clone(&allowed),
        rate,
        turn: 0,
        lent: 0,
    };
    let stage = Stage {
        errands: asked,
        back,
        allowed,
        voice: None,
        from: None,
        pace: Pace::new(rate),
    };
    (booth, stage)
}

impl Booth {
    /// `level` で鳴らす音 1 つぶんの列を用意する。確保はここ。`over` なら、0 dBFS を超えても鳴らす。
    #[must_use]
    pub fn reel(&self, level: Level, over: bool) -> (Feeder, Reel, Dial) {
        let (frames, held) = RingBuffer::new((self.rate.hz() * HELD) as usize);
        let supply = Arc::new(AtomicU8::new(Supply::Open as u8));
        let notes = Arc::new(Notes {
            due: AtomicU64::new(NOWHERE),
            ..Notes::default()
        });
        let limits = Arc::new(Limits::new(level.gain(), over));
        let feeder = Feeder {
            frames,
            limits: Arc::clone(&limits),
            supply: Arc::clone(&supply),
            end: Supply::Cut,
        };
        let reel = Reel {
            frames: held,
            supply,
            notes: Arc::clone(&notes),
            limits: Arc::clone(&limits),
            rate: self.rate,
        };
        (feeder, reel, Dial { notes, limits })
    }

    /// `document` の計画が鳴っているあいだに、`reel` を頭から鳴らす。前の音は、下げきって終わる。
    ///
    /// # Errors
    /// 鳴らし始められなければ、そのわけ。何も変えない。
    pub fn play(&mut self, document: Generation, reel: Reel) -> Result<(), Refused> {
        self.play_on(document, None, reel)
    }

    /// [`play`](Self::play) と同じだが、`wait` があれば、曲のその格子の、次の境界から (早めに頼まれていれば、その分だけ前から) 鳴らす。前の音は、待たずに下げきって終わる。
    /// 鳴らせるだけたまる前に来た境界は、見送る: 遅れて、拍から外れて鳴ることはない。曲が止まっているあいだは、待つ。
    ///
    /// # Errors
    /// [`play`](Self::play) と同じ。
    pub fn play_on(
        &mut self,
        document: Generation,
        wait: Option<Call>,
        reel: Reel,
    ) -> Result<(), Refused> {
        self.reclaim();
        if reel.rate != self.rate {
            return Err(Refused::Rate);
        }
        if self.lent >= LENT {
            return Err(Refused::Busy);
        }
        self.turn += 1;
        // 番号を先に替える: 入れたものがコールバックに見えたとき、前の番号のままで、古いと見なされない。
        self.allowed.store(self.turn, Ordering::Release);
        let errand = Errand {
            turn: self.turn,
            document,
            wait,
            reel,
        };
        // 戻っていないものが `LENT` より少ないので、必ず入る。
        if self.errands.push(errand).is_ok() {
            self.lent += 1;
        }
        Ok(())
    }

    /// 鳴っているものも、待っているものも、止める。
    pub fn stop(&self) {
        self.allowed.store(0, Ordering::Release);
    }

    /// 最後に渡した音が、まだ曲の境界を待っているなら、鳴らさずに終わらせて `true`。もう鳴り始めていれば、何もせずに `false`。
    /// 止めてあるときも `false`。境界を待たずに渡した音には、使わない。
    #[must_use]
    pub fn withdraw(&self) -> bool {
        let allowed = &self.allowed;
        self.turn != 0
            && (allowed.compare_exchange(self.turn, 0, Ordering::AcqRel, Ordering::Acquire)).is_ok()
    }

    /// 終わって戻ってきた音を、ここ (呼んだスレッド) で解放する。
    pub fn reclaim(&mut self) {
        while self.back.pop().is_ok() {
            self.lent = self.lent.saturating_sub(1);
        }
    }

    /// 渡して、まだ戻っていない数。
    #[must_use]
    pub const fn lent(&self) -> usize {
        self.lent
    }
}

/// レートで決まる長さ (フレーム)。
#[derive(Debug, Clone, Copy)]
struct Pace {
    /// 上げきる長さ。
    rise: u32,
    /// 下げきる長さ。
    fall: u32,
    ready: usize,
}

impl Pace {
    fn new(rate: SampleRate) -> Self {
        let part = |of: u32| (rate.hz() / of).max(1);
        Self {
            rise: part(RISE),
            fall: part(FALL),
            ready: part(READY) as usize,
        }
    }

    /// 開ききったときの、門の値。上げるときは `fall`、下げるときは `rise` ずつ動かすと、どちらもちょうどの長さで終わる。
    const fn full(self) -> u32 {
        self.rise * self.fall
    }
}

/// 大きさの倍率。替わったら、直線で移る。
#[derive(Debug, Clone, Copy)]
struct Gain {
    from: f64,
    to: f64,
    /// 移り終わるまでのフレーム数。
    left: u32,
}

impl Gain {
    const fn at(gain: f64) -> Self {
        Self {
            from: gain,
            to: gain,
            left: 0,
        }
    }

    /// `length` フレームかけて `to` へ移り始める。もう向かっているなら、そのまま。
    fn head_for(&mut self, to: f64, length: u32) {
        if to.to_bits() != self.to.to_bits() {
            (self.from, self.to, self.left) = (self.now(length), to, length);
        }
    }

    fn now(&self, length: u32) -> f64 {
        if self.left == 0 {
            return self.to;
        }
        self.to + (self.from - self.to) * f64::from(self.left) / f64::from(length)
    }

    fn next(&mut self, length: u32) -> f64 {
        self.left = self.left.saturating_sub(1);
        self.now(length)
    }
}

/// 鳴っている音 1 つ。
#[derive(Debug)]
struct Voice {
    turn: u64,
    document: Generation,
    /// まだ来ていない、曲の境界。来るまでは、1 フレームも読まない。
    wait: Option<Call>,
    reel: Reel,
    /// 門の開き。[`Pace::full`] で全部。
    gate: u32,
    phase: Phase,
    gain: Gain,
    /// もう鳴らしてはいけない。下げきったら終わる。
    leaving: bool,
    /// 足りなくて、下げている。
    dipping: bool,
    frames: u64,
    peak: f32,
    over: u64,
    gaps: u32,
}

impl Voice {
    /// `leaving` なら、鳴らないまま終わる。
    fn new(errand: Errand, leaving: bool) -> Self {
        let gain = f64::from(errand.reel.limits.order().gain);
        Self {
            turn: errand.turn,
            document: errand.document,
            wait: errand.wait,
            reel: errand.reel,
            gate: 0,
            phase: Phase::Waiting,
            gain: Gain::at(gain),
            leaving,
            dipping: false,
            frames: 0,
            peak: 0.0,
            over: 0,
            gaps: 0,
        }
    }

    /// 待っていた境界が来た。先にやめさせられていたら ([`Booth::withdraw`])、鳴らない。
    fn begin(&mut self, allowed: &AtomicU64) {
        self.wait = None;
        let begun = self.turn | BEGUN;
        self.leaving = self.leaving
            || (allowed.compare_exchange(self.turn, begun, Ordering::AcqRel, Ordering::Acquire))
                .is_err();
    }

    /// `out` に足す。終わったら、次の声が始まるフレームを返す。
    fn add(&mut self, out: &mut [[f32; 2]], pace: Pace) -> Option<usize> {
        // 音が見えるより先に読んだ大きさでも、かまわない: 移りきったと言うまで、天井は下がらない。
        let Order { turn, gain } = self.reel.limits.order();
        let to = f64::from(gain);
        if self.phase == Phase::Waiting {
            self.gain = Gain::at(to);
        } else {
            self.gain.head_for(to, pace.fall);
        }
        let ended = self.sound(out, pace);
        // 黙ったなら、次に鳴るときは、移らずに替わる。
        if self.gain.left == 0 || self.phase == Phase::Waiting {
            self.reel.limits.reached.store(turn, Ordering::Release);
        }
        ended
    }

    fn sound(&mut self, out: &mut [[f32; 2]], pace: Pace) -> Option<usize> {
        // 終わりの印を先に見る: 印が見えたら、数えた残りが、残りのすべて。
        let supply = self.reel.supply();
        let mut have = self.reel.frames.slots();
        if supply != Supply::Open && have == 0 {
            // 鳴らすものがないと分かっているなら、終わりを言うのに、境界を待たない。
            self.wait = None;
        }
        if self.wait.is_some() && !self.leaving {
            return None;
        }
        for (at, frame) in out.iter_mut().enumerate() {
            self.phase = self.phase_with(supply, have, pace);
            match self.phase {
                Phase::Waiting => continue,
                Phase::Playing => {}
                Phase::Over => return Some(at),
            }
            // 残りをすべて使えば、ちょうど下げきれるところ。
            self.dipping |= supply != Supply::Whole && have <= pace.fall as usize;
            self.gate = if self.leaving || self.dipping {
                self.gate.saturating_sub(pace.rise)
            } else {
                (self.gate + pace.fall).min(pace.full())
            };
            let sound = self.reel.frames.pop().unwrap_or_default();
            have = have.saturating_sub(1);
            self.note(sound);
            let scale = self.gain.next(pace.fall) * f64::from(self.gate) / f64::from(pace.full());
            for (sample, value) in frame.iter_mut().zip(sound) {
                *sample = to_sample(f64::from(*sample) + f64::from(value) * scale);
            }
            if self.gate == 0 {
                if self.leaving || supply == Supply::Cut {
                    self.phase = Phase::Over;
                    return Some(at + 1);
                }
                (self.phase, self.dipping) = (Phase::Waiting, false);
                // 黙ったら、大きさも移り終わる ([`Self::add`] が、次のコールバックの頭でするのと同じ)。
                self.gain = Gain::at(self.gain.to);
                self.gaps += 1;
            }
        }
        None
    }

    /// 列に `have` フレームあるときの、次のフレームでの段階。
    fn phase_with(&self, supply: Supply, have: usize, pace: Pace) -> Phase {
        match self.phase {
            // 黙っているところから下げるものは、ない。
            Phase::Waiting if self.leaving => Phase::Over,
            Phase::Waiting if supply == Supply::Open && have < pace.ready => Phase::Waiting,
            Phase::Waiting | Phase::Playing if have > 0 => Phase::Playing,
            _ => Phase::Over,
        }
    }

    fn note(&mut self, sound: [f32; 2]) {
        self.frames += 1;
        for value in sound {
            self.peak = self.peak.max(value.abs());
            self.over += u64::from(value.abs() > 1.0);
        }
    }

    fn publish(&self) {
        let notes = &self.reel.notes;
        notes.frames.store(self.frames, Ordering::Relaxed);
        notes.peak.store(self.peak.to_bits(), Ordering::Relaxed);
        notes.over.store(self.over, Ordering::Relaxed);
        notes.gaps.store(self.gaps, Ordering::Relaxed);
        notes.phase.store(self.phase as u8, Ordering::Release);
    }
}

/// 出力のコールバックの側。
#[derive(Debug)]
pub struct Stage {
    errands: Consumer<Errand>,
    back: Producer<Reel>,
    allowed: Arc<AtomicU64>,
    voice: Option<Voice>,
    /// 待っていた声が、次の [`mix`](Self::mix) の、何フレームめから鳴るか。
    from: Option<usize>,
    pace: Pace,
}

impl Stage {
    /// 声が、曲のどの境界を待っているか。ブロックを鳴らす前に呼び、そのブロックの中で境界が来たら、次の [`mix`](Self::mix) の前に
    /// [`reach`](Self::reach) を呼ぶ。鳴らせるだけたまるまでは `None`: 境界が来ても、鳴らせない。
    pub fn awaits(&mut self, document: Generation) -> Option<Call> {
        if self.voice.is_none() {
            self.voice = self.take(document);
        }
        let voice = self.voice.as_ref()?;
        let reel = &voice.reel;
        // 終わりの印を先に見る ([`Voice::sound`] と同じ)。
        let ready = reel.supply() != Supply::Open || reel.frames.slots() >= self.pace.ready;
        voice.wait.filter(|_| ready)
    }

    /// 待っている境界は、いまのところ、拍 `beat` に来る ([`Dial::due`])。
    pub fn expect(&self, beat: Option<Beats>) {
        if let Some(voice) = &self.voice {
            let ticks = beat.map_or(NOWHERE, Beats::ticks);
            voice.reel.notes.due.store(ticks, Ordering::Relaxed);
        }
    }

    /// 待っていた境界が、次の [`mix`](Self::mix) の `from` フレームめに来た。
    pub const fn reach(&mut self, from: usize) {
        self.from = Some(from);
    }

    /// 鳴っている音を、`out` (左右の順の interleaved) に足す。`document` は、いま鳴らしている計画の文書。
    /// 鳴らすものがなければ、`out` に触らない。出力は、ブロックの切り方によらない。
    pub fn mix(&mut self, document: Generation, out: &mut [f32]) {
        let mut rest = out.as_chunks_mut::<2>().0;
        self.dismiss(document);
        if let Some((voice, from)) = self.voice.as_mut().zip(self.from.take()) {
            voice.begin(&self.allowed);
            // 待っているあいだにだめになった音は、境界が来ても、鳴らない: 頭で終わり、次の頼みを見る。
            if !voice.leaving {
                rest = rest.get_mut(from..).unwrap_or_default();
            }
        }
        let mut taken = 0;
        loop {
            if self.voice.is_none() && taken < LENT {
                self.voice = self.take(document);
                taken += 1;
            }
            let Some(voice) = &mut self.voice else {
                return;
            };
            let ended = voice.add(rest, self.pace);
            voice.publish();
            let Some(at) = ended else {
                return;
            };
            rest = rest.get_mut(at..).unwrap_or_default();
            if !self.give_back() {
                return;
            }
        }
    }

    /// 声が、もう鳴ってはいけないなら、そう決める。1 度だめになったら、番号や文書が戻っても、鳴らし続けない。
    fn dismiss(&mut self, document: Generation) {
        if let Some(voice) = &mut self.voice {
            voice.leaving |= voice.turn != self.allowed.load(Ordering::Acquire) & !BEGUN
                || voice.document != document;
        }
    }

    /// 列の先頭のもの。番号の古いものも取り出す: 鳴らないまま終わって、返る。
    fn take(&mut self, document: Generation) -> Option<Voice> {
        let first = self.errands.peek().ok()?;
        // 番号は、先頭が見えてから読む: [`Booth::play`] は番号を先に替えるので、見えたものの番号は、もう届いている。
        let is_allowed = first.turn == self.allowed.load(Ordering::Acquire);
        if is_allowed && first.document != document {
            return None;
        }
        let errand = self.errands.pop().ok()?;
        Some(Voice::new(errand, !is_allowed))
    }

    /// 終わった声の音を、制御側へ返す。渡すのは [`LENT`] 個までなので、必ず入る。入らなければ、ここで解放はせずに、持ち続ける。
    fn give_back(&mut self) -> bool {
        if self.back.is_full() {
            return false;
        }
        (self.voice.take()).is_none_or(|voice| self.back.push(voice.reel).is_ok())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 制御側が、返ったそばから入れ直しても、1 度の呼び出しで取り出す数には限りがある。
    #[test]
    fn one_call_takes_a_bounded_number_of_errands() {
        let (booth, mut stage) = preview(SampleRate::clamped(48_000));
        let (mut errands, asked) = RingBuffer::new(LENT * 2);
        let (back, _returned) = RingBuffer::new(LENT * 2);
        (stage.errands, stage.back) = (asked, back);
        for turn in 1..=LENT + 2 {
            let errand = Errand {
                wait: None,
                turn: turn as u64,
                document: Generation::FIRST,
                reel: booth.reel(Level::DEFAULT, false).1,
            };
            errands.push(errand).expect("room");
        }
        stage.mix(Generation::FIRST, &mut [0.0; 16]);
        assert_eq!(stage.errands.slots(), 2);
        stage.mix(Generation::FIRST, &mut [0.0; 16]);
        assert_eq!(stage.errands.slots(), 0);
    }

    /// やめさせるのと鳴り始めるのが、どちらの順で来ても、勝つのは 1 つだけ。コールバックが番号を見たあとに、やめさせられても。
    #[test]
    fn a_voice_either_begins_or_is_withdrawn() {
        for is_first in [true, false] {
            let (mut booth, mut stage) = preview(SampleRate::clamped(48_000));
            let (mut feeder, reel, _dial) = booth.reel(Level::DEFAULT, false);
            feeder.pour(&vec![[0.5; 2]; 4_800]);
            let wait = Some(Call::from(aoto_core::Grid::Quarter));
            let played = booth.play_on(Generation::FIRST, wait, reel);
            played.expect("played");
            assert!(stage.awaits(Generation::FIRST).is_some());
            stage.dismiss(Generation::FIRST);
            assert!(!is_first || booth.withdraw());
            let voice = stage.voice.as_mut().expect("a voice");
            voice.begin(&stage.allowed);
            assert_eq!(voice.leaving, is_first);
            assert!(!booth.withdraw(), "もう、どちらかに決まった");
            let mut out = [0.0; 16];
            stage.mix(Generation::FIRST, &mut out);
            assert_eq!(out.iter().any(|value| *value != 0.0), !is_first);
        }
    }

    const LOUD: [[f32; 2]; 1] = [[100.0; 2]];

    /// 読む側が 3 つの数を読むあいだに下げられても、声がまだ使っている大きさを、天井に残す。
    #[test]
    fn a_ceiling_waits_for_the_voice_whatever_is_read_between() {
        let order = |turn, gain| Order { turn, gain };
        // 下げる前・天井だけが替わった・倍率も替わった・声が移りきった。
        assert_eq!(highest(order(0, 1.0), 0, order(0, 1.0)), 1.0);
        assert_eq!(highest(order(1, 1.0), 0, order(0, 1.0)), 1.0);
        assert_eq!(highest(order(1, 1.0), 0, order(1, 0.01)), 1.0);
        assert_eq!(highest(order(1, 1.0), 1, order(1, 0.01)), 0.01);
        // 天井と移りきった番号を読んでから、倍率を読むまでに下げられた。
        assert_eq!(highest(order(0, 1.0), 0, order(1, 0.01)), 1.0);
    }

    /// 番号を使い切っても、前の番号への「移りきった」を、新しい大きさへのものと取り違えない。
    #[test]
    fn a_ceiling_never_comes_down_for_a_turn_that_was_used_before() {
        let (booth, _stage) = preview(SampleRate::clamped(48_000));
        let full = Level::new(0.0).expect("a level");
        let low = |db| Level::new(db).expect("a level");
        let (mut feeder, _reel, mut dial) = booth.reel(full, false);
        let last = Order {
            turn: u32::MAX,
            gain: full.gain(),
        };
        dial.limits.order.store(last.bits(), Ordering::SeqCst);
        dial.limits.ceiling.store(last.bits(), Ordering::SeqCst);
        // 声は、はじめの番号 (0) に移りきったと言ったきり。
        for (db, reached) in [(-40.0, 0), (-41.0, u32::MAX), (-42.0, u32::MAX)] {
            dial.set_level(low(db))
                .expect("nothing was seen that is too loud");
            dial.limits.reached.store(reached, Ordering::SeqCst);
            assert_eq!(feeder.pour(&LOUD).frames, 0, "{db}");
        }
    }
}
