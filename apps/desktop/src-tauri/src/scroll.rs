//! 音声スレッドで付けた印を、制御側へ渡す列。録る 1 度につき 1 本。演奏の印 ([`aoto_engine::marks`]) と、弾いた鍵の印
//! ([`aoto_engine::jot`]) が、同じものを使う。
//!
//! 制御側が、前もって確保した [`Scroll`] を頼みと一緒に渡し、コールバックは写すだけ。終わりの印を入れたか、やめるよう頼まれたら、
//! そのまま返す: コールバックは、確保も解放もしない。
//!
//! **大きさは、いちばん悪い場合から決める** ([`room`]、[`jot_room`])。読むのは 50 ミリ秒ごとだが、デバイスを開き直すあいだは止まる。[`BEHIND_SECONDS`]
//! のあいだ 1 度も読まれず、すべてのトラックが、いちばん速いテンポで、いちばん短い間隔で替わり続け、ループも同じ間隔で折り返し、行もいちばん短い間隔で移っても、足りる。
//! それでも足りなければ、最後の 1 つを終わりの印 ([`TakeEnd::Crowded`]) にして、そこで終える。黙って落とすことはない。

use std::sync::Arc;

use aoto_core::{
    Beats, Bpm, SampleFrame, SampleRate, TakeEnd, TempoClock, MAX_BPM, MAX_NOTES_PER_CLIP,
    MAX_TRACKS, MIN_FOLLOW, MIN_SCENE_FOLLOW,
};
use aoto_engine::jot::{Jot, Jotted, MAX_JOTS};
use aoto_engine::marks::{most_marks, Marked, PlayedMark};
use rtrb::{Consumer, Producer, RingBuffer};

use crate::audio::{Link, Progress};

/// 読む側が、これだけ止まっていてもよい秒数。
pub const BEHIND_SECONDS: u64 = 10;

/// 終えるときに、位置と印を読み直す回数の上限。
const TRIES: usize = 8;

/// 列の大きさ (印の数)。
#[must_use]
pub fn room(rate: SampleRate) -> usize {
    let clock = TempoClock::constant(Bpm::clamped(MAX_BPM), rate);
    let behind = u64::from(rate.hz()) * BEHIND_SECONDS;
    let turns = |every| {
        let shortest = clock.frame_at(every).get().max(1);
        usize::try_from(behind.div_ceil(shortest)).unwrap_or(usize::MAX)
    };
    // 行が移るたびに、すべてのトラックが替わる。
    let rows = MAX_TRACKS.saturating_mul(turns(MIN_SCENE_FOLLOW));
    let clips = (MAX_TRACKS + 1).saturating_mul(turns(MIN_FOLLOW));
    clips.saturating_add(rows).saturating_add(most_marks(rate))
}

/// 弾いた鍵の印の列の大きさ: クリップ 1 つに入るだけのノート (鍵 1 つに、押すと離すの 2 つ) と、1 度の `render` の上限。
/// それより多く読まれずにいたら、終わりの印になる。
#[must_use]
pub const fn jot_room() -> usize {
    MAX_NOTES_PER_CLIP * 2 + MAX_JOTS
}

/// 列に載る印。
pub trait Mark: Copy {
    fn is_end(&self) -> bool;
    /// 同じところでの、終わりの印。
    fn ending(self, why: TakeEnd) -> Self;
    /// 流れが最後に書いた位置での、終わりの印。
    fn last(progress: Option<&Progress>, why: TakeEnd) -> Self;
}

impl Mark for PlayedMark {
    fn is_end(&self) -> bool {
        matches!(self.what, Marked::Ended(_))
    }

    fn ending(self, why: TakeEnd) -> Self {
        let what = Marked::Ended(why);
        Self { what, ..self }
    }

    fn last(progress: Option<&Progress>, why: TakeEnd) -> Self {
        let resume = progress.map(|own| own.resume);
        Self {
            frame: resume.map_or(SampleFrame::ZERO, |own| own.frame),
            beat: resume.map_or(Beats::ZERO, |own| own.position.beats()),
            what: Marked::Ended(why),
        }
    }
}

impl Mark for Jot {
    fn is_end(&self) -> bool {
        matches!(self.what, Jotted::Ended(_))
    }

    fn ending(self, why: TakeEnd) -> Self {
        let what = Jotted::Ended(why);
        Self { what, ..self }
    }

    fn last(progress: Option<&Progress>, why: TakeEnd) -> Self {
        Self {
            frame: progress.map_or(SampleFrame::ZERO, |own| own.resume.frame),
            at: progress.and_then(|own| own.jotting).unwrap_or(Beats::ZERO),
            what: Jotted::Ended(why),
        }
    }
}

/// 書く側。コールバックが持つ。
#[derive(Debug)]
pub struct Scroll<M> {
    ring: Producer<M>,
}

impl<M: Mark> Scroll<M> {
    /// 列を作る。確保は、ここで済ませる。
    #[must_use]
    pub fn new(room: usize) -> (Self, Consumer<M>) {
        let (ring, reader) = RingBuffer::new(room.max(1));
        (Self { ring }, reader)
    }

