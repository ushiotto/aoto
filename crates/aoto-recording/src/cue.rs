//! 出力のコールバックから、書くスレッドまで: 出力の時計と、録音の境。
//!
//! 録音のあいだ (と、終わってからしばらく) だけ流れる。時計の点は、いっぱいなら落としてよい (点が減るだけ)。境は落とせないので、
//! 列の最後の [`RESERVED`] 個は、境のために空けておく。それでも落としたら、位置が決められないので、録音はそこで終わる。

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use aoto_core::{Beats, RecordEdge};
use rtrb::{Consumer, Producer, RingBuffer};

use crate::Instant;

/// 列の長さ。64 フレームのブロックで 5 秒ぶん。
const CUES: usize = 4_096;
/// 境のために空けておく数。
const RESERVED: usize = 512;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cue {
    /// 出力のフレーム `frame` は、時刻 `at` に、スピーカーから出る (補正済み。[`crate`] の「時刻」)。これより前のフレームの境は、
    /// もう全部送ってある。
    Clock {
        frame: u64,
        at: Instant,
        /// そのフレームの頭の拍。
        position: Beats,
    },
    Edge(RecordEdge),
}

pub struct CueSender {
    ring: Producer<Cue>,
    broken: Arc<AtomicBool>,
}

pub struct Cues {
    ring: Consumer<Cue>,
    broken: Arc<AtomicBool>,
}

#[must_use]
pub fn cues() -> (CueSender, Cues) {
    let (sender, receiver) = RingBuffer::new(CUES);
    let broken = Arc::new(AtomicBool::new(false));
    (
        CueSender {
            ring: sender,
            broken: Arc::clone(&broken),
        },
        Cues {
            ring: receiver,
            broken,
        },
    )
}

impl CueSender {
    /// 出力のコールバックから呼ぶ。待たず、確保しない。
    ///
    /// 境を 1 つでも落としたら、そのあとは何も送らない: 受け手は、並びに穴があると知らずに、先を信じてしまう。
    pub fn send(&mut self, cue: Cue) {
        if self.broken.load(Ordering::Relaxed) {
            return;
        }
        let fits = matches!(cue, Cue::Edge(_)) || self.ring.slots() > RESERVED;
        if fits && self.ring.push(cue).is_err() {
            self.broken.store(true, Ordering::Release);
        }
    }
}

impl Cues {
    pub fn pop(&mut self) -> Option<Cue> {
        self.ring.pop().ok()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.ring.is_empty()
    }

    /// 境を落としたか。
    #[must_use]
    pub fn is_broken(&self) -> bool {
        self.broken.load(Ordering::Acquire)
    }

    /// 出力のコールバックが壊されたか。真になってから捨てれば、置き場を解放するのは、捨てたスレッドになる。
    #[must_use]
    pub fn is_released(&self) -> bool {
        self.ring.is_abandoned() && Arc::strong_count(&self.broken) == 1
    }

    /// 前の録音の残りを捨てて、次の録音に使えるようにする。
    pub fn reset(&mut self) {
        while self.ring.pop().is_ok() {}
        self.broken.store(false, Ordering::Release);
    }
}
