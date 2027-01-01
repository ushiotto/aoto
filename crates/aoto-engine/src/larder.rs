//! 少しずつ読む音の塊 ([`Piece`]) の、読む側と音声スレッドのあいだの貸し借り。
//!
//! 読む側は [`Keeper`] で塊を貸し ([`Keeper::lend`])、返してと頼み ([`Keeper::recall`])、戻ったものを受け取る ([`Keeper::reclaim`])。音声スレッドは、
//! ブロックの頭で 1 度だけ [`Larder::settle`] を呼ぶ。だから、ブロックの途中で、ある塊が増えたり消えたりはしない。
//!
//! # 頼むのは、鳴らす側
//!
//! 次にどの塊が要るかは、ループもフェードも知っている発音が、いちばんよく知っている。だから発音が、先の塊を、あと何フレームで要るかと一緒に頼む
//! ([`Larder::want`] → [`Keeper::wanted`])。読む側は、急ぐものから読んで貸すだけ。**もう誰も要らない塊は、ひとりでに返る** ([`Stay::Passing`])。
//! 鳴り始めるところの塊は、頼まれてからでは間に合わないので、先に貸して、返してと頼むまで置いておく ([`Stay::Kept`])。
//!
//! # 決まり
//!
//! - **音声スレッドは、待たず、確保せず、解放しない。** 塊は、列の中を動くだけ。解放するのは、受け取った読む側だけ。
//! - **鳴っている塊は、返さない。** 前のブロックで誰かが引いた塊 ([`Larder::get`]) は、頼まれても、引かれなくなるまで返さない: 返すと、音が
//!   そこで切れる。
//! - **列はあふれない。** 貸せるのは `room` 個まで、同じ塊は 1 つまで、返してと頼むのも 1 度だけなので、列に入る数には限りがある。数えるのは、
//!   読む側。
//! - **終わるとき。** [`Larder`] を捨てると、持っている塊をすべて返す。先に [`Keeper`] を捨てたときだけは、`Larder` を捨てるスレッドが解放する。

pub(crate) mod feed;
pub(crate) mod starts;

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;

use aoto_core::MAX_TRACKS;
use aoto_pcm::{Piece, SoundKey};
pub use feed::Late;
use rtrb::{Consumer, Producer, RingBuffer};
pub use starts::{openings, starts, underfoot, AHEAD_SECONDS};

/// どの音の、何番めの塊か。同じファイルなら、いくつのクリップが鳴らしていても同じ。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Place {
    pub sound: SoundKey,
    pub piece: usize,
}

/// いつまで置いておくか。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stay {
    /// 返してと頼まれるまで。
    Kept,
    /// 誰も要らなくなるまで。
    Passing,
}

/// 鳴らす側から読む側への知らせ。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum News {
    /// この塊が、あと `due` フレームで要る (0 なら、もう鳴らすところに来ている)。届くまで、ブロックごとに、また頼む。
    Wanted { place: Place, due: u64 },
    /// 塊が間に合わず、鳴らせなかったフレームの数。次のブロックの頭で、音ごとに 1 つ知らせる (鳴らしていた発音が、もうなくても)。発音ごとに
    /// 数えるので、交代の途中 (1 ms) は 2 つぶん。読む側が長く受け取らず、そのあいだに [`MISSED`] より多くの音が遅れたら、数えきれない。
    Late { sound: SoundKey, frames: u64 },
}

/// 1 ブロックに頼める数の目安: 64 トラックの、交代の途中の 2 つずつが、先の塊を 4 つずつ。あふれたぶんは、次のブロックで頼み直す。
const NEWS: usize = 1_024;

/// 遅れを数えておける音の数: 1 ブロックに鳴らせる音 (トラックごとに、交代の途中の 2 つ) の数。
const MISSED: usize = 2 * MAX_TRACKS;

#[derive(Debug)]
enum Order {
    Lend(Place, Piece, Stay),
    Recall(Place),
    /// 返さずに、置いておく。
    Keep(Place),
}

/// 貸した塊を、どう頼んであるか。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Lent {
    Kept,
    /// 要らなくなったら、返すことになっている。
    Leaving,
}

/// 貸せなかった理由。塊は、手もとに戻る。
#[derive(Debug, PartialEq)]
pub enum NotLent {
    /// もう貸してあって、まだ戻っていない。
    Already(Piece),
    /// `room` 個を貸している。
    Full(Piece),
    /// 音声スレッドの側が、もうない。
    Gone(Piece),
}

