//! 届いたブロックと、出力の時計と境から、テイクを組み立てる。
//!
//! # 入力の番号
//!
//! 入力のフレームには、流れの頭から番号を振る。落としたフレームにも番号があるので、後ろの音の番号は動かない。テイクの頭の番号が
//! 決まれば ([`Assembler::decide`])、出力のどのフレームにも、入力の番号が 1 つ決まる。番号に音のないところは、無音になる。
//!
//! # 出力が確かめたところまで
//!
//! テイクは、開いた区間 ([`Interval`]) を順につないだもの。区間を開くのも閉じるのも、出力の側から順に届く境だけで、時計の点
//! `(フレーム, 時刻)` が届いたら、そのフレームより前の境は、もう全部届いている (**確かめたところ**)。だから、
//!
//! - 閉じた区間は、その長さだけを書く。区間と区間のあいだ (パンチの外) は、書かない。
//! - 開いている区間は、確かめたところまでを書く。その先は、もっと前で終わったと、あとから届くかもしれない。
//! - 順序の壊れた境が届いたら、位置を決められないので、そこまでで終える。
//!
//! # 結果
//!
//! 頼まれた長さ ([`Assembler::requested`]) と、書いた長さを、別に数える。書いた長さが足りなければ、終わりの理由にも、欠け
//! ([`GapReason::Cut`]) にも、必ず出る。
//!
//! # 時刻の跳び
//!
//! 時刻が見込みから [`JUMP_NANOS`] 以上外れても、1 点では決めない。[`POINTS_FOR_JUMP`] 点続けて外れていたら、デバイスが渡して
//! こなかったとみなす。戻ったら、その点の時刻だけを捨てる。

use std::collections::VecDeque;

use aoto_core::{Beats, GapReason, RecordEdge, TakeEnd, TakeGap, TakeSummary, TakeTurn};

use crate::clock::{signed, Clock, WINDOW_NANOS};
use crate::{Block, Cue};

/// 境が届く前の音を、いつまで持っているか。
pub const PREROLL_SECONDS: u64 = 2;
/// 入力の時刻が、番号から見込む時刻より、これだけ跳んだら、デバイスが渡してこなかったと疑う。
/// 小さな跳びは、時刻のゆらぎと見分けられないので、知らせない。
pub const JUMP_NANOS: u64 = 5_000_000;
/// 跳んだまま、何点続いたら決めるか。
const POINTS_FOR_JUMP: usize = 3;
/// 片方の流れだけが、これだけ黙っていたら、止まったものとする。片方の音か境を待って、もう片方をためこみ続けないため。
pub const STALL_NANOS: u64 = 3_000_000_000;
/// 時計のずれを知らせる境の逆数 (1/1000 秒)。
const SLIPS_PER_SECOND: u64 = 1_000;

/// 録音の形。録るチャンネルの数は、ここにはない: 列 ([`crate::Pick`]) だけが決める。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Shape {
    pub input_rate: u32,
    pub output_rate: u32,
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

/// 録る区間: ループの 1 周か、パンチの 1 回。
#[derive(Debug, Clone, Copy)]
struct Interval {
    /// 開いた、出力のフレームと拍。
    opened: u64,
    beat: Beats,
    /// 開いたときの、曲の遅れ。区間のあいだに変わっても、区間の長さは、鳴らしたフレームの数。
    latency: u32,
    /// テイクの頭からのフレーム。
    start: u64,
    closed: Option<Extent>,
}

/// 区間が、どこまで続いたか (テイクのフレームの数と、終わりの拍)。
#[derive(Debug, Clone, Copy)]
struct Extent {
    frames: u64,
    beat: Beats,
    complete: bool,
}

impl Interval {
    /// 頭が聞こえる、出力のフレーム。
    fn heard(&self) -> u64 {
        self.opened.saturating_add(u64::from(self.latency))
    }
}

