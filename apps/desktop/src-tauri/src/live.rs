//! 弾いた音を、音声スレッドへ渡す列。
//!
//! ```text
//!  MIDI のコールバック (入力ごと) ─┐
//!  midi-send (依頼のスレッド) ─────┴▶ Hub::send ──(錠は送る側だけ)──▶ 列 ──▶ Inbox::take (音声スレッド)
//! ```
//!
//! - **列は流れ 1 つに 1 本**で、流れを止めたら使い回さない ([`Hub::attach`] / [`Hub::detach`])。新しい流れのエンジンは、鍵を
//!   1 つも押さえていないところから始まる: 前の流れで押さえていた鍵は残らず、踏んだままのペダルも、踏み直すまでは上がっている。
//! - **受け取る側は、待たず、確保せず、解放しない。** 列の置き場は、流れを開くときに制御側が作り、受け口は、エンジンと一緒に制御側へ返る。
//! - **列があふれたら、落として数える。** 落としたのが離すメッセージなら、鳴りっぱなしになる。だから、受け取る側は、数が増えていたら、
//!   列に残っているものも捨てて、すべての鍵を離す ([`LiveDeed::ReleaseAll`])。
//!
//! # いつ鳴らすか
//!
//! イベントは、届いた時刻 (ホストの時計) を持つ。コールバックは、前のコールバックからいままでに届いたものを、届いた間隔のまま、
//! これから書くバッファに並べる: 足される遅れは、いつも**バッファ 1 つぶんちょうど**。届いた順に頭へ詰めれば遅れは減るが、
//! 弾いた間隔がバッファの刻みに丸められ、最大でバッファ 1 つぶん揺れる。
//!
//! 「いままで」は、コールバックが起きた時刻では決めない (起きる時刻は揺れる)。デバイスの時計で決まる、バッファの頭が出る時刻から、
//! いちばん早く起きたときの余裕を引く ([`Anchor`])。

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use aoto_engine::live::{LiveDeed, LiveEvent};
use rtrb::{Consumer, Producer, RingBuffer};

/// 列に入るイベントの数。1 バッファのあいだに、これより多く届くことは、ふつうはない (DIN の MIDI は 1 ミリ秒に 1 つ)。
pub const CAPACITY: usize = 512;

/// 余裕の測り直し (ナノ秒): 起きるのがこれより遅れたら、時計が飛んだとみなす (スリープ、デバイスの時計の切り替わり)。
const LOST_ANCHOR: i64 = 50_000_000;
/// これより先の時刻がついたイベント (ナノ秒) は、待たずに鳴らす: 後ろのイベントを止めない。
const TOO_FAR: u64 = 100_000_000;

/// 列の 1 つ。`at` は届いた時刻 (ホストの時計、ナノ秒)。`None` なら、次のコールバックの頭。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Item {
    at: Option<u64>,
    deed: LiveDeed,
}

/// 送る側。
#[derive(Default)]
pub struct Hub {
    ring: Mutex<Option<Producer<Item>>>,
    /// 落としたイベントの数。
    lost: Arc<AtomicU32>,
}

impl Hub {
    fn ring(&self) -> MutexGuard<'_, Option<Producer<Item>>> {
        self.ring.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// 新しい流れのための列を作り、受け口を返す。前の列は捨てる。
    pub fn attach(&self) -> Inbox {
        let (producer, items) = RingBuffer::new(CAPACITY);
        *self.ring() = Some(producer);
        Inbox {
            items,
            lost: Arc::clone(&self.lost),
            seen: self.lost.load(Ordering::Acquire),
            anchor: Anchor::default(),
        }
    }

    /// 流れがなくなった。これから届くものは、鳴らすところがないので捨てる。
    pub fn detach(&self) {
        *self.ring() = None;
    }

    /// 送る。流れがなければ何もしない (鳴っているものもない)。
    pub fn send(&self, at: Option<u64>, deed: LiveDeed) {
        if let Some(ring) = self.ring().as_mut() {
            if ring.push(Item { at, deed }).is_err() {
                self.lost.fetch_add(1, Ordering::Release);
            }
        }
    }

