//! 録音 1 回ぶんを、組にして渡す。デバイスを持つ側が忘れると音の位置が狂うことは、ここの型が引き受ける。
//!
//! ```text
//!  record(Format) ─┬─ InputSide   入力のコールバックへ。渡せる時刻は Microphone だけ
//!                  ├─ OutputSide  出力のコールバックへ。渡せる時刻は Speaker だけ。終わりの印のあとも 1.5 秒、自分で点を送る
//!                  └─ Reel        書くスレッドへ。録るチャンネルの数とレートは、列そのものから読む ─▶ Tape
//! ```
//!
//! まだ何も届いていない入力は、開いている途中か、開けなかったか。どちらかは、開いている側しか知らない: 列が壊れても、
//! [`Line::input_closed`] と言われるまでは終えない (理由の決まらないうちに、終わったと知らせない)。
//!
//! どちらかの流れが止まったことは、3 つの道で伝わる: 流れの側が壊れれば列が知らせ、分かっている側は [`Line`] で言い、誰も何も
//! 言わなくても、[`QUIET`] のあいだ何も届かなければ [`Tape`] が自分で終える。だから、録音が終わらずに残ることはない。

use std::sync::atomic::{AtomicBool, AtomicU64, AtomicU8, Ordering};
use std::sync::Arc;
use std::time::Duration;

use aoto_core::{Beats, RecordEdge, TakeEnd, MAX_ASSET_BYTES};

use crate::{
    capture, cues, Captured, Capturer, Cue, CueSender, Cues, Instant, Outcome, Pick, Recorder,
    Shape, Sink, State,
};

/// 録音が始まったあと、どちらの流れからも何も届かないまま、これだけたったら終える。
pub const QUIET: Duration = Duration::from_secs(3);

/// 書くスレッドが止まっていても、入力を貯めておける長さ (秒)。
const BUFFERED_SECONDS: usize = 4;

/// 終わりの印のあと、時計の点を送り続ける長さ (ミリ秒)。頭の位置とずれは、前後 1 秒の点から決まる。
const TAIL_MS: u64 = 1_500;

/// 取り込むときに付くヘッダーのために、音声ファイルの大きさの上限から空けておくバイト数。
const HEADER_BYTES: u64 = 4_096;

/// 音がマイクに届いた時刻。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Microphone(Instant);

impl Microphone {
    /// ホストの時計の時刻 (ナノ秒)。
    #[must_use]
    pub const fn nanos(self) -> u64 {
        self.0.nanos
    }

    /// バッファの頭のフレームがマイクに届いた時刻 (cpal の `capture`: デバイスの遅れを引いてあるもの)。
    #[must_use]
    pub const fn reached_at(nanos: u64) -> Self {
        Self(Instant { nanos, timed: true })
    }

    /// デバイスが言わないとき: コールバックが呼ばれた時刻。テイクには「見積もった」と残る。
    #[must_use]
    pub const fn guessed_at(nanos: u64) -> Self {
        Self(Instant {
            nanos,
            timed: false,
        })
    }
}

/// 音がスピーカーから出る時刻。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Speaker(Instant);

impl Speaker {
    /// ホストの時計の時刻 (ナノ秒)。
    #[must_use]
    pub const fn nanos(self) -> u64 {
        self.0.nanos
    }

    /// バッファの頭のフレームがスピーカーから出る時刻 (cpal の `playback`: デバイスの遅れを足してあるもの)。
    #[must_use]
    pub const fn leaves_at(nanos: u64) -> Self {
        Self(Instant { nanos, timed: true })
    }

    /// デバイスが言わないとき ([`Microphone::guessed_at`] と同じ)。
    #[must_use]
    pub const fn guessed_at(nanos: u64) -> Self {
        Self(Instant {
            nanos,
            timed: false,
        })
    }

    /// 同じバッファの、`frames` フレームあと。
    #[must_use]
    pub fn later(self, frames: usize, rate: u32) -> Self {
        let nanos = frames as u64 * 1_000_000_000 / u64::from(rate.max(1));
        Self(Instant {
            nanos: self.0.nanos.saturating_add(nanos),
            ..self.0
        })
    }
}

/// 録音の形。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Format {
    /// 入力デバイスのチャンネル数と、そのうち録るもの。
    pub channels: u16,
    pub pick: Pick,
    pub input_rate: u32,
    pub output_rate: u32,
    /// 利用者のずらし (入力のフレーム)。
    pub offset: i32,
}

/// 録音のいま。後ろのものほど先で、前には戻らない。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Stage {
    /// 入力から、まだ何も届いていない (開いている途中か、OS がマイクを使ってよいかを尋ねている)。
    Opening,
    /// 入力は届いている。始まる境を待っている。
    Waiting,
    Recording,
    /// 終わりが決まって、残りの音を待っている。
    Finishing,
    Over,
}

const STAGES: [Stage; 5] = [
    Stage::Opening,
    Stage::Waiting,
    Stage::Recording,
    Stage::Finishing,
    Stage::Over,
];