/// 読む側の口。
#[derive(Debug)]
pub struct Keeper {
    orders: Producer<Order>,
    back: Consumer<(Place, Piece)>,
    news: Consumer<News>,
    lent: BTreeMap<Place, Lent>,
    room: usize,
}

impl Keeper {
    /// 塊を貸す。待たない。
    ///
    /// # Errors
    ///
    /// [`NotLent`]。何も変わらない。
    pub fn lend(&mut self, place: Place, piece: Piece, stay: Stay) -> Result<(), NotLent> {
        if self.orders.is_abandoned() {
            return Err(NotLent::Gone(piece));
        }
        if self.lent.contains_key(&place) {
            return Err(NotLent::Already(piece));
        }
        if self.lent.len() >= self.room {
            return Err(NotLent::Full(piece));
        }
        match self.orders.push(Order::Lend(place, piece, stay)) {
            Ok(()) => {
                let lent = match stay {
                    Stay::Kept => Lent::Kept,
                    Stay::Passing => Lent::Leaving,
                };
                self.lent.insert(place, lent);
                Ok(())
            }
            Err(rtrb::PushError::Full(Order::Lend(_, piece, _))) => Err(NotLent::Full(piece)),
            // 入れたものが、そのまま戻る。
            Err(rtrb::PushError::Full(Order::Recall(_) | Order::Keep(_))) => Ok(()),
        }
    }

    /// 返してと頼む。戻るのは、鳴らなくなってから。貸していないか、もう返ることになっていれば、何もしない。
    pub fn recall(&mut self, place: &Place) {
        self.ask(place, Lent::Leaving, Order::Recall);
    }

    /// 返るはずのものを、やはり置いておく。貸してあるかを返す。入れ違いに返ってくることもある: そうなれば、もう 1 度貸す。
    pub fn keep(&mut self, place: &Place) -> bool {
        self.ask(place, Lent::Kept, Order::Keep)
    }

    fn ask(&mut self, place: &Place, how: Lent, order: fn(Place) -> Order) -> bool {
        let Some(lent) = self.lent.get_mut(place) else {
            return false;
        };
        if *lent != how && self.orders.push(order(*place)).is_ok() {
            *lent = how;
        }
        true
    }

    /// 戻った塊を 1 つ受け取る。
    pub fn reclaim(&mut self) -> Option<(Place, Piece)> {
        let (place, piece) = self.back.pop().ok()?;
        self.lent.remove(&place);
        Some((place, piece))
    }

    /// 鳴らす側からの知らせを 1 つ受け取る。同じ塊が、何度も頼まれる: もう貸したか、読んでいる途中のものは、読む側が除く。
    pub fn news(&mut self) -> Option<News> {
        self.news.pop().ok()
    }

    /// 貸してあるか (返してと頼んだものも、戻るまでは)。
    #[must_use]
    pub fn has_lent(&self, place: &Place) -> bool {
        self.lent.contains_key(place)
    }

    /// 借りる側 ([`Larder`]) が、もうないか。
    #[must_use]
    pub fn is_abandoned(&self) -> bool {
        self.orders.is_abandoned()
    }

    /// もう 1 つも貸せないか。戻ってくれば、また貸せる。
    #[must_use]
    pub fn is_full(&self) -> bool {
        self.lent.len() >= self.room
    }

    /// 貸してある数。
    #[must_use]
    pub fn lent(&self) -> usize {
        self.lent.len()
    }
}

#[derive(Debug)]
struct Shelved {
    place: Place,
    piece: Piece,
    /// 最後に引かれたブロック。
    used: Cell<u64>,
    /// 誰も要らなくなったら、返す。
    leaving: bool,
}

/// 音声スレッドの側: いま借りている塊。
#[derive(Debug)]
pub struct Larder {
    orders: Consumer<Order>,
    back: Producer<(Place, Piece)>,
    /// `place` の順。場所は、先に `room` 個ぶん確保してある。
    held: Vec<Shelved>,
    news: RefCell<Producer<News>>,
    /// まだ知らせていない遅れ。場所は、先に [`MISSED`] 個ぶん確保してある。
    missed: RefCell<Vec<(SoundKey, u64)>>,
    /// いまのブロックの番号。1 から。
    block: u64,
}

