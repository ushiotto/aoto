//! 弾いた音を、音声スレッドへ渡す列。
//!
//! ```text
//!  MIDI のコールバック (入力ごと) ─┐
//!  midi-send (依頼のスレッド) ─────┴▶ Hub::send ──(錠は送る側だけ)──▶ 列 ──▶ Inbox::collect (音声スレッド)
//! ```
//!
//! - **列は流れ 1 つに 1 本**で、流れを止めたら使い回さない ([`Hub::attach`] / [`Hub::detach`])。新しい流れのエンジンは、鍵を
//!   1 つも押さえていないところから始まる: 前の流れで押さえていた鍵は残らず、踏んだままのペダルも、踏み直すまでは上がっている。
//! - **受け取る側は、待たず、確保せず、解放しない。** 列の置き場は、流れを開くときに制御側が作り、受け口は、エンジンと一緒に制御側へ返る。
//! - **受け取るのは、コールバックの頭で 1 度だけ** ([`Inbox::collect`])。そのときに待っていた数だけを扱い、あとから届いたものは、
//!   次のコールバックに回す: 送る側が送り続けても、仕事は列の大きさまでで、書き終えたフレームに戻ることもない。
//! - **列があふれたら、落として数える。** 数えるのは列ごとなので、前の流れで落としたものと混ざらない。 落としたのが離すメッセージなら、鳴りっぱなしになる。だから、受け取る側は、数が増えていたら、
//!   列に残っているものも捨てて、すべての鍵を離す ([`LiveDeed::ReleaseAll`])。
//!
//! # いつ鳴らすか
//!
//! イベントは、届いた時刻 (ホストの時計) を持つ。コールバックは、前のコールバックからいままでに届いたものを、届いた間隔のまま、
//! これから書くバッファに並べる。バッファの長さが変わらず、余裕 (下) が決まっていて、届いた時刻の順に、次のコールバックまでに
//! 届くなら、ここで足される遅れは**バッファ 1 つぶんちょうど**。届いた順に頭へ詰めれば遅れは減るが、弾いた間隔がバッファの刻みに
//! 丸められ、最大でバッファ 1 つぶん揺れる。そうでないとき:
//!
//! - 遅れて届いたものと、時刻のないものは、頭で鳴る (前に並んだものより前には出ない)。
//! - 列は届いた順にしか読まない。先の時刻 ([`TOO_FAR`] まで) のついたものがあると、あとに並んだものも、それを待つ。
//!
//! バッファの頭がスピーカーから出るまでの遅れ (デバイスの出力の遅れ) と、経路の遅延補償は、これとは別に加わる。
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

/// 流れ 1 つの列の、送る口。
struct Line {
    producer: Producer<Item>,
    /// この列で落としたイベントの数。受け口と分け合う。
    lost: Arc<AtomicU32>,
}

/// 送る側。
#[derive(Default)]
pub struct Hub {
    line: Mutex<Option<Line>>,
    /// 落としたイベントの数 (すべての流れの合計)。
    lost: AtomicU32,
}

impl Hub {
    fn line(&self) -> MutexGuard<'_, Option<Line>> {
        self.line.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// 新しい流れのための列を作り、受け口を返す。前の列は捨てる。
    pub fn attach(&self) -> Inbox {
        let (producer, items) = RingBuffer::new(CAPACITY);
        let lost = Arc::new(AtomicU32::new(0));
        // 受け口は、送る口を公開する前に作り終える: 公開したあとに落としたものは、必ず 0 からの増えぶんに見える。
        let inbox = Inbox {
            items,
            lost: Arc::clone(&lost),
            seen: 0,
            anchor: Anchor::default(),
        };
        *self.line() = Some(Line { producer, lost });
        inbox
    }

    /// 流れがなくなった。これから届くものは、鳴らすところがないので捨てる。
    pub fn detach(&self) {
        *self.line() = None;
    }