const ENDS: [TakeEnd; 11] = [
    TakeEnd::Asked,
    TakeEnd::PunchedOut,
    TakeEnd::TransportStopped,
    TakeEnd::Moved,
    TakeEnd::DocumentReplaced,
    TakeEnd::OutputLost,
    TakeEnd::InputLost,
    TakeEnd::WriteFailed,
    TakeEnd::TooLong,
    TakeEnd::Crowded,
    TakeEnd::Quit,
];

#[derive(Debug, Default)]
struct Shared {
    stage: AtomicU8,
    /// 曲から切り離された理由 ([`ENDS`] の番号 + 1)。0 なら、まだ。
    cut: AtomicU8,
    input_closed: AtomicBool,
    input_ailing: AtomicBool,
    frames: AtomicU64,
}

/// 録音 1 回の、制御側の口。写しは、どれも同じ録音を指す。
#[derive(Debug, Clone, Default)]
pub struct Line(Arc<Shared>);

impl Line {
    #[must_use]
    pub fn stage(&self) -> Stage {
        let stage = usize::from(self.0.stage.load(Ordering::Acquire));
        STAGES.get(stage).copied().unwrap_or(Stage::Over)
    }

    /// 届いたと確かめたフレーム数。
    #[must_use]
    pub fn frames(&self) -> u64 {
        self.0.frames.load(Ordering::Relaxed)
    }

    /// 曲から切り離す: 出力の流れが止まった、アプリを終える、など。録っていたら、最後に聞いたところで `why` として終わる。
    /// 2 度めからは、何もしない (最初の理由が残る)。
    pub fn cut(&self, why: TakeEnd) {
        let code = (1u8..)
            .zip(ENDS)
            .find_map(|(code, end)| (end == why).then_some(code));
        let _ =
            self.0
                .cut
                .compare_exchange(0, code.unwrap_or(1), Ordering::AcqRel, Ordering::Acquire);
    }

    /// 入力の流れが止まった (か、開けなかった)。届いているものまでで終わる。
    pub fn input_closed(&self) {
        self.0.input_closed.store(true, Ordering::Release);
    }

    /// 入力の流れが、まだ何も届けないうちに、間違いを知らせた。このあとも届かなければ、[`QUIET`] で終わる
    /// (知らせがなければ、OS が許可を尋ねているのかもしれないので、いつまでも待つ)。
    pub fn input_ailing(&self) {
        self.0.input_ailing.store(true, Ordering::Release);
    }

    fn was_cut(&self) -> Option<TakeEnd> {
        let code = self.0.cut.load(Ordering::Acquire);
        ENDS.get(usize::from(code.checked_sub(1)?)).copied()
    }

    fn is_input_closed(&self) -> bool {
        self.0.input_closed.load(Ordering::Acquire)
    }

    fn reach(&self, stage: Stage) {
        let code = (0u8..)
            .zip(STAGES)
            .find_map(|(code, it)| (it == stage).then_some(code));
        self.0
            .stage
            .fetch_max(code.unwrap_or(u8::MAX), Ordering::AcqRel);
    }
}

/// 入力のコールバックが持つもの。
pub struct InputSide(Capturer);

impl InputSide {
    /// デバイスが渡してきた `data` (デバイスのチャンネル数で interleaved)。待たず、確保せず、解放しない。
    pub fn fill(&mut self, data: &[f32], at: Microphone) {
        self.0.fill(data, at.0);
    }
}

/// 出力のコールバックが持つもの。ブロックごとに、鳴らす前に [`clock`](Self::clock)、鳴らしたあとに、出た印を [`edge`](Self::edge)。
pub struct OutputSide {
    sender: CueSender,
    tail: u64,
    /// 終わりの印のあと、点を送り終えるフレーム。
    until: Option<u64>,
    done: bool,
}

impl OutputSide {
    /// これから鳴らすブロックの、頭のフレームと拍、それがスピーカーから出る時刻。
    pub fn clock(&mut self, frame: u64, at: Speaker, position: Beats) {
        if self.done {
            return;
        }
        self.sender.send(Cue::Clock {
            frame,
            at: at.0,
            position,
        });
        self.done = self.until.is_some_and(|until| frame >= until);
    }

    pub fn edge(&mut self, edge: RecordEdge) {
        if self.until.is_some() {
            return;
        }
        if edge.end.is_some() {
            let heard = edge.frame.get().saturating_add(u64::from(edge.latency));
            self.until = Some(heard.saturating_add(self.tail));
        }
        self.sender.send(Cue::Edge(edge));
    }

    /// 送るものを、全部送り終えたか。このあとの点は送らない。
    #[must_use]
    pub const fn is_done(&self) -> bool {
        self.done
    }
}

/// まだ書く先の決まっていない録音。
pub struct Reel {
    captured: Captured,
    cues: Cues,
    shape: Shape,
    line: Line,
}

impl Reel {
    /// 録るチャンネルの数。
    #[must_use]
    pub const fn channels(&self) -> u16 {
        self.captured.channels()
    }

    #[must_use]
    pub const fn sample_rate(&self) -> u32 {
        self.shape.input_rate
    }

    #[must_use]
    pub fn line(&self) -> Line {
        self.line.clone()
    }

