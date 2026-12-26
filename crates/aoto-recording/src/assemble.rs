//! 届いたブロックと、出力の時計と境から、テイクを組み立てる。
//!
//! 入力のフレームには、流れの頭から番号を振る。落としたフレームにも番号があるので、後ろの音の番号は動かない。テイクの頭の番号が
//! 決まれば ([`Assembler::decide`])、あとは番号の順に出すだけで、番号に音のないところは無音になる。
//!
//! - 境が届くまで、直近の [`PREROLL_SECONDS`] 秒だけを持っている。境が届いたら、頭が決まるまで捨てない。
//! - 終わりが分かるまでは、届いたところの [`HOLD_SECONDS`] 秒手前までしか出さない (終わりより先を書かないように)。

use std::collections::VecDeque;

use aoto_core::{
    Beats, GapReason, RecordEdge, SampleFrame, TakeEnd, TakeGap, TakeSummary, TakeTurn,
};

use crate::clock::{signed, Clock, WINDOW_NANOS};
use crate::{Block, Cue};

/// 境が届く前の音を、いつまで持っているか。
pub const PREROLL_SECONDS: u64 = 2;
/// 終わりが分かるまで、出さずに持っておく長さの逆数 (1/4 秒)。ずらしが負なら、そのぶんも足す: 終わりが、もう届いた音の中に来る。
const HOLDS_PER_SECOND: u64 = 4;
/// 入力の時刻が、番号から見込む時刻より、これだけ先へ跳んだら、デバイスが渡してこなかったとみなす。
/// 小さな跳びは、時刻のゆらぎと見分けられないので、知らせない。
pub const JUMP_NANOS: u64 = 5_000_000;
/// 時計のずれを知らせる境の逆数 (1/1000 秒)。
const SLIPS_PER_SECOND: u64 = 1_000;

/// 録音の形。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Shape {
    pub input_rate: u32,
    pub output_rate: u32,
    pub channels: u16,
    /// 利用者のずらし (入力のフレーム)。正なら、入力の、より後ろの音から始める。
    pub offset: i32,
    /// テイクの長さの上限 (フレーム)。
    pub max_frames: u64,
}

/// 出てくるもの。
#[derive(Debug, Clone, PartialEq)]
pub enum Piece {
    /// 音 (録るチャンネル数で interleaved)。入力が渡したビットのまま。
    Samples(Vec<f32>),
    /// 欠けたところ。同じ長さの無音を書く。
    Gap(TakeGap),
}

/// 持っている入力の、番号の続いた 1 切れ。
#[derive(Debug)]
struct Held {
    from: u64,
    frames: u64,
    what: What,
}

#[derive(Debug)]
enum What {
    Audio(Vec<f32>),
    Missing(GapReason),
}

#[derive(Debug)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "どれも別々に起きること (入力が終わった・出力が終わった・時刻があった・無音だった) で、組み合わせに制限がない"
)]
pub struct Assembler {
    shape: Shape,
    input: Clock,
    output: Clock,
    /// 入力デバイスと出力デバイスの遅れ (ナノ秒)。
    input_latency: u64,
    output_latency: u64,
    generation: Option<u32>,
    held: VecDeque<Held>,
    /// 次に届くフレームの番号。
    received: u64,
    edges: Vec<RecordEdge>,
    /// 最後に聞いた出力のフレームと、その拍。
    position: Option<(u64, Beats)>,
    /// テイクの頭の、入力の番号。
    start: Option<i64>,
    /// 出し終えたフレーム数。
    written: u64,
    gaps: Vec<TakeGap>,
    end: Option<TakeEnd>,
    input_ended: bool,
    output_ended: bool,
    /// どの時刻も、デバイスが言ったものだったか。
    timed: bool,
    silent: bool,
}

/// `value * to / from` を、いちばん近い整数に。
fn scaled(value: u64, to: u32, from: u32) -> u64 {
    let from = u128::from(from.max(1));
    let scaled = (u128::from(value) * u128::from(to) + from / 2) / from;
    u64::try_from(scaled).unwrap_or(u64::MAX)
}

/// 境が聞こえる、出力のフレーム。
fn heard(edge: &RecordEdge) -> u64 {
    edge.frame.get().saturating_add(u64::from(edge.latency))
}