    /// 送る。流れがなければ何もしない (鳴っているものもない)。
    pub fn send(&self, at: Option<u64>, deed: LiveDeed) {
        if let Some(line) = self.line().as_mut() {
            if line.producer.push(Item { at, deed }).is_err() {
                line.lost.fetch_add(1, Ordering::Release);
                self.lost.fetch_add(1, Ordering::Relaxed);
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

impl Inbox {
    /// コールバックの頭で 1 度呼ぶ。これから書く `frames` フレームで起きるイベントを、フレームの順に `events` に入れる
    /// (位置は、コールバックの頭から。すべて `frames` より前)。確保しない (`events` の大きさは [`CAPACITY`] より大きくしておく)。
    ///
    /// 扱うのは、呼ばれたときに待っていたものだけ。まだ時刻の来ていないものは、列に残す。
    pub fn collect(
        &mut self,
        moment: Option<Moment>,
        rate: u32,
        frames: usize,
        events: &mut Vec<LiveEvent>,
    ) {
        events.clear();
        // 落とした数を、待っている数より先に読む: 落ちたときに列にあったものは、すべて、このあとに数えるぶんに入る。
        let lost = self.lost.load(Ordering::Acquire);
        let waiting = self.items.slots();
        let end = moment.map(|moment| self.anchor.end(moment));
        if lost != self.seen {
            self.seen = lost;
            for _ in 0..waiting {
                let _ = self.items.pop();
            }
            events.push(LiveEvent {
                offset: 0,
                deed: LiveDeed::ReleaseAll,
            });
            return;
        }
        // 前のイベントのフレーム。後ろのイベントが、これより前に出ることはない。
        let mut floor = 0;
        for _ in 0..waiting {
            let Ok(Item { at, deed }) = self.items.peek().copied() else {
                return;
            };
            let Some(frame) = frame_of(at, end, rate, frames) else {
                return;
            };
            let _ = self.items.pop();
            floor = frame.max(floor);
            events.push(LiveEvent {
                offset: floor,
                deed,
            });
        }
    }
}

/// `at` に届いたイベントのフレーム (`frames` より前)。次のコールバックのものなら `None`。`end` は、このコールバックが受け取る
/// 時刻の終わりで、時計が分からなければ `None`: すべて頭で鳴らす。
fn frame_of(at: Option<u64>, end: Option<u64>, rate: u32, frames: usize) -> Option<usize> {
    let (Some(at), Some(end)) = (at, end) else {
        return Some(0);
    };
    if at >= end {
        return (at - end > TOO_FAR).then_some(0);
    }
    let back = u128::from(end - at) * u128::from(rate);
    let back = usize::try_from(back.div_ceil(1_000_000_000)).unwrap_or(usize::MAX);
    Some(frames.saturating_sub(back))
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

    /// 1 度のコールバックで受け取るもの (位置はコールバックの頭から)。
    fn callback(
        inbox: &mut Inbox,
        moment: Option<Moment>,
        rate: u32,
        frames: usize,
    ) -> Vec<(usize, LiveDeed)> {
        let mut events = Vec::with_capacity(CAPACITY + 1);
        assert_no_alloc::assert_no_alloc(|| inbox.collect(moment, rate, frames, &mut events));
        assert!(events.iter().all(|event| event.offset < frames));
        events.iter().map(|e| (e.offset, e.deed)).collect()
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
            callback(&mut inbox, moment(1_000 * MS), 48_000, 480),
            [(432, key(1)), (456, key(2))]
        );
        // 2 度めは 3 ms 遅れて起きた。それでも、並べる位置は揺れない。
        hub.send(Some(1_012 * MS), key(4));
        let late = Some(Moment {
            output: 1_015 * MS,
            now: 1_013 * MS,
        });
        assert_eq!(callback(&mut inbox, late, 48_000, 480), [(0, key(3))]);
        assert_eq!(
            callback(&mut inbox, moment(1_020 * MS), 48_000, 480),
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
            callback(&mut inbox, moment, 48_000, 64),
            [(0, key(1)), (0, key(2)), (0, key(3))]
        );
        hub.send(Some(1_005 * MS), key(4));
        assert_eq!(callback(&mut inbox, None, 48_000, 64), [(0, key(4))]);
    }

    /// 時刻のないものも、先に送ったものを追い越さない。
    #[test]
    fn events_without_a_time_keep_their_order() {
        let hub = Hub::default();
        let mut inbox = hub.attach();
        let now = 1_000 * MS;
        hub.send(Some(now - MS), key(1));
        hub.send(None, key(2));
        let moment = Some(Moment { output: now, now });
        assert_eq!(
            callback(&mut inbox, moment, 48_000, 96),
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
            callback(&mut inbox, None, 48_000, 64),
            [(0, LiveDeed::ReleaseAll)]
        );
        hub.send(None, key(2));
        assert_eq!(callback(&mut inbox, None, 48_000, 64), [(0, key(2))]);
        // ちょうどいっぱいまでは、落とさない。
        for _ in 0..CAPACITY {
            hub.send(None, key(1));
        }
        let all = callback(&mut inbox, None, 48_000, 64);
        assert_eq!((all.len(), hub.lost()), (CAPACITY, 3));
        // 次の流れは、前の流れで落としたことに応じない。
        hub.send(None, key(9));
        assert_eq!(callback(&mut hub.attach(), None, 48_000, 64), []);
        hub.detach();
        hub.send(None, key(1));
        assert_eq!(hub.lost(), 3);
    }

    /// 列は流れごとに数える: 公開した直後に落としたものは、はじめのコールバックで必ず応じ、前の流れで落としたものには応じない。
    #[test]
    fn a_loss_is_answered_by_the_stream_it_happened_in() {
        let hub = Hub::default();
        let flood = || (0..=CAPACITY).for_each(|_| hub.send(None, key(1)));
        let mut first = hub.attach();
        flood();
        let mut second = hub.attach();
        assert_eq!(callback(&mut second, None, 48_000, 64), []);
        flood();
        let released = [(0, LiveDeed::ReleaseAll)];
        assert_eq!(callback(&mut second, None, 48_000, 64), released);
        assert_eq!(callback(&mut first, None, 48_000, 64), released);
        assert_eq!(hub.lost(), 2);
    }

    /// 送る側が止まらなくても、コールバック 1 回の仕事は列の大きさまでで、落としたことには必ず応じる
    /// (列を作り直した直後でも)。
    #[test]
    fn a_sender_that_never_stops_does_not_hold_the_callback() {
        let (hub, done) = (Hub::default(), std::sync::atomic::AtomicBool::new(false));
        let mut events = Vec::with_capacity(CAPACITY + 1);
        std::thread::scope(|scope| {
            for _ in 0..2 {
                scope.spawn(|| {
                    while !done.load(Ordering::Relaxed) {
                        hub.send(None, key(1));
                    }
                });
            }
            for _ in 0..200 {
                let mut inbox = hub.attach();
                // この列で落ちるまで待つ。
                while inbox.lost.load(Ordering::Acquire) == 0 {
                    std::thread::yield_now();
                }
                inbox.collect(None, 48_000, 64, &mut events);
                assert_eq!(events.len(), 1);
                assert_eq!(events[0].deed, LiveDeed::ReleaseAll);
                for _ in 0..20 {
                    inbox.collect(None, 48_000, 64, &mut events);
                    assert!(events.len() <= CAPACITY);
                }
            }
            done.store(true, Ordering::Relaxed);
        });
    }

    /// 時刻の端: 引き算が負になっても、桁があふれても、フレームはコールバックの中に収まる。
    #[test]
    fn the_ends_of_the_clock_stay_inside_the_callback() {
        for (at, end) in [
            (0, u64::MAX),
            (u64::MAX, 0),
            (u64::MAX, u64::MAX),
            (0, 0),
            (0, 1),
            (u64::MAX - 1, u64::MAX),
        ] {
            for frames in [1, 64, 9_600] {
                let frame = frame_of(Some(at), Some(end), 192_000, frames);
                assert!(frame.is_none_or(|frame| frame < frames), "{at} {end}");
            }
        }
        // バッファの頭が、いまより前に出たことになっていても (起きるのが遅れた)、待たせも、先取りもしない。
        let mut anchor = Anchor::default();
        let late = Moment {
            output: 5 * MS,
            now: 9 * MS,
        };
        assert_eq!(anchor.end(late), 9 * MS);
        let early = Moment {
            output: 15 * MS,
            now: 14 * MS,
        };
        assert_eq!(anchor.end(early), 14 * MS);
        assert_eq!(
            anchor.end(Moment {
                output: 25 * MS,
                now: 29 * MS
            }),
            24 * MS
        );
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(500))]

        /// バッファの長さが毎回変わり、はじめのコールバックが遅れ、デバイスの時計がずれていっても、イベントは届いた順に
        /// ちょうど 1 度ずつ鳴り、いつまでも待たない: 遅れは、いちばん長いバッファと、起きるのの遅れの合計まで。
        #[test]
        fn every_event_sounds_once_and_in_order_whatever_the_callbacks_do(
            gaps in prop::collection::vec(0u64..20 * MS, 1..60),
            sizes in prop::collection::vec(16usize..2_048, 1..8),
            late in prop::collection::vec(0u64..5 * MS, 1..20),
            // デバイスの時計のずれ (百万分の 1)。
            drift in -500i64..500,
        ) {
            let hub = Hub::default();
            let mut inbox = hub.attach();
            let start = 1_000 * MS;
            let mut at = start;
            let sent: Vec<u64> = gaps.into_iter().map(|gap| { at += gap; at }).collect();
            let (mut due, mut heard) = (sent.iter().enumerate().peekable(), Vec::new());
            let (mut wake, mut n) = (start, 0);
            while heard.len() < sent.len() {
                let frames = sizes[n % sizes.len()];
                let now = wake + late[n % late.len()];
                while let Some((number, at)) = due.next_if(|(_, at)| **at < now) {
                    hub.send(Some(*at), key(u8::try_from(number).expect("60 まで")));
                }
                let moment = Moment { output: wake + 7 * MS, now };
                for (offset, deed) in callback(&mut inbox, Some(moment), 48_000, frames) {
                    let sounds = wake + offset as u64 * 1_000_000_000 / 48_000;
                    heard.push((deed, sounds));
                }
                let length = i64::try_from(frames).expect("短い") * 1_000_000_000 / 48_000;
                wake += (length + length * drift / 1_000_000).cast_unsigned();
                n += 1;
                prop_assert!(n < 10_000);
            }
            for (number, ((deed, sounds), at)) in heard.iter().zip(&sent).enumerate() {
                prop_assert_eq!(*deed, key(u8::try_from(number).expect("60 まで")));
                let longest = 2 * 2_048 * 1_000_000_000 / 48_000 + 10 * MS;
                prop_assert!(*sounds <= at + longest, "{sounds} {at}");
            }
        }

        /// どんなバッファの大きさ・起きる時刻の揺れでも、イベントは届いた順に、ちょうど 1 度ずつ、
        /// 届いた時刻からバッファ 1 つぶん後のフレーム (1 フレーム以内) で鳴る。
        #[test]
        fn order_and_spacing_survive_any_wakeup_jitter(
            gaps in prop::collection::vec(0u64..30 * MS, 1..60),
            jitter in prop::collection::vec(0u64..3 * MS, 1..20),
            frames in 32usize..1024,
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
                for (offset, _) in callback(&mut inbox, Some(moment), rate, frames) {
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