    /// 落としたイベントの数 (アプリを起動してから)。
    pub fn lost(&self) -> u32 {
        self.lost.load(Ordering::Relaxed)
    }
}

/// コールバックが起きたときの、ホストの時計 (ナノ秒)。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Moment {
    /// これから書くバッファの頭が出る時刻 (デバイスの時計で決まり、揺れない)。
    pub output: u64,
    /// いま。
    pub now: u64,
}

/// バッファの頭が出る時刻より、どれだけ前までに届いたものを、そのバッファに入れるか。
#[derive(Debug, Default)]
struct Anchor {
    /// いちばん早く起きたときの余裕 (`output - now`)。
    lead: Option<i64>,
}

impl Anchor {
    /// このバッファに入れるイベントの、届いた時刻の終わり (含まない)。いつも `moment.now` 以前。
    fn end(&mut self, moment: Moment) -> u64 {
        let lead = moment.output.cast_signed() - moment.now.cast_signed();
        let kept = self
            .lead
            .filter(|kept| *kept >= lead && kept - lead < LOST_ANCHOR);
        let lead = kept.unwrap_or(lead);
        self.lead = Some(lead);
        moment.output.saturating_add_signed(-lead)
    }
}

/// 受け取る側。音声スレッドが持つ。
pub struct Inbox {
    items: Consumer<Item>,
    lost: Arc<AtomicU32>,
    /// もう応じた、落とした数。
    seen: u32,
    anchor: Anchor,
}

/// このコールバックで鳴らすイベントを、並べる係 ([`Inbox::open`])。
pub struct Batch<'a> {
    inbox: &'a mut Inbox,
    /// 受け取るイベントの、届いた時刻の終わり。時計が分からなければ `None`: すべて頭で鳴らす。
    end: Option<u64>,
    rate: u32,
    frames: usize,
    /// 前のイベントのフレーム。後ろのイベントが、これより前に出ることはない。
    last: usize,
    /// はじめに、すべての鍵を離すか。
    release: bool,
}

impl Inbox {
    /// コールバックの頭で呼ぶ。`frames` は、このコールバックが書くフレーム数。
    pub fn open(&mut self, moment: Option<Moment>, rate: u32, frames: usize) -> Batch<'_> {
        let lost = self.lost.load(Ordering::Acquire);
        let release = lost != self.seen;
        if release {
            self.seen = lost;
            while self.items.pop().is_ok() {}
        }
        let end = moment.map(|moment| self.anchor.end(moment));
        Batch {
            inbox: self,
            end,
            rate,
            frames,
            last: 0,
            release,
        }
    }
}

impl Batch<'_> {
    /// `start` フレームめから `len` フレームの区間で起きるイベントを、`events` に入れる (位置は、区間の頭から)。
    /// 区間は、頭から順に尋ねること。確保しない (`events` の大きさは [`CAPACITY`] より大きくしておく)。
    pub fn take(&mut self, start: usize, len: usize, events: &mut Vec<LiveEvent>) {
        events.clear();
        if std::mem::take(&mut self.release) {
            events.push(LiveEvent {
                offset: 0,
                deed: LiveDeed::ReleaseAll,
            });
        }
        while let Ok(Item { at, deed }) = self.inbox.items.peek().copied() {
            let Some(frame) = self.frame_of(at) else {
                return;
            };
            let frame = frame.max(self.last);
            if frame >= start + len || events.len() == events.capacity() {
                return;
            }
            self.last = frame;
            let _ = self.inbox.items.pop();
            events.push(LiveEvent {
                offset: frame - start,
                deed,
            });
        }
    }

    /// `at` に届いたイベントのフレーム。次のコールバックのものなら `None`。
    fn frame_of(&self, at: Option<u64>) -> Option<usize> {
        let (Some(at), Some(end)) = (at, self.end) else {
            return Some(0);
        };
        if at >= end {
            return (at - end > TOO_FAR).then_some(0);
        }
        let back = u128::from(end - at) * u128::from(self.rate);
        let back = usize::try_from(back.div_ceil(1_000_000_000)).unwrap_or(usize::MAX);
        Some(self.frames.saturating_sub(back))
    }
}

