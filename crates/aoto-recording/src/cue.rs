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
    /// 出力のフレーム `frame` は、時刻 `at` に出る。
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
    pub fn send(&mut self, cue: Cue) {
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

    /// 境を落としたか。
    #[must_use]
    pub fn is_broken(&self) -> bool {
        self.broken.load(Ordering::Acquire)
    }

    /// 出力のコールバックが壊されたか。
    #[must_use]
    pub fn is_released(&self) -> bool {
        self.ring.is_abandoned()
    }

    /// 前の録音の残りを捨てて、次の録音に使えるようにする。
    pub fn reset(&mut self) {
        while self.ring.pop().is_ok() {}
        self.broken.store(false, Ordering::Release);
    }
}