#[derive(Debug)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "どれも別々に起きること (入力が終わった・出力が終わった・時刻があった・無音だった) で、組み合わせに制限がない"
)]
pub struct Assembler {
    shape: Shape,
    channels: u16,
    input: Clock,
    output: Clock,
    generation: Option<u32>,
    held: VecDeque<Held>,
    /// 次に届くフレームの番号。
    received: u64,
    /// 時刻が跳んだので、番号を決めずに待たせているブロックと、その跳び (ナノ秒)。
    doubted: Vec<(Block, Vec<f32>, i64)>,
    /// 最後に番号を決めたブロックの時刻は、デバイスが言ったものか。
    measured: bool,
    intervals: Vec<Interval>,
    /// いま書いている区間。
    reading: usize,
    /// 境を全部聞いたと言える、出力のフレームと、その拍。
    confirmed: Option<(u64, Beats)>,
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
    input_quiet: Quiet,
    output_quiet: Quiet,
}

/// 片方の流れが、いつから黙っているか (もう片方の時計で)。
#[derive(Debug, Default)]
struct Quiet {
    heard: bool,
    since: Option<u64>,
}

impl Quiet {
    /// もう片方の時計が `now`。黙っている長さが [`STALL_NANOS`] に届いたか。
    fn is_stalled(&mut self, now: Option<u64>) -> bool {
        if std::mem::take(&mut self.heard) || self.since.is_none() {
            self.since = now;
        }
        matches!((self.since, now), (Some(since), Some(now)) if now.saturating_sub(since) >= STALL_NANOS)
    }
}

/// `value * to / from` を、いちばん近い整数に。
fn scaled(value: u64, to: u32, from: u32) -> u64 {
    let from = u128::from(from.max(1));
    let scaled = (u128::from(value) * u128::from(to) + from / 2) / from;
    u64::try_from(scaled).unwrap_or(u64::MAX)
}

impl Assembler {
    /// 1 フレームに `channels` 個のサンプルが並ぶ入力のためのもの。
    #[must_use]
    pub fn new(shape: Shape, channels: u16) -> Self {
        Self {
            shape,
            channels,
            input: Clock::new(shape.input_rate),
            output: Clock::new(shape.output_rate),
            generation: None,
            held: VecDeque::new(),
            received: 0,
            doubted: Vec::new(),
            measured: false,
            intervals: Vec::new(),
            reading: 0,
            confirmed: None,
            start: None,
            written: 0,
            gaps: Vec::new(),
            end: None,
            input_ended: false,
            output_ended: false,
            timed: true,
            silent: true,
            input_quiet: Quiet::default(),
            output_quiet: Quiet::default(),
        }
    }

    /// 出力の時計か、境。
    pub fn cue(&mut self, cue: Cue) {
        self.output_quiet.heard = true;
        match cue {
            Cue::Clock {
                frame,
                at,
                position,
            } => {
                self.output.push(frame, at.nanos);
                self.timed &= at.timed;
                if self.end.is_none() {
                    self.confirmed = Some((frame, position));
                }
            }
            Cue::Edge(edge) => {
                if self.end.is_none() {
                    self.edge(&edge);
                }
            }
        }
    }

    fn edge(&mut self, edge: &RecordEdge) {
        let frame = edge.frame.get();
        let open = self.open().is_some();
        let ordered = self.confirmed.is_none_or(|(upto, _)| frame >= upto)
            && edge.closed.is_some() == open
            && !(edge.opened.is_some() && edge.end.is_some());
        if !ordered {
            self.output_ended(TakeEnd::OutputLost);
            return;
        }
        if let Some(beat) = edge.closed {
            self.close(frame, beat, edge.complete);
        }
        if let Some(beat) = edge.opened {
            self.intervals.push(Interval {
                opened: frame,
                beat,
                latency: edge.latency,
                start: self.requested(),
                closed: None,
            });
        }
        if let Some(beat) = edge.opened.or(edge.closed) {
            self.confirmed = Some((frame, beat));
        }
        self.end = edge.end;
    }

    /// 開いている区間。
    fn open(&self) -> Option<Interval> {
        self.intervals
            .last()
            .filter(|last| last.closed.is_none())
            .copied()
    }

    fn close(&mut self, frame: u64, beat: Beats, complete: bool) {
        let Some(open) = self.open() else {
            return;
        };
        let closed = Extent {
            frames: self.length(&open, frame),
            beat: beat.max(open.beat),
            complete,
        };
        if let Some(last) = self.intervals.last_mut() {
            last.closed = Some(closed);
        }
    }