#[cfg(test)]
mod tests {
    use aoto_core::MidiMessage;
    use aoto_engine::live::LiveSource;
    use proptest::prelude::*;

    use super::*;

    fn key(key: u8) -> LiveDeed {
        LiveDeed::Message {
            source: LiveSource(1),
            message: MidiMessage::NoteOff { channel: 0, key },
        }
    }

    /// 1 度のコールバックで受け取るもの (位置はコールバックの頭から)。区間は `cut` で切る。
    fn callback(
        inbox: &mut Inbox,
        moment: Option<Moment>,
        rate: u32,
        frames: usize,
        cut: usize,
    ) -> Vec<(usize, LiveDeed)> {
        let mut events = Vec::with_capacity(CAPACITY + 1);
        let mut heard = Vec::new();
        assert_no_alloc::permit_alloc(|| heard.reserve(CAPACITY + 1));
        assert_no_alloc::assert_no_alloc(|| {
            let mut batch = inbox.open(moment, rate, frames);
            let mut start = 0;
            while start < frames {
                let len = cut.min(frames - start);
                batch.take(start, len, &mut events);
                // 区間の外のイベントは、次の区間で受け取る。
                assert!(events.iter().all(|event| event.offset < len));
                heard.extend(
                    events
                        .iter()
                        .map(|event| (start + event.offset, event.deed)),
                );
                start += len;
            }
        });
        heard
    }

    const MS: u64 = 1_000_000;

    /// 1 ms が 48 フレーム、バッファは 480 フレーム (10 ms)。届いてから鳴るまでは、いつもバッファ 1 つぶんちょうど。
    #[test]
    fn an_event_sounds_exactly_one_buffer_after_it_arrived() {
        let hub = Hub::default();
        let mut inbox = hub.attach();
        let moment = |now| {
            Some(Moment {
                output: now + 5 * MS,
                now,
            })
        };
        hub.send(Some(1_000 * MS - MS), key(1));
        hub.send(Some(1_000 * MS - MS + 500_000), key(2));
        hub.send(Some(1_000 * MS), key(3));
        assert_eq!(
            callback(&mut inbox, moment(1_000 * MS), 48_000, 480, 480),
            [(432, key(1)), (456, key(2))]
        );
        // 2 度めは 3 ms 遅れて起きた。それでも、並べる位置は揺れない。
        hub.send(Some(1_012 * MS), key(4));
        let late = Some(Moment {
            output: 1_015 * MS,
            now: 1_013 * MS,
        });
        assert_eq!(callback(&mut inbox, late, 48_000, 480, 480), [(0, key(3))]);
        assert_eq!(
            callback(&mut inbox, moment(1_020 * MS), 48_000, 480, 480),
            [(96, key(4))]
        );
    }

    #[test]
    fn events_without_a_time_or_a_clock_or_from_the_far_future_sound_at_once() {
        let hub = Hub::default();
        let mut inbox = hub.attach();
        let moment = Some(Moment {
            output: 1_000 * MS,
            now: 1_000 * MS,
        });
        hub.send(None, key(1));
        hub.send(Some(9_000 * MS), key(2));
        hub.send(Some(3), key(3));
        assert_eq!(
            callback(&mut inbox, moment, 48_000, 64, 64),
            [(0, key(1)), (0, key(2)), (0, key(3))]
        );
        hub.send(Some(1_005 * MS), key(4));
        assert_eq!(callback(&mut inbox, None, 48_000, 64, 64), [(0, key(4))]);
    }

    /// 区間の境に来たイベントは、次の区間の頭で鳴る。時刻のないものも、先に送ったものを追い越さない。
    #[test]
    fn events_on_a_seam_and_without_a_time_keep_their_order() {
        let hub = Hub::default();
        let mut inbox = hub.attach();
        let now = 1_000 * MS;
        // 96 フレーム (2 ms) を 48 フレームずつ。1 ms 前に届いたものは、ちょうど境。
        hub.send(Some(now - MS), key(1));
        hub.send(None, key(2));
        let moment = Some(Moment { output: now, now });
        assert_eq!(
            callback(&mut inbox, moment, 48_000, 96, 48),
            [(48, key(1)), (48, key(2))]
        );
    }

