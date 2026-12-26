//! 入力のコールバックから、書くスレッドまで: 決まった大きさの、待たない列。
//!
//! コールバック ([`Capturer::fill`]) は、選ばれたチャンネルを写して、見出し (時刻・流れの世代・その前に落としたフレーム数) を
//! 1 つ付けるだけ。確保も、待ちも、I/O もしない。列がいっぱいなら、そのコールバックのぶんを丸ごと落とし、**数を次の見出しに書く**:
//! 落としたことと、その長さは、必ず伝わる。
//!
//! 列の置き場を解放するのは、受け手 ([`Captured`]) の側。コールバックの側が先に壊されてから捨てる ([`Captured::is_released`])。

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use rtrb::{Consumer, Producer, RingBuffer};

use crate::Instant;

/// 録るチャンネル: デバイスの `first` 番め (0 始まり) から `count` 個 (1 か 2)。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pick {
    pub first: u16,
    pub count: u16,
}

/// コールバック 1 回ぶんの見出し。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Block {
    /// 頭のフレームがマイクに届いた時刻 (補正済み。[`crate`] の「時刻」)。
    pub at: Instant,
    /// どの流れのものか。
    pub generation: u32,
    pub frames: u32,
    /// このブロックのすぐ前に、落としたフレーム数。
    pub dropped: u64,
}

/// コールバックの側。
pub struct Capturer {
    samples: Producer<f32>,
    blocks: Producer<Block>,
    /// デバイスのチャンネル数 (1 以上)。
    channels: usize,
    pick: Pick,
    generation: u32,
    /// まだどの見出しにも書いていない、落としたフレーム数。
    dropped: Arc<AtomicU64>,
}

/// 書くスレッドの側。
pub struct Captured {
    samples: Consumer<f32>,
    blocks: Consumer<Block>,
    pick: Pick,
    dropped: Arc<AtomicU64>,
}

/// 見出しの列の長さ。
const BLOCKS: usize = 8_192;

/// `channels` チャンネルのデバイスから `pick` を録る列。`frames` フレームぶん貯められる。
#[must_use]
pub fn capture(channels: u16, pick: Pick, generation: u32, frames: usize) -> (Capturer, Captured) {
    let (audio_in, audio_out) = RingBuffer::new(frames * usize::from(pick.count));
    let (heads_in, heads_out) = RingBuffer::new(BLOCKS);
    let dropped = Arc::new(AtomicU64::new(0));
    let device = Capturer {
        samples: audio_in,
        blocks: heads_in,
        channels: usize::from(channels.max(1)),
        pick,
        generation,
        dropped: Arc::clone(&dropped),
    };
    let writer = Captured {
        samples: audio_out,
        blocks: heads_out,
        pick,
        dropped,
    };
    (device, writer)
}

impl Capturer {
    /// デバイスが渡してきた `data` (デバイスのチャンネル数で interleaved)。頭のフレームの時刻は `at`。
    pub fn fill(&mut self, data: &[f32], at: Instant) {
        let frames = data.len() / self.channels;
        if frames == 0 {
            return;
        }
        let first = usize::from(self.pick.first);
        let picked = first..first + usize::from(self.pick.count);
        let wide = frames as u64;
        let room = !self.blocks.is_full();
        let chunk = match self.samples.write_chunk_uninit(frames * picked.len()) {
            Ok(chunk) if room => chunk,
            _ => {
                self.dropped.fetch_add(wide, Ordering::Relaxed);
                return;
            }
        };
        let frames_of = data.chunks_exact(self.channels);
        // デバイスにないチャンネルは、選べない (設定が断る)。それでも来たら、長さを変えないように 0 とする。
        let samples = frames_of.flat_map(|frame| {
            picked
                .clone()
                .map(move |channel| frame.get(channel).copied().unwrap_or(0.0))
        });
        chunk.fill_from_iter(samples);
        let block = Block {
            at,
            generation: self.generation,
            frames: u32::try_from(frames).unwrap_or(u32::MAX),
            dropped: self.dropped.swap(0, Ordering::Relaxed),
        };
        // 空きは上で確かめてあり、入れるのはここだけなので、必ず入る。
        if self.blocks.push(block).is_err() {
            self.dropped.fetch_add(block.dropped, Ordering::Relaxed);
        }
    }
}

impl Captured {
    /// 届いている次のブロック。音は `samples` に入れ替える。
    pub fn pop(&mut self, samples: &mut Vec<f32>) -> Option<Block> {
        let block = self.blocks.pop().ok()?;
        samples.clear();
        let count = usize::try_from(block.frames).ok()? * usize::from(self.pick.count);
        if let Ok(chunk) = self.samples.read_chunk(count) {
            samples.extend(chunk);
        }
        Some(block)
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.blocks.is_empty()
    }

    /// 録っているチャンネルの数。
    #[must_use]
    pub const fn channels(&self) -> u16 {
        self.pick.count
    }

    /// 最後のブロックのあとに落としたフレーム数。流れが止まってから読む。
    #[must_use]
    pub fn dropped_since(&self) -> u64 {
        self.dropped.load(Ordering::Relaxed)
    }

    /// コールバックが壊されたか。真になってから捨てれば、列の置き場を解放するのは、捨てたスレッドになる。
    #[must_use]
    pub fn is_released(&self) -> bool {
        self.blocks.is_abandoned()
            && self.samples.is_abandoned()
            && Arc::strong_count(&self.dropped) == 1
    }
}