impl Assembler {
    #[must_use]
    pub fn new(shape: Shape) -> Self {
        Self {
            shape,
            input: Clock::new(shape.input_rate),
            output: Clock::new(shape.output_rate),
            input_latency: 0,
            output_latency: 0,
            generation: None,
            held: VecDeque::new(),
            received: 0,
            edges: Vec::new(),
            position: None,
            start: None,
            written: 0,
            gaps: Vec::new(),
            end: None,
            input_ended: false,
            output_ended: false,
            timed: true,
            silent: true,
        }
    }

    /// デバイスが言う遅れ (ナノ秒)。流れが動き出すまで分からないので、頭を決めるまで、何度でも。
    pub fn set_latencies(&mut self, input: u64, output: u64) {
        self.input_latency = input;
        self.output_latency = output;
    }

    /// 出力の時計か、境。
    pub fn cue(&mut self, cue: Cue) {
        match cue {
            Cue::Clock {
                frame,
                at,
                position,
            } => {
                self.output.push(frame, at.nanos);
                self.timed &= at.timed;
                if self.end.is_none() {
                    self.position = Some((frame, position));
                }
            }
            Cue::Edge(edge) => {
                if self.end.is_none() {
                    self.end = edge.end;
                    self.edges.push(edge);
                }
            }
        }
    }

    /// 入力のブロック。
    pub fn block(&mut self, block: Block, samples: &[f32]) {
        if self.input_ended {
            return;
        }
        if *self.generation.get_or_insert(block.generation) != block.generation {
            // 別の流れの音は、番号が続かない。
            self.input_ended(0);
            return;
        }
        self.miss(block.dropped, GapReason::Overrun);
        if let (Some((frame, nanos)), true) = (self.input.last(), block.at.timed) {
            let ahead = scaled(self.received - frame, 1_000_000_000, self.shape.input_rate);
            let jump = block.at.nanos.saturating_sub(nanos.saturating_add(ahead));
            if jump >= JUMP_NANOS {
                let frames = u128::from(jump) * u128::from(self.shape.input_rate);
                let frames = (frames + 500_000_000) / 1_000_000_000;
                self.miss(u64::try_from(frames).unwrap_or(u64::MAX), GapReason::Device);
            }
        }
        self.timed &= block.at.timed;
        self.input.push(self.received, block.at.nanos);
        let frames = u64::from(block.frames);
        self.hold(frames, What::Audio(samples.to_vec()));
        if self.origin().is_none() {
            let keep = PREROLL_SECONDS * u64::from(self.shape.input_rate);
            let from = self.received.saturating_sub(keep);
            while self
                .held
                .front()
                .is_some_and(|held| held.from + held.frames <= from)
            {
                self.held.pop_front();
            }
        }
    }

    fn miss(&mut self, frames: u64, why: GapReason) {
        if frames > 0 {
            self.hold(frames, What::Missing(why));
        }
    }

    fn hold(&mut self, frames: u64, what: What) {
        self.held.push_back(Held {
            from: self.received,
            frames,
            what,
        });
        self.received = self.received.saturating_add(frames);
    }

    /// 入力は、もう来ない。`dropped` は、最後のブロックのあとに落としたフレーム数。
    pub fn input_ended(&mut self, dropped: u64) {
        if !self.input_ended {
            self.miss(dropped, GapReason::Overrun);
            self.input_ended = true;
        }
    }

    /// 出力は、もう来ない (境も)。録音が終わっていなければ、最後に聞いたところで `why` として終える。
    pub fn output_ended(&mut self, why: TakeEnd) {
        self.output_ended = true;
        self.finish(why);
    }

    /// 録音が終わっていなければ、最後に聞いたところで、`why` として終える。
    pub fn finish(&mut self, why: TakeEnd) {
        if self.end.is_some() {
            return;
        }
        self.end = Some(why);
        if let Some(edge) = self.closing(Some(why)) {
            self.edges.push(edge);
        }
    }

    /// 開いたままの周を、最後に聞いたところで閉じる印。
    fn closing(&self, end: Option<TakeEnd>) -> Option<RecordEdge> {
        let opened = self.edges.last().filter(|edge| edge.opened.is_some())?;
        let (frame, position) = self.position?;
        Some(RecordEdge {
            frame: SampleFrame::new(frame.max(opened.frame.get())),
            latency: opened.latency,
            closed: Some(position.max(opened.opened?)),
            complete: false,
            opened: None,
            end,
        })
    }

    /// 最初に録り始めたところ (聞こえる、出力のフレーム)。
    fn origin(&self) -> Option<u64> {
        self.edges
            .iter()
            .find(|edge| edge.opened.is_some())
            .map(heard)
    }

