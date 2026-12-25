//! 本物の MIDI の機器 (`CoreMIDI`)。
//!
//! - **口 (クライアント) は、アプリに 1 つ。** `CoreMIDI` は、つなぎ・抜きの知らせを、口を作ったスレッドの実行ループに届ける。
//!   だから、実行ループの回っているスレッド (アプリのメインスレッド) で作り、アプリが終わるまで持っておく。
//! - **届いたバイト列は、切り分けずに [`Intake`] に渡す。** 1 つのパケットに、ランニングステータスの続きや、途中に挟まった
//!   リアルタイムのバイトが入っていることも、終わらないまま途切れた `SysEx` のあとに次のメッセージが来ることもある。どれも、
//!   [`aoto_core::MidiParser`] が 1 バイトずつ読めば、消音を落とさない。
//! - **抜けた知らせは、次に一覧を調べるまで取っておく** ([`Arrivals`])。一覧だけでは、あいだに抜いて戻した入力が、
//!   つながったままに見える。

use std::sync::{Arc, Mutex, PoisonError};

use coremidi::{AnyObject, Client, Notification, PacketList, Source, Sources};

use crate::midi::{Backend, Found, Intake};

/// `CoreMIDI` の時刻 (ホストの時計の刻み) を、ナノ秒にする比。Apple シリコンの刻みは 24 MHz、Intel は 1 ナノ秒。
///
/// 正しくは `mach_timebase_info` に尋ねるが、`unsafe` なしで呼べる口がない。もし違っても、起動からの時刻が大きくずれるので、
/// [`crate::live`] が「過ぎた時刻」か「遠すぎる時刻」とみなし、コールバックの頭で鳴る: 間隔は粗くなるが、音は落ちない。
const NANOS_PER_TICK: (u128, u128) = if cfg!(target_arch = "aarch64") {
    (125, 3)
} else {
    (1, 1)
};

/// パケットの時刻をナノ秒にする。0 は「いま」なので `None`。
fn nanos(ticks: u64) -> Option<u64> {
    let (numerator, denominator) = NANOS_PER_TICK;
    let nanos = u128::from(ticks) * numerator / denominator;
    (ticks != 0).then(|| u64::try_from(nanos).unwrap_or(u64::MAX))
}

/// 届いたものを、パケットごとの時刻で渡す。
fn deliver(packets: &PacketList, intake: &mut Intake) {
    for packet in packets {
        intake.receive(nanos(packet.timestamp()), packet.data());
    }
}

/// なくなった知らせ 1 つ。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Gone<K> {
    One(K),
    /// 機器ごと。どの入力の持ち主かは分からないので、すべて、つなぎ直す。
    Any,
}

/// 知らせのうち、入力がなくなった (かもしれない) もの。
fn gone(notification: Notification) -> Option<Gone<Source>> {
    let object = match notification {
        Notification::ObjectRemoved(info) => info.child,
        // 差してある USB の機器は、抜いても消えず、つながっていない印がつくだけのことがある。
        Notification::PropertyChanged(info) if info.property_name == "offline" => info.object,
        _ => return None,
    };
    match object {
        AnyObject::Source(source) => Some(Gone::One(source)),
        AnyObject::Device(_) | AnyObject::Entity(_) => Some(Gone::Any),
        _ => None,
    }
}

/// いまつながっている入力と、いつのつながりか。ID はつなぎ直しても同じなので、抜けて戻るたびに、別の番号をつける。
struct Arrivals<K> {
    here: Vec<(String, K, u32)>,
    last: u32,
}

impl<K: PartialEq> Arrivals<K> {
    const fn new() -> Self {
        Self {
            here: Vec::new(),
            last: 0,
        }
    }