    /// 印を 1 つ書く。返すのは、終わったか。
    #[must_use]
    pub fn write(&mut self, mark: &M) -> bool {
        // 最後の 1 つは、終わりのために空けてある。
        let full = !mark.is_end() && self.ring.slots() <= 1;
        let mark = if full {
            mark.ending(TakeEnd::Crowded)
        } else {
            *mark
        };
        // 入らないことはない: 終わりの印のあとは、書かない。
        let _ = self.ring.push(mark);
        mark.is_end()
    }
}

/// 列を渡してから、返ってくるまで。同じ頼みは 1 度しか送らない: 送り直しで、ほかの頼みの入るところをなくさない。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Lent {
    No,
    Asked,
    Stopping,
    Cancelled,
}

/// 貸した列の、制御側の控え。
pub struct Loan<M> {
    back: Consumer<Scroll<M>>,
    lent: Lent,
}

impl<M> Loan<M> {
    /// 返ってきた列を、ここで解放する。
    pub fn reclaim(&mut self) {
        while let Ok(scroll) = self.back.pop() {
            drop(scroll);
            self.lent = Lent::No;
        }
    }

    /// 次の列を貸せるか。
    pub fn is_free(&mut self) -> bool {
        self.reclaim();
        self.lent == Lent::No
    }

    pub const fn lend(&mut self) {
        self.lent = Lent::Asked;
    }

    /// 終えるよう頼んでよければ、頼んだことにする。
    pub fn stop(&mut self) -> bool {
        let first = self.lent == Lent::Asked;
        if first {
            self.lent = Lent::Stopping;
        }
        first
    }

    /// やめるよう頼んでよければ、頼んだことにする。
    pub fn cancel(&mut self) -> bool {
        let first = matches!(self.lent, Lent::Asked | Lent::Stopping);
        if first {
            self.lent = Lent::Cancelled;
        }
        first
    }
}

/// 借りた列の、コールバックの側。
pub struct Borrowed<M> {
    scroll: Option<Scroll<M>>,
    back: Producer<Scroll<M>>,
}

impl<M: Mark> Borrowed<M> {
    /// まだ何も貸していない組。
    pub fn pair() -> (Self, Loan<M>) {
        let (back, returned) = RingBuffer::new(1);
        let loan = Loan {
            back: returned,
            lent: Lent::No,
        };
        (Self { scroll: None, back }, loan)
    }

    pub const fn is_held(&self) -> bool {
        self.scroll.is_some()
    }

    /// 受け取る。前のものを返してから ([`is_held`](Self::is_held))。
    pub fn take(&mut self, scroll: Scroll<M>) {
        self.scroll = Some(scroll);
    }

    /// 印を書く。返すのは、終わったか: そのときは、列も返した。
    #[must_use]
    pub fn write(&mut self, marks: &[M]) -> bool {
        let Some(scroll) = &mut self.scroll else {
            return false;
        };
        let over = marks.iter().any(|mark| scroll.write(mark));
        if over {
            self.give_back();
        }
        over
    }

    pub fn give_back(&mut self) {
        if let Some(scroll) = self.scroll.take() {
            if let Err(rtrb::PushError::Full(scroll)) = self.back.push(scroll) {
                self.scroll = Some(scroll);
            }
        }
    }
}

/// 読む側。制御側が持つ。
pub struct Reader<M> {
    marks: Consumer<M>,
    /// 印を書いている流れ。
    link: Arc<Link>,
    over: bool,
}

impl<M: Mark> Reader<M> {
    #[must_use]
    pub const fn new(marks: Consumer<M>, link: Arc<Link>) -> Self {
        Self {
            marks,
            link,
            over: false,
        }
    }

    /// 届いている印。終わりの印は、必ず 1 度だけ、最後に出る: 書く側が、終わりを書かないまま壊れたら (デバイスがいなくなった、流れを
    /// 開き直した)、流れが最後に書いた位置で終わったことにする。
    pub fn read(&mut self) -> Vec<M> {
        // 壊れたかを先に見る: そのあとで読めば、書かれたものは残らず読める。
        let left = self.marks.is_abandoned();
        let mut found: Vec<M> = std::iter::from_fn(|| self.marks.pop().ok()).collect();
        self.over |= found.last().is_some_and(Mark::is_end);
        if left && !self.over {
            found.push(self.end(TakeEnd::OutputLost, self.link.progress().as_ref()));
        }
        found
    }

    /// いま終える。流れが最後に書いた位置までを録る。もう終わっていたら、その終わりのまま。
    pub fn finish(mut self, why: TakeEnd) -> Vec<M> {
        let mut found = Vec::new();
        // 位置を読んでから印を読むまでに折り返していると、位置は折り返す前のもの。新しい印がなくなるまで、読み直す
        // (印のあるコールバックが続くことは、まずない)。
        for _ in 0..TRIES {
            let progress = self.link.progress();
            let more = self.read();
            let settled = more.is_empty();
            found.extend(more);
            if self.over {
                break;
            }
            if settled {
                found.push(self.end(why, progress.as_ref()));
                break;
            }
        }
        if !self.over {
            // 位置が決まらない: 最後の印までを録る。
            let last = found.last().copied();
            found.extend(last.map(|mark| mark.ending(why)));
        }
        found
    }

    fn end(&mut self, why: TakeEnd, progress: Option<&Progress>) -> M {
        self.over = true;
        M::last(progress, why)
    }
}