impl Larder {
    /// ブロックの頭で呼ぶ: 届いた塊を並べ、返してよい塊のうち、前のブロックで誰も要らなかったものを返す。
    pub fn settle(&mut self) {
        self.block += 1;
        self.own_up();
        while let Ok(order) = self.orders.pop() {
            match order {
                Order::Lend(place, piece, stay) => {
                    let at = self.held.partition_point(|own| own.place < place);
                    self.held.insert(
                        at,
                        Shelved {
                            place,
                            piece,
                            // 届いたブロックでは、まだ返さない: 要るかどうかは、これから分かる。
                            used: Cell::new(self.block),
                            leaving: stay == Stay::Passing,
                        },
                    );
                }
                Order::Recall(place) => self.mark(&place, true),
                Order::Keep(place) => self.mark(&place, false),
            }
        }
        let mut at = 0;
        while let Some(own) = self.held.get(at) {
            let idle = own.used.get() + 1 < self.block;
            if own.leaving && idle && !self.back.is_full() {
                let Shelved { place, piece, .. } = self.held.remove(at);
                // 空きは、いま見た。入れるのは、このスレッドだけ。
                let _ = self.back.push((place, piece));
            } else {
                at += 1;
            }
        }
    }

    /// 要らなくなったら返すかを決める。もう返したものなら、何もしない。
    fn mark(&mut self, place: &Place, leaving: bool) {
        if let Ok(at) = self.find(place) {
            if let Some(own) = self.held.get_mut(at) {
                own.leaving = leaving;
            }
        }
    }

    /// 塊を引く。引いた塊は、次のブロックまでは返さない。
    #[must_use]
    pub fn get(&self, place: &Place) -> Option<&Piece> {
        let own = self.held.get(self.find(place).ok()?)?;
        own.used.set(self.block);
        Some(&own.piece)
    }

    /// あと `due` フレームで `place` が要る。あれば、次のブロックまで返さない。なければ、読む側に頼む。
    pub(crate) fn want(&self, place: Place, due: u64) {
        if self.get(&place).is_none() {
            self.tell(News::Wanted { place, due });
        }
    }

    /// `sound` を、塊がなくて `frames` フレーム鳴らせなかった。
    pub(crate) fn miss(&self, sound: SoundKey, frames: u64) {
        let Ok(mut missed) = self.missed.try_borrow_mut() else {
            return;
        };
        if let Some((_, so_far)) = missed.iter_mut().find(|(own, _)| *own == sound) {
            *so_far += frames;
        } else if missed.len() < MISSED {
            missed.push((sound, frames));
        }
    }

    /// 数えた遅れを知らせる。列がいっぱいなら、次のブロックで。
    fn own_up(&self) {
        if let Ok(mut missed) = self.missed.try_borrow_mut() {
            missed.retain(|(sound, frames)| {
                let (sound, frames) = (*sound, *frames);
                !self.tell(News::Late { sound, frames })
            });
        }
    }

    /// 読む側に知らせる。入れたかを返す。
    fn tell(&self, news: News) -> bool {
        let queue = self.news.try_borrow_mut();
        queue.is_ok_and(|mut queue| queue.push(news).is_ok())
    }

    /// いまのブロックの番号。
    pub(crate) const fn block(&self) -> u64 {
        self.block
    }

    fn find(&self, place: &Place) -> Result<usize, usize> {
        self.held.binary_search_by(|own| own.place.cmp(place))
    }
}

impl Drop for Larder {
    fn drop(&mut self) {
        self.own_up();
        while let Ok(order) = self.orders.pop() {
            if let Order::Lend(place, piece, _) = order {
                let _ = self.back.push((place, piece));
            }
        }
        for own in self.held.drain(..) {
            let _ = self.back.push((own.place, own.piece));
        }
    }
}

impl crate::Engine {
    /// 少しずつ読む音を鳴らせるように、塊を借りる口を持たせる。なければ、そういう音は無音。鳴らし始める前に呼ぶ: 前の口があれば、
    /// ここで捨てる。
    pub fn stock(&mut self, larder: Larder) {
        self.larder = Some(larder);
    }
}

/// 貸し借りの口を作る。同時に貸せるのは `room` 個まで。
#[must_use]
pub fn larder(room: usize) -> (Keeper, Larder) {
    // 1 つの塊について、列に残りうるのは、貸すことと、返してと頼むことの 2 つまで。
    let (orders, arriving) = RingBuffer::new(room.saturating_mul(2));
    let (returning, back) = RingBuffer::new(room);
    let (telling, news) = RingBuffer::new(NEWS);
    let keeper = Keeper {
        orders,
        back,
        news,
        lent: BTreeMap::new(),
        room,
    };
    let larder = Larder {
        orders: arriving,
        back: returning,
        held: Vec::with_capacity(room),
        news: RefCell::new(telling),
        missed: RefCell::new(Vec::with_capacity(MISSED)),
        block: 1,
    };
    (keeper, larder)
}

#[cfg(test)]
mod tests;