    pub fn tape<S: Sink>(self, sink: S) -> Tape<S> {
        Tape {
            recorder: Recorder::new(self.captured, self.shape, sink),
            cues: self.cues,
            line: self.line,
            heard_at: None,
            ailing_at: None,
        }
    }
}

/// 録音 1 回の、書く側。書くスレッドが [`step`](Self::step) を短い間隔で呼び、[`Stage::Over`] になったら
/// [`finish`](Self::finish) する。
pub struct Tape<S> {
    recorder: Recorder<S>,
    cues: Cues,
    line: Line,
    /// 最後に、どちらかの流れから何かが届いた時刻。
    heard_at: Option<Duration>,
    /// 何も届かないうちに、入力が間違いを知らせた時刻。
    ailing_at: Option<Duration>,
}

impl<S: Sink> Tape<S> {
    /// 届いているものを片づける。`now` は、進むだけの時計 (起点はどこでもよい)。
    pub fn step(&mut self, now: Duration) -> Stage {
        let cut = self.line.was_cut();
        let input_closed = self.line.is_input_closed();
        // どちらも、言われる前に届いたものは、ここから先で全部読む。
        let waiting = self.recorder.is_waiting_for_input() && self.cues.is_empty();
        if !waiting || self.heard_at.is_none() {
            self.heard_at = Some(now);
        }
        let quiet = self
            .heard_at
            .is_some_and(|heard| now.saturating_sub(heard) >= QUIET);
        // まだ始まっていなければ、いくら静かでも待つ: OS が、マイクを使ってよいかを尋ねているのかもしれない。
        let gave_up = quiet && self.line.stage() > Stage::Opening;
        if self.line.0.input_ailing.load(Ordering::Acquire) {
            self.ailing_at.get_or_insert(now);
        }
        let never_came = self.line.stage() == Stage::Opening
            && self
                .ailing_at
                .is_some_and(|since| now.saturating_sub(since) >= QUIET);
        if let Some(why) = cut {
            self.recorder.output_ended(&mut self.cues, why);
        }
        if gave_up {
            self.recorder
                .output_ended(&mut self.cues, TakeEnd::OutputLost);
        }
        if input_closed || gave_up || never_came {
            self.recorder.input_ended();
        }
        let state = self.recorder.step(&mut self.cues);
        self.line
            .0
            .frames
            .store(self.recorder.durable(), Ordering::Relaxed);
        match state {
            State::Waiting if self.recorder.has_heard_input() => self.line.reach(Stage::Waiting),
            State::Waiting => {}
            State::Rolling => self.line.reach(Stage::Recording),
            State::Closing => self.line.reach(Stage::Finishing),
            State::Over => self.line.reach(Stage::Over),
        }
        self.line.stage()
    }

    #[must_use]
    pub fn line(&self) -> Line {
        self.line.clone()
    }

    /// 終える。書く先は、捨てずに返す: 捨てるときに壊れても (panic)、列の置き場と結果は、もう呼び手が持っている。
    /// 終わっていなければ、結果は `None` (途中で投げ出した: 届いたところまでが残る)。
    #[must_use = "Husk は、流れの側が壊れてから捨てる"]
    pub fn finish(self) -> (Option<Outcome>, Husk, S) {
        self.line.reach(Stage::Over);
        let (captured, outcome, sink) = self.recorder.into_parts();
        let husk = Husk {
            captured,
            cues: self.cues,
        };
        (outcome, husk, sink)
    }
}

/// 終わった録音の、列の置き場。コールバックの側より先に捨てると、置き場を解放するのがデバイスのスレッドになる。だから、
/// デバイスを持つ側に渡して、[`is_released`](Self::is_released) になってから捨ててもらう。
pub struct Husk {
    captured: Captured,
    cues: Cues,
}

impl Husk {
    /// 入力の側も出力の側も、もう壊れたか。
    #[must_use]
    pub fn is_released(&self) -> bool {
        self.captured.is_released() && self.cues.is_released()
    }
}

/// 録音 1 回ぶんを作る。確保は、すべてここで済む。
#[must_use]
pub fn record(format: Format) -> (InputSide, OutputSide, Reel) {
    let Format {
        channels,
        pick,
        input_rate,
        output_rate,
        offset,
    } = format;
    let buffered = usize::try_from(input_rate).unwrap_or(0) * BUFFERED_SECONDS;
    // 入力は録音 1 回につき 1 度しか開かないので、流れの世代は 1 つ。
    let (input, captured) = capture(channels, pick, 1, buffered);
    let (sender, cues) = cues();
    let frame_bytes = u64::from(pick.count.max(1)) * 4;
    let output = OutputSide {
        sender,
        tail: u64::from(output_rate) * TAIL_MS / 1_000,
        until: None,
        done: false,
    };
    let reel = Reel {
        captured,
        cues,
        shape: Shape {
            input_rate,
            output_rate,
            offset,
            max_frames: MAX_ASSET_BYTES.saturating_sub(HEADER_BYTES) / frame_bytes,
        },
        line: Line::default(),
    };
    (InputSide(input), output, reel)
}