    /// `gone` の知らせのあとで調べた一覧 `found` を受け取る。
    fn survey(&mut self, gone: &[Gone<K>], found: Vec<(String, K)>) {
        let left = |key: &K| {
            let is = |gone: &Gone<K>| match gone {
                Gone::One(own) => own == key,
                Gone::Any => true,
            };
            gone.iter().any(is)
        };
        let mut before = std::mem::take(&mut self.here);
        before.retain(|(_, key, _)| !left(key));
        for (id, key) in found {
            let same = before.iter().find(|own| own.0 == id && own.1 == key);
            let arrival = if let Some(own) = same {
                own.2
            } else {
                self.last = self.last.wrapping_add(1);
                self.last
            };
            self.here.push((id, key, arrival));
        }
    }
}

pub struct CoreMidi {
    client: Client,
    /// 口が受け取った知らせのうち、まだ見ていないもの。
    gone: Arc<Mutex<Vec<Gone<Source>>>>,
    arrivals: Arrivals<Source>,
}

impl CoreMidi {
    /// メインスレッドで呼ぶ。
    ///
    /// # Errors
    ///
    /// `CoreMIDI` を使えないとき (説明の文)。
    pub fn new() -> Result<Self, String> {
        let notices = Arc::new(Mutex::new(Vec::new()));
        let heard = Arc::clone(&notices);
        let notify = coremidi::NotifyCallback::by_ownership(move |notification| {
            if let Some(notice) = gone(notification) {
                let mut heard = heard.lock().unwrap_or_else(PoisonError::into_inner);
                // 同じ知らせを、2 つは持たない (一覧を調べない間も、増え続けない)。
                if !heard.contains(&notice) {
                    heard.push(notice);
                }
            }
        });
        let client = Client::new_with_notifications("aoto", notify)
            .map_err(|status| format!("CoreMIDI status {status}"))?;
        Ok(Self {
            client,
            gone: notices,
            arrivals: Arrivals::new(),
        })
    }
}

impl Backend for CoreMidi {
    fn inputs(&mut self) -> Result<Vec<Found>, String> {
        // 知らせを先に取る: このあとに抜けたものは、知らせが次まで残る。
        let gone = std::mem::take(&mut *self.gone.lock().unwrap_or_else(PoisonError::into_inner));
        let mut names = Vec::new();
        let mut found = Vec::new();
        for source in Sources {
            // 調べているあいだに抜かれたものは、名前がない。
            if let (Some(id), Some(name)) = (source.unique_id(), source.display_name()) {
                names.push(name);
                found.push((id.cast_signed().to_string(), source));
            }
        }
        self.arrivals.survey(&gone, found);
        let here = self.arrivals.here.iter().zip(names);
        Ok(here
            .map(|((id, _, arrival), name)| Found {
                id: id.clone(),
                name,
                arrival: *arrival,
            })
            .collect())
    }

    fn open(&mut self, id: &str, mut intake: Intake) -> Result<Box<dyn Send>, String> {
        let source = self.arrivals.here.iter().find(|(own, ..)| own == id);
        let (_, source, _) = source.ok_or_else(|| "it is gone".to_owned())?;
        let failed = |status| format!("CoreMIDI status {status}");
        let port = self
            .client
            .input_port("aoto", move |packets| deliver(packets, &mut intake))
            .map_err(failed)?;
        port.connect_source(source).map_err(failed)?;
        Ok(Box::new(port))
    }
}

#[cfg(test)]
mod tests {
    use aoto_core::MidiMessage;
    use aoto_engine::live::LiveDeed;
    use coremidi::PacketBuffer;

    use super::*;
    use crate::live::{Hub, CAPACITY};

    /// `packets` を 1 つずつ届けたときに、音声スレッドへ渡るメッセージ。
    fn heard(packets: &[&[u8]]) -> Vec<MidiMessage> {
        let hub = Arc::new(Hub::default());
        let mut inbox = hub.attach();
        let mut intake = Intake::to(Arc::clone(&hub));
        for bytes in packets {
            deliver(&PacketBuffer::new(1, bytes), &mut intake);
        }
        let mut events = Vec::with_capacity(CAPACITY + 1);
        inbox.collect(None, 48_000, 64, &mut events);
        let message = |deed| match deed {
            LiveDeed::Message { message, .. } => message,
            other => panic!("{other:?}"),
        };
        events.iter().map(|event| message(event.deed)).collect()
    }