    /// 出力のフレーム `frame` が聞こえるところの、テイクの頭からの、入力のフレーム数 (最初の区間の頭より前なら負)。
    fn place(&self, frame: u64) -> i64 {
        let origin = self.intervals.first().map_or(0, Interval::heard);
        let of = |frames| {
            signed(scaled(
                frames,
                self.shape.input_rate,
                self.shape.output_rate,
            ))
        };
        match frame.checked_sub(origin) {
            Some(after) => of(after),
            None => -of(origin - frame),
        }
    }

    /// 区間 `interval` の、出力のフレーム `upto` までの長さ。
    fn length(&self, interval: &Interval, upto: u64) -> u64 {
        let end = upto.saturating_add(u64::from(interval.latency));
        let frames = self.place(end) - self.place(interval.heard());
        u64::try_from(frames).unwrap_or(0)
    }

    /// 区間が、どこまで続いたか。開いていれば、確かめたところまで。
    fn extent(&self, interval: &Interval) -> Extent {
        interval.closed.unwrap_or_else(|| {
            let (frame, beat) = self.confirmed.unwrap_or((interval.opened, interval.beat));
            Extent {
                frames: self.length(interval, frame),
                beat: beat.max(interval.beat),
                complete: false,
            }
        })
    }

    /// 録るはずの長さ: 区間の長さの合計。書けた長さとも、上限とも、別に数える。
    #[must_use]
    pub fn requested(&self) -> u64 {
        self.intervals.last().map_or(0, |last| {
            last.start.saturating_add(self.extent(last).frames)
        })
    }

    /// 入力のブロック。
    pub fn block(&mut self, block: Block, samples: &[f32]) {
        self.input_quiet.heard = true;
        if self.input_ended {
            return;
        }
        if *self.generation.get_or_insert(block.generation) != block.generation {
            // 別の流れの音は、番号が続かない。
            self.input_ended(0);
            return;
        }
        self.timed &= block.at.timed;
        let jump = self.jump(&block);
        if jump.unsigned_abs() >= JUMP_NANOS {
            self.doubt(block, samples.to_vec(), jump);
        } else {
            // 戻ってきた。待たせていたぶんは、時刻だけが外れていた。
            self.trust();
            self.take(&block, samples.to_vec(), true);
        }
        self.forget();
    }

    /// ブロックの時刻が、番号から見込む時刻より、どれだけ先か (待たせているものの後ろに続くとして)。
    fn jump(&self, block: &Block) -> i64 {
        // 見積もりの時刻と、デバイスの言う時刻は、比べられない。
        let Some((frame, nanos)) = self.input.last().filter(|_| self.measured) else {
            return 0;
        };
        if !block.at.timed {
            return 0;
        }
        let waiting = self
            .doubted
            .iter()
            .map(|(block, ..)| block.dropped + u64::from(block.frames));
        let next = self.received + waiting.sum::<u64>() + block.dropped;
        let ahead = scaled(next - frame, 1_000_000_000, self.shape.input_rate);
        signed(block.at.nanos).saturating_sub(signed(nanos.saturating_add(ahead)))
    }

    fn doubt(&mut self, block: Block, samples: Vec<f32>, jump: i64) {
        if self
            .doubted
            .iter()
            .any(|(.., first)| (*first < 0) != (jump < 0))
        {
            self.trust();
        }
        self.doubted.push((block, samples, jump));
        if self.doubted.len() >= POINTS_FOR_JUMP {
            self.believe();
        }
    }

    /// 待たせているブロックを、前の音に続くものとして受け取る。時刻は使わない。
    fn trust(&mut self) {
        for (block, samples, _) in std::mem::take(&mut self.doubted) {
            self.take(&block, samples, false);
        }
    }

    /// 跳びが続いたので、最初のブロックの前が欠けていたとする。残りは、そこから見直す。
    fn believe(&mut self) {
        let least = self.doubted.iter().map(|(.., jump)| *jump).min();
        let nanos = u64::try_from(least.unwrap_or(0)).unwrap_or(0);
        let mut waiting = std::mem::take(&mut self.doubted).into_iter();
        if let Some((first, samples, _)) = waiting.next() {
            // 時刻が戻ったのなら、足すものはない。番号はそのままで、時計だけが動く。
            let lost = scaled(nanos, self.shape.input_rate, 1_000_000_000);
            self.miss(lost, GapReason::Device);
            self.take(&first, samples, true);
        }
        for (block, samples, _) in waiting {
            self.block(block, &samples);
        }
    }