    /// 境の、テイクの頭からのフレーム。
    fn place(&self, origin: u64, edge: &RecordEdge) -> u64 {
        let after = heard(edge).saturating_sub(origin);
        scaled(after, self.shape.input_rate, self.shape.output_rate)
    }

    /// テイクの長さ。終わりが分かっていなければ `None`。
    fn total(&self) -> Option<u64> {
        self.end?;
        let origin = self.origin()?;
        let closed = self.edges.iter().rev().find(|edge| edge.closed.is_some());
        let total = closed.map_or(0, |edge| self.place(origin, edge));
        Some(total.min(self.shape.max_frames))
    }

    /// 出力のフレーム `frame` が聞こえたとき、マイクに届いていた入力の番号。
    fn input_at(&self, frame: u64) -> Option<i64> {
        let at = self.output.nanos_of(frame)?;
        let latency = signed(self.output_latency).saturating_add(signed(self.input_latency));
        self.input.frame_at(at.saturating_add(latency))
    }

    /// テイクの頭を決める。前後の時計の点がそろうまでは `None`。
    fn decide(&mut self) -> Option<i64> {
        if self.start.is_some() {
            return self.start;
        }
        let origin = self.origin()?;
        let enough = origin.saturating_add(u64::from(self.shape.output_rate));
        let heard_enough = self.output.last().is_some_and(|(frame, _)| frame >= enough);
        if !heard_enough && !self.output_ended {
            return None;
        }
        let at = self.output.nanos_of(origin).unwrap_or(0);
        let latency = self.output_latency.saturating_add(self.input_latency);
        let enough = at
            .saturating_add(signed(latency))
            .saturating_add(signed(WINDOW_NANOS));
        let captured_enough = self
            .input
            .last()
            .is_some_and(|(_, nanos)| signed(nanos) >= enough);
        if !captured_enough && !self.input_ended {
            return None;
        }
        // 点が 1 つもないのは、音が 1 つも届かずに終わったとき。
        let start = self.input_at(origin).unwrap_or(0);
        self.start = Some(start.saturating_add(i64::from(self.shape.offset)));
        self.start
    }

    /// いま出してよい、テイクのフレーム数。
    fn limit(&self, start: i64) -> u64 {
        let received = signed(self.received).saturating_sub(start);
        let received = u64::try_from(received).unwrap_or(0);
        if let Some(total) = self.total() {
            return total.min(received);
        }
        let hold = u64::from(self.shape.input_rate) / HOLDS_PER_SECOND;
        let early = u64::from(self.shape.offset.min(0).unsigned_abs());
        let hold = if self.input_ended { 0 } else { hold + early };
        received.saturating_sub(hold).min(self.shape.max_frames)
    }

    /// 次に書くもの。まだなければ `None`。
    pub fn next_piece(&mut self) -> Option<Piece> {
        let start = self.decide()?;
        let left = self.limit(start).checked_sub(self.written)?;
        if left == 0 {
            if self.written >= self.shape.max_frames {
                // 上限を越えて続くはずだった。
                if self.end.is_none() {
                    self.finish(TakeEnd::TooLong);
                }
            }
            return None;
        }
        let from = start.saturating_add(signed(self.written));
        let Ok(at) = u64::try_from(from) else {
            return Some(self.gap(from.unsigned_abs().min(left), GapReason::Early));
        };
        while self
            .held
            .front()
            .is_some_and(|held| held.from + held.frames <= at)
        {
            self.held.pop_front();
        }
        let held = self.held.front()?;
        if held.from > at {
            let frames = (held.from - at).min(left);
            return Some(self.gap(frames, GapReason::Early));
        }
        let skip = at - held.from;
        let frames = (held.frames - skip).min(left);
        match &held.what {
            What::Missing(why) => {
                let why = *why;
                Some(self.gap(frames, why))
            }
            What::Audio(samples) => {
                let channels = usize::from(self.shape.channels);
                let index = |frame: u64| usize::try_from(frame).unwrap_or(usize::MAX) * channels;
                let range = index(skip)..index(skip + frames);
                let samples = samples.get(range).unwrap_or_default().to_vec();
                self.silent &= samples.iter().all(|sample| *sample == 0.0);
                self.written += frames;
                Some(Piece::Samples(samples))
            }
        }
    }

