//! フレーム位置つきのイベントを、時刻の順に並べて持つ固定容量の待ち行列。

use std::ops::Range;

/// 待ち行列に入っているイベント。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Scheduled<E> {
    /// 起きるフレーム (待ち行列を作ってからの通し番号)。
    pub frame: u64,
    pub event: E,
}

/// 待ち行列がいっぱいで入らなかったイベント。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct QueueFull<E>(pub E);

/// 固定容量の、時刻順のイベント待ち行列。
///
/// 同じフレームのイベントは、入れた順に並ぶ。[`EventQueue::process`] がブロックをイベントの位置で
/// 区切るので、同じイベントを同じフレームに入れておけば、ブロックをどう切っても同じ順・同じ位置で起きる。
#[derive(Debug)]
pub struct EventQueue<E> {
    events: Vec<Scheduled<E>>,
    capacity: usize,
    now: u64,
    dropped: u64,
}

impl<E: Copy> EventQueue<E> {
    /// `capacity` 個まで入る待ち行列を作る。確保するのはここだけ。
    #[must_use]
    pub fn new(capacity: usize) -> Self {
        Self {
            events: Vec::with_capacity(capacity),
            capacity,
            now: 0,
            dropped: 0,
        }
    }

    #[must_use]
    pub fn capacity(&self) -> usize {
        self.capacity
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.events.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.events.is_empty()
    }

    /// 次に処理するフレーム。
    #[must_use]
    pub fn now(&self) -> u64 {
        self.now
    }

    /// いっぱいで入らなかったイベントの数 (診断用)。
    #[must_use]
    pub fn dropped(&self) -> u64 {
        self.dropped
    }

    /// フレーム `frame` にイベントを入れる。もう過ぎたフレームなら、次に処理するフレームで起きる。
    ///
    /// # Errors
    ///
    /// いっぱいのとき。イベントは入らず、そのまま返る ([`EventQueue::dropped`] が 1 増える)。
    pub fn push(&mut self, frame: u64, event: E) -> Result<(), QueueFull<E>> {
        if self.events.len() >= self.capacity {
            self.dropped = self.dropped.saturating_add(1);
            return Err(QueueFull(event));
        }
        let frame = frame.max(self.now);
        let at = self.events.partition_point(|e| e.frame <= frame);
        self.events.insert(at, Scheduled { frame, event });
        Ok(())
    }

    /// 次のブロックの先頭から `offset` フレームめにイベントを入れる。
    ///
    /// # Errors
    ///
    /// [`EventQueue::push`] と同じ。
    pub fn push_at_offset(&mut self, offset: usize, event: E) -> Result<(), QueueFull<E>> {
        self.push(self.now.saturating_add(to_u64(offset)), event)
    }

    /// 入っているイベントをすべて捨て、位置を先頭に戻す。
    pub fn reset(&mut self) {
        self.events.clear();
        self.now = 0;
    }

    /// 次の `frames` フレームを、イベントの位置で区切って処理する。
    ///
    /// `f` は区間ごとに 1 回呼ばれ、「その区間の先頭で起きるイベント」と「ブロックの中での区間の範囲」を受け取る。
    /// 先にイベントを反映し、それから区間の音を作る。区間は空にならず、すき間なく並ぶ。
    /// ブロックの終わりちょうどのイベントは、次のブロックの先頭で起きる。
    pub fn process(&mut self, frames: usize, mut f: impl FnMut(Range<usize>, &[Scheduled<E>])) {
        let start = self.now;
        let end = start.saturating_add(to_u64(frames));
        let mut cursor = 0;
        let mut offset = 0;
        while offset < frames {
            let at = start.saturating_add(to_u64(offset));
            let rest = self.events.get(cursor..).unwrap_or(&[]);
            let due = rest.partition_point(|e| e.frame <= at);
            let next = rest.get(due).map_or(end, |e| e.frame.min(end));
            let segment_end = usize::try_from(next - start).unwrap_or(frames);
            f(offset..segment_end, rest.get(..due).unwrap_or(&[]));
            cursor += due;
            offset = segment_end;
        }
        self.events.drain(..cursor);
        self.now = end;
    }
}

fn to_u64(frames: usize) -> u64 {
    u64::try_from(frames).unwrap_or(u64::MAX)
}