    /// ブロックに番号を振る。`true` なら、時刻も時計の点にする。
    fn take(&mut self, block: &Block, samples: Vec<f32>, timely: bool) {
        self.miss(block.dropped, GapReason::Overrun);
        if timely {
            self.input.push(self.received, block.at.nanos);
            self.measured = block.at.timed;
        }
        self.hold(u64::from(block.frames), What::Audio(samples));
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

    /// もう使わない音を捨てる。
    fn forget(&mut self) {
        let from = if self.intervals.is_empty() {
            let keep = PREROLL_SECONDS * u64::from(self.shape.input_rate);
            self.received.saturating_sub(keep)
        } else if let Some(start) = self.start {
            // これから書く区間の頭か、書いている途中のところ。遅れが減ると、次の区間の頭は、いまより前に来る。
            let ahead = self.intervals.iter().skip(self.reading + 1);
            let ahead = ahead.map(|next| self.place(next.heard()));
            // これから開く区間の頭は、確かめたところより前にはならない。
            let later = self
                .confirmed
                .filter(|_| self.end.is_none())
                .map(|(frame, _)| self.place(frame));
            let now = self.intervals.get(self.reading).map(|interval| {
                let done = signed(self.written.saturating_sub(interval.start));
                self.place(interval.heard()).saturating_add(done)
            });
            let first = ahead.chain(later).chain(now).min();
            let first = first.map_or(signed(self.received), |first| start.saturating_add(first));
            u64::try_from(first).unwrap_or(0)
        } else {
            0
        };
        while self
            .held
            .front()
            .is_some_and(|held| held.from + held.frames <= from)
        {
            self.held.pop_front();
        }
    }

    /// 入力は、もう来ない。`dropped` は、最後のブロックのあとに落としたフレーム数。
    pub fn input_ended(&mut self, dropped: u64) {
        if !self.input_ended {
            self.input_ended = true;
            self.trust();
            self.miss(dropped, GapReason::Overrun);
        }
    }

    /// 出力は、もう来ない (境も)。録音が終わっていなければ、確かめたところで `why` として終える。
    pub fn output_ended(&mut self, why: TakeEnd) {
        self.output_ended = true;
        self.finish(why);
    }

    /// 届いているものを全部渡したあとで呼ぶ。片方の流れだけが長く黙っていたら、終わったものとする。
    /// `dropped` は、入力の最後のブロックのあとに落としたフレーム数。両方が止まったことは、ここでは分からない (呼び手が知らせる)。
    pub fn settle(&mut self, dropped: u64) {
        let input = self.input.last().map(|(_, nanos)| nanos);
        let output = self.output.last().map(|(_, nanos)| nanos);
        if self.input_quiet.is_stalled(output) {
            self.input_ended(dropped);
        }
        if self.output_quiet.is_stalled(input) {
            self.output_ended(TakeEnd::OutputLost);
        }
    }

    /// 録音が終わっていなければ、確かめたところで、`why` として終える。
    pub fn finish(&mut self, why: TakeEnd) {
        if self.end.is_some() {
            return;
        }
        self.end = Some(why);
        if let Some((frame, beat)) = self.confirmed {
            self.close(frame, beat, false);
        }
    }

    /// 出力のフレーム `frame` が聞こえた時刻に、マイクに届いた音の番号 (ずらしの前)。
    fn input_at(&self, frame: u64) -> Option<i64> {
        self.input.frame_at(self.output.nanos_of(frame)?)
    }

    /// テイクの頭を決める。前後の時計の点がそろうまでは `None`。
    fn decide(&mut self) -> Option<i64> {
        if self.start.is_some() {
            return self.start;
        }
        let origin = self.intervals.first()?.heard();
        let enough = origin.saturating_add(u64::from(self.shape.output_rate));
        let heard_enough = self.output.last().is_some_and(|(frame, _)| frame >= enough);
        if !heard_enough && !self.output_ended {
            return None;
        }
        let at = self.output.nanos_of(origin).unwrap_or(0);
        let enough = at.saturating_add(signed(WINDOW_NANOS));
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

    /// 次に書くもの。まだなければ `None`。
    pub fn next_piece(&mut self) -> Option<Piece> {
        let start = self.decide()?;
        let (interval, left) = loop {
            let interval = *self.intervals.get(self.reading)?;
            let upto = interval.start + self.extent(&interval).frames;
            if self.written < upto {
                break (interval, upto - self.written);
            }
            interval.closed?;
            self.reading += 1;
        };
        let left = left.min(self.shape.max_frames.saturating_sub(self.written));
        if left == 0 {
            // 上限を越えて続くはずだった。
            self.finish(TakeEnd::TooLong);
            return None;
        }
        let from = start
            .saturating_add(self.place(interval.heard()))
            .saturating_add(signed(self.written - interval.start));
        let Ok(at) = u64::try_from(from) else {
            return Some(self.gap(from.unsigned_abs().min(left), GapReason::Early));
        };
        let left = left.min(self.received.saturating_sub(at));
        let index = self
            .held
            .partition_point(|held| held.from + held.frames <= at);
        let held = self.held.get(index).filter(|_| left > 0)?;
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
                let channels = usize::from(self.channels);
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
        if self.input_ended && (self.end.is_some() || self.has_passed()) {
            // 頭が決まるのは、入力が終わったあとのこともある (出力の時計の点を待つ)。
            return self.start.is_some() || !self.has_begun();
        }
        self.end.is_some()
            && (!self.has_begun()
                || self.start.is_some()
                    && self.written >= self.requested().min(self.shape.max_frames))
    }

    /// 終わった入力の、最後の音のところまで、出力の側が確かめたか。
    fn has_passed(&self) -> bool {
        let Some((frame, _)) = self.confirmed else {
            return true;
        };
        self.input_at(frame).is_none_or(|at| {
            at.saturating_add(i64::from(self.shape.offset)) >= signed(self.received)
        })
    }

    /// 録音が終わる理由が決まっているか (音は、まだ届いていないかもしれない)。
    #[must_use]
    pub const fn end(&self) -> Option<TakeEnd> {
        self.end
    }

    /// 1 度でも録り始めたか。
    #[must_use]
    pub fn has_begun(&self) -> bool {
        !self.intervals.is_empty()
    }

    /// 欠けたところ (出した順)。テイクが `frames` フレームで終わっているとして: 録るはずだった残りも、欠けに入れる。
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
        let missing = self.requested().saturating_sub(frames);
        if missing > 0 {
            gaps.push(TakeGap {
                at: frames,
                frames: missing,
                why: GapReason::Cut,
            });
        }
        gaps
    }

    /// 周の並び。テイクが `frames` フレームで終わっているとして。
    #[must_use]
    pub fn turns(&self, frames: u64) -> Vec<TakeTurn> {
        let whole = self.intervals.iter().map(|interval| {
            let extent = self.extent(interval);
            (interval, extent)
        });
        let mut turns: Vec<TakeTurn> = whole
            .filter(|(_, extent)| extent.frames > 0)
            .zip(1..)
            .map(|((interval, extent), number)| TakeTurn {
                number,
                start: interval.start,
                frames: extent.frames,
                beats: extent.beat.to_f64() - interval.beat.to_f64(),
                complete: extent.complete,
            })
            .collect();
        TakeTurn::cut(&mut turns, frames);
        turns
    }

    /// テイクが `frames` フレームで終わったときの、まとめ。`failed` は、書く側で終わった理由。
    #[must_use]
    pub fn summary(&self, frames: u64, failed: Option<TakeEnd>) -> TakeSummary {
        let turns = self.turns(frames);
        let requested = self.requested();
        let short = self.written < requested.min(self.shape.max_frames);
        let end = failed
            .or((short && self.input_ended).then_some(TakeEnd::InputLost))
            .or((requested > self.shape.max_frames).then_some(TakeEnd::TooLong))
            .or(self.end)
            .unwrap_or(TakeEnd::InputLost);
        let slip = self.slip(frames);
        let bound = u64::from(self.shape.input_rate) / SLIPS_PER_SECOND;
        TakeSummary {
            end,
            turns: u32::try_from(turns.len()).unwrap_or(u32::MAX),
            clip: TakeTurn::pick(&turns),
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
        let last = self
            .intervals
            .iter()
            .rfind(|interval| interval.start <= frames)?;
        let inside = scaled(
            frames - last.start,
            self.shape.output_rate,
            self.shape.input_rate,
        );
        let heard = last.heard().saturating_add(inside);
        let real = self.input_at(heard)?;
        let real = real.saturating_add(i64::from(self.shape.offset));
        Some(real - start.saturating_add(self.place(heard)))
    }
}