    fn gap(&mut self, frames: u64, why: GapReason) -> Piece {
        let gap = TakeGap {
            at: self.written,
            frames,
            why,
        };
        self.written += frames;
        gap.append(&mut self.gaps);
        Piece::Gap(gap)
    }

    /// 出すものを出し終えたか ([`next_piece`](Self::next_piece) が `None` を返したあとで見る)。
    #[must_use]
    pub fn is_done(&self) -> bool {
        match self.origin() {
            None => self.end.is_some() || self.input_ended,
            // 頭が決まるのは、入力が終わったあとのこともある (出力の時計の点を待つ)。
            Some(_) => {
                self.start.is_some()
                    && (self.input_ended || self.total().is_some_and(|total| self.written >= total))
            }
        }
    }

    /// 録音が終わる理由が決まっているか (音は、まだ届いていないかもしれない)。
    #[must_use]
    pub const fn end(&self) -> Option<TakeEnd> {
        self.end
    }

    /// 1 度でも録り始めたか。
    #[must_use]
    pub fn has_begun(&self) -> bool {
        self.origin().is_some()
    }

    /// 欠けたところ (出した順)。`frames` より後ろは除く。
    #[must_use]
    pub fn gaps(&self, frames: u64) -> Vec<TakeGap> {
        let mut gaps: Vec<TakeGap> = self
            .gaps
            .iter()
            .filter(|gap| gap.at < frames)
            .map(|gap| TakeGap {
                frames: gap.frames.min(frames - gap.at),
                ..*gap
            })
            .collect();
        if let Some(total) = self.total().filter(|total| *total > frames) {
            gaps.push(TakeGap {
                at: frames,
                frames: total - frames,
                why: GapReason::Cut,
            });
        }
        gaps
    }

    /// 周の並び。テイクが `frames` フレームで終わっているとして。
    #[must_use]
    pub fn turns(&self, frames: u64) -> Vec<TakeTurn> {
        let Some(origin) = self.origin() else {
            return Vec::new();
        };
        let mut turns = Vec::new();
        let mut open: Option<(u64, Beats)> = None;
        let closing = self.closing(None);
        for edge in self.edges.iter().chain(&closing) {
            let place = self.place(origin, edge);
            if let (Some((start, from)), Some(to)) = (open.take(), edge.closed) {
                let whole = place - start;
                let kept = whole.min(frames.saturating_sub(start));
                if kept > 0 {
                    let beats = to.to_f64() - from.to_f64();
                    turns.push(TakeTurn {
                        number: u32::try_from(turns.len() + 1).unwrap_or(u32::MAX),
                        start,
                        frames: kept,
                        beats: if kept == whole {
                            beats
                        } else {
                            beats * kept as f64 / whole as f64
                        },
                        complete: edge.complete && kept == whole,
                    });
                }
            }
            open = edge.opened.map(|beat| (place, beat));
        }
        turns
    }

    /// テイクが `frames` フレームで終わったときの、まとめ。`failed` は、書く側で終わった理由。
    #[must_use]
    pub fn summary(&self, frames: u64, failed: Option<TakeEnd>) -> TakeSummary {
        let turns = self.turns(frames);
        let short = self.total().is_none_or(|total| self.written < total);
        let end = failed
            .or((short && self.input_ended).then_some(TakeEnd::InputLost))
            .or(self.end)
            .unwrap_or(TakeEnd::InputLost);
        let complete = turns.iter().rfind(|turn| turn.complete);
        let longest = turns.iter().max_by_key(|turn| turn.frames);
        let slip = self.slip(frames);
        let bound = u64::from(self.shape.input_rate) / SLIPS_PER_SECOND;
        TakeSummary {
            end,
            turns: u32::try_from(turns.len()).unwrap_or(u32::MAX),
            clip: complete.or(longest).copied(),
            timed: self.timed,
            slip_frames: slip,
            drifted: slip.is_some_and(|slip| slip.unsigned_abs() > bound),
            silent: self.silent && frames > 0,
        }
    }

    /// テイクの `frames` フレームめで、入力の時計が出力の時計よりどれだけ進んでいたか。
    fn slip(&self, frames: u64) -> Option<i64> {
        let start = self.start.filter(|_| self.timed)?;
        let frames = frames.min(self.written);
        let after = scaled(frames, self.shape.output_rate, self.shape.input_rate);
        let real = self.input_at(self.origin()?.saturating_add(after))?;
        let real = real.saturating_add(i64::from(self.shape.offset));
        Some(real - start.saturating_add(signed(frames)))
    }
}