    /// パケットの切れ目がどこにあっても、消音は落ちない。
    #[test]
    fn a_note_off_survives_every_form_a_packet_can_take() {
        let on = MidiMessage::NoteOn {
            channel: 0,
            key: 60,
            velocity: 100,
        };
        let off = MidiMessage::NoteOff {
            channel: 0,
            key: 60,
        };
        for packets in [
            // 終わらないまま途切れた SysEx。
            &[&[0x90, 60, 100][..], &[0xF0, 1], &[0x80, 60, 0]][..],
            &[&[0x90, 60, 100, 0xF0, 1, 0x80, 60, 0]],
            // 2 つのパケットにまたがる SysEx と、同じパケットの続き。
            &[&[0x90, 60, 100], &[0xF0, 1], &[2, 0xF7, 0x80, 60, 0]],
            // ランニングステータス (同じパケットの中と、またいだもの)。
            &[&[0x90, 60, 100, 60, 0]],
            &[&[0x90, 60, 100], &[60, 0]],
            // メッセージの途中のリアルタイムのバイト。
            &[&[0x90, 60, 100, 0x80, 60, 0xF8, 0]],
            &[&[0x90, 60, 0xF8], &[100, 0xFE, 0x80], &[60, 0xF8, 0]],
        ] {
            assert_eq!(heard(packets), [on, off], "{packets:?}");
        }
    }

    /// 1 度に届いた複数のパケットは、それぞれの時刻で並ぶ。0 は「いま」。
    #[test]
    fn each_packet_keeps_its_own_time() {
        assert_eq!(nanos(0), None);
        assert_eq!(nanos(u64::MAX), Some(u64::MAX));
        let (numerator, denominator) = NANOS_PER_TICK;
        let ticks =
            |nanos: u64| u64::try_from(u128::from(nanos) * denominator / numerator).expect("fits");
        let hub = Arc::new(Hub::default());
        let mut inbox = hub.attach();
        let mut intake = Intake::to(Arc::clone(&hub));
        let mut packets = PacketBuffer::new(ticks(999_000_000), &[0x90, 60, 100]);
        packets.push_data(ticks(999_500_000), &[0x80, 60, 0]);
        deliver(&packets, &mut intake);
        let now = crate::live::Moment {
            output: 1_000_000_000,
            now: 1_000_000_000,
        };
        let mut events = Vec::with_capacity(CAPACITY + 1);
        inbox.collect(Some(now), 48_000, 480, &mut events);
        let offsets: Vec<usize> = events.iter().map(|event| event.offset).collect();
        assert_eq!(offsets, [432, 456]);
    }

    /// 抜けて戻った入力は、一覧が同じでも、新しいつながり。ほかの入力は、そのまま。
    #[test]
    fn what_left_and_came_back_is_a_new_arrival() {
        let mut arrivals = Arrivals::new();
        let mut survey = |gone: &[Gone<u32>], found: &[(&str, u32)]| {
            let found = found.iter().map(|(id, key)| ((*id).to_owned(), *key));
            arrivals.survey(gone, found.collect());
            let numbers = arrivals.here.iter().map(|own| own.2);
            numbers.collect::<Vec<_>>()
        };
        let both = [("a", 10), ("b", 20)];
        assert_eq!(survey(&[], &both), [1, 2]);
        assert_eq!(survey(&[], &both), [1, 2]);
        assert_eq!(survey(&[Gone::One(10)], &both), [3, 2]);
        assert_eq!(survey(&[Gone::One(99)], &both), [3, 2]);
        // 知らせがなくても、中身の番号が替わっていれば、別のつながり。
        assert_eq!(survey(&[], &[("a", 10), ("b", 21)]), [3, 4]);
        assert_eq!(survey(&[Gone::Any], &[("a", 10), ("b", 21)]), [5, 6]);
        assert_eq!(survey(&[], &[("b", 21)]), [6]);
        assert_eq!(survey(&[], &[("a", 10), ("b", 21)]), [7, 6]);
    }
}