    /// 時計が大きく飛んでも (スリープ)、イベントが列に残り続けない。
    #[test]
    fn a_jump_of_the_clock_is_measured_again() {
        let mut anchor = Anchor::default();
        assert_eq!(
            anchor.end(Moment {
                output: 200 * MS,
                now: 190 * MS
            }),
            190 * MS
        );
        assert_eq!(
            anchor.end(Moment {
                output: 210 * MS,
                now: 205 * MS
            }),
            200 * MS
        );
        assert_eq!(
            anchor.end(Moment {
                output: 210 * MS,
                now: 270 * MS
            }),
            270 * MS
        );
    }

    #[test]
    fn an_overflow_drops_what_waits_and_releases_everything_once() {
        let hub = Hub::default();
        let mut inbox = hub.attach();
        for _ in 0..CAPACITY + 3 {
            hub.send(None, key(1));
        }
        assert_eq!(hub.lost(), 3);
        assert_eq!(
            callback(&mut inbox, None, 48_000, 64, 32),
            [(0, LiveDeed::ReleaseAll)]
        );
        hub.send(None, key(2));
        assert_eq!(callback(&mut inbox, None, 48_000, 64, 32), [(0, key(2))]);
        // ちょうどいっぱいまでは、落とさない。
        for _ in 0..CAPACITY {
            hub.send(None, key(1));
        }
        let all = callback(&mut inbox, None, 48_000, 64, 32);
        assert_eq!((all.len(), hub.lost()), (CAPACITY, 3));
        // 次の流れは、前の流れで落としたことに応じない。
        hub.send(None, key(9));
        assert_eq!(callback(&mut hub.attach(), None, 48_000, 64, 32), []);
        hub.detach();
        hub.send(None, key(1));
        assert_eq!(hub.lost(), 3);
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(500))]

        /// どんなバッファの大きさ・起きる時刻の揺れでも、イベントは届いた順に、ちょうど 1 度ずつ、
        /// 届いた時刻からバッファ 1 つぶん後のフレーム (1 フレーム以内) で鳴る。
        #[test]
        fn order_and_spacing_survive_any_wakeup_jitter(
            gaps in prop::collection::vec(0u64..30 * MS, 1..60),
            jitter in prop::collection::vec(0u64..3 * MS, 1..20),
            frames in 32usize..1024,
            cut in 1usize..700,
        ) {
            let rate = 48_000u32;
            let length = |frames: usize| frames as u64 * 1_000_000_000 / u64::from(rate);
            let hub = Hub::default();
            let mut inbox = hub.attach();
            let start = 1_000 * MS;
            // 1 度めは、揺れずに起きる (余裕が決まる)。
            let mut at = start;
            let mut sent = Vec::new();
            for gap in gaps {
                at += gap;
                sent.push(at);
            }
            let (mut due, mut heard) = (sent.iter().peekable(), Vec::new());
            let mut n = 0usize;
            while heard.len() < sent.len() {
                let wake = start + length(frames * n);
                let late = if n == 0 { 0 } else { jitter[n % jitter.len()].min(length(frames)) };
                while let Some(at) = due.next_if(|at| **at < wake + late) {
                    hub.send(Some(*at), key(0));
                }
                let moment = Moment { output: wake + 7 * MS, now: wake + late };
                for (offset, _) in callback(&mut inbox, Some(moment), rate, frames, cut) {
                    heard.push(frames * n + offset);
                }
                n += 1;
                prop_assert!(n < 10_000);
            }
            prop_assert!(heard.is_sorted());
            for (at, frame) in sent.iter().zip(&heard) {
                let ideal = (at - start) as f64 * f64::from(rate) / 1e9 + frames as f64;
                prop_assert!((*frame as f64 - ideal).abs() <= 1.5, "{frame} {ideal}");
            }
        }
    }
}
