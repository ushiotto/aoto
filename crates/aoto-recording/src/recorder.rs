//! 書くスレッドの中身: 列から取り出し、組み立て、書く先 ([`Sink`]) に渡す。
//!
//! [`Recorder::step`] を、短い間隔で呼ぶ。1 度の呼び出しで、届いているものを全部片づける。書くのが遅くて間が空いても、列が
//! いっぱいになるまでは何も失わず、いっぱいになったら、その長さが欠けとして残る。
//!
//! 書く先が失敗したら、そこで書くのをやめる。残るのは、**届いたと確かめたところまで** ([`Sink::checkpoint`] が通ったぶん)。

use aoto_core::{TakeEnd, TakeGap, TakeSummary, TakeTurn};

use crate::{Assembler, Captured, Cues, Piece, Shape};

/// 書く先。
pub trait Sink {
    type Error: std::fmt::Display;

    /// 続きの音を書く。最初の 1 度で、置き場を作る。
    ///
    /// # Errors
    ///
    /// 書けないとき。
    fn samples(&mut self, samples: &[f32]) -> Result<(), Self::Error>;

    /// 欠けたところに、同じ長さの無音を書き、欠けたことを書き留める。
    ///
    /// # Errors
    ///
    /// 書けないとき。
    fn gap(&mut self, gap: &TakeGap) -> Result<(), Self::Error>;

    /// ここまで書いたものを、ディスクに届かせてから、「ここまで届いた」と書き留める。
    ///
    /// # Errors
    ///
    /// 届かせられないとき。
    fn checkpoint(&mut self) -> Result<(), Self::Error>;

    /// 届いたと書き留めたフレーム数。
    fn durable(&self) -> u64;

    /// 終わりを書き留める。`gaps` は、欠けたところの全部 (書けなかった終わりの部分も)。
    ///
    /// # Errors
    ///
    /// 書けないとき。テイクは、落ちたときと同じ (届いたところまで) になる。
    fn finish(
        &mut self,
        summary: &TakeSummary,
        turns: &[TakeTurn],
        gaps: &[TakeGap],
    ) -> Result<(), Self::Error>;
}

/// 録音のいま。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    /// 始まる境を待っている。
    Waiting,
    /// 録っている。
    Rolling,
    /// 終わりが決まって、残りの音を待っている。
    Closing,
    Over,
}

/// 録音の終わり方。
#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    /// 録り始めずに終わった。何も書いていない。
    Nothing,
    Take(Taken),
}

/// 終わったテイク。
#[derive(Debug, Clone, PartialEq)]
pub struct Taken {
    /// 残ったフレーム数 (届いたと確かめたもの)。
    pub frames: u64,
    pub summary: TakeSummary,
    /// 欠けたところの全部。
    pub gaps: Vec<TakeGap>,
    /// 書けなかった理由。あれば、終わりは書き留められていないかもしれない。
    pub trouble: Option<String>,
}

pub struct Recorder<S> {
    captured: Captured,
    assembler: Assembler,
    sink: S,
    samples: Vec<f32>,
    /// 前に届かせてから書いたフレーム数。
    pending: u64,
    /// これだけ書いたら届かせる。
    chunk: u64,
    /// 入力から、音が届いたことがあるか。
    heard: bool,
    trouble: Option<String>,
    outcome: Option<Outcome>,
}

impl<S: Sink> Recorder<S> {
    /// 1 秒ごとに届かせる録音。
    #[must_use]
    pub fn new(captured: Captured, shape: Shape, sink: S) -> Self {
        let assembler = Assembler::new(shape, captured.channels());
        Self {
            captured,
            assembler,
            sink,
            samples: Vec::new(),
            pending: 0,
            chunk: u64::from(shape.input_rate),
            heard: false,
            trouble: None,
            outcome: None,
        }
    }

    /// 届いているものを片づける。
    pub fn step(&mut self, cues: &mut Cues) -> State {
        if self.outcome.is_some() {
            return State::Over;
        }
        // 相手がいなくなったかは、読む前に見る: 見たあとで読めば、いなくなる直前に送られたものも、全部読める。
        let (output_gone, input_gone) = (cues.is_released(), self.captured.is_released());
        while let Some(cue) = cues.pop() {
            self.assembler.cue(cue);
        }
        if output_gone || cues.is_broken() {
            self.output_ended(cues, TakeEnd::OutputLost);
        }
        while let Some(block) = self.captured.pop(&mut self.samples) {
            self.heard = true;
            self.assembler.block(block, &self.samples);
        }
        // まだ何も届いていないうちに壊れたのは、開けなかったから。理由が決まるのは壊れたあとかもしれないので、決まってから
        // 言われるのを待つ (`Line::input_closed`)。
        if input_gone && self.heard {
            self.input_ended();
        }
        self.assembler.settle(self.captured.dropped_since());
        while self.trouble.is_none() {
            let Some(piece) = self.assembler.next_piece() else {
                break;
            };
            if let Err(error) = self.write(&piece) {
                self.trouble = Some(error.to_string());
            }
        }
        if self.trouble.is_some() || self.assembler.is_done() {
            self.close();
            return State::Over;
        }
        match (self.assembler.end(), self.assembler.has_begun()) {
            (Some(_), _) => State::Closing,
            (None, true) => State::Rolling,
            (None, false) => State::Waiting,
        }
    }

    fn write(&mut self, piece: &Piece) -> Result<(), S::Error> {
        self.pending += match piece {
            Piece::Samples(samples) => {
                self.sink.samples(samples)?;
                (samples.len() / usize::from(self.captured.channels().max(1))) as u64
            }
            Piece::Gap(gap) => {
                self.sink.gap(gap)?;
                gap.frames
            }
        };
        if self.pending >= self.chunk {
            self.pending = 0;
            self.sink.checkpoint()?;
        }
        Ok(())
    }

    fn close(&mut self) {
        if !self.assembler.has_begun() {
            self.outcome = Some(Outcome::Nothing);
            return;
        }
        if self.trouble.is_none() {
            if let Err(error) = self.sink.checkpoint() {
                self.trouble = Some(error.to_string());
            }
        }
        // 終わりの境が来ないまま終わるなら (書けない、入力が止まった)、確かめたところまでが、録るはずだった長さ。
        self.assembler.finish(if self.trouble.is_some() {
            TakeEnd::WriteFailed
        } else {
            TakeEnd::InputLost
        });
        let frames = self.sink.durable();
        let failed = self.trouble.as_ref().map(|_| TakeEnd::WriteFailed);
        let summary = self.assembler.summary(frames, failed);
        let gaps = self.assembler.gaps(frames);
        let turns = self.assembler.turns(frames);
        if let Err(error) = self.sink.finish(&summary, &turns, &gaps) {
            self.trouble.get_or_insert(error.to_string());
        }
        self.outcome = Some(Outcome::Take(Taken {
            frames,
            summary,
            gaps,
            trouble: self.trouble.take(),
        }));
    }

    /// 入力の流れが止まった。列に残っているものは、次の [`step`](Self::step) が片づける。
    pub fn input_ended(&mut self) {
        while let Some(block) = self.captured.pop(&mut self.samples) {
            self.assembler.block(block, &self.samples);
        }
        let dropped = self.captured.dropped_since();
        self.assembler.input_ended(dropped);
    }

    /// 出力の流れが止まった (か、曲から切り離す)。録っている途中なら、最後に聞いたところで `why` として終わる。
    pub fn output_ended(&mut self, cues: &mut Cues, why: TakeEnd) {
        while let Some(cue) = cues.pop() {
            self.assembler.cue(cue);
        }
        self.assembler.output_ended(why);
    }

    /// 終わったなら、その結果。
    #[must_use]
    pub const fn outcome(&self) -> Option<&Outcome> {
        self.outcome.as_ref()
    }

    /// 書いたフレーム数 (届いたと確かめたもの)。終わったあとも、その録音のもの。
    #[must_use]
    pub fn durable(&self) -> u64 {
        match &self.outcome {
            Some(Outcome::Take(taken)) => taken.frames,
            _ => self.sink.durable(),
        }
    }

    /// 入力の列に、いま何も届いていないか。
    #[must_use]
    pub fn is_waiting_for_input(&self) -> bool {
        self.captured.is_empty()
    }

    /// 入力から、1 度でも音が届いたか。
    #[must_use]
    pub const fn has_heard_input(&self) -> bool {
        self.heard
    }

    /// 列と、結果と、書く先に分ける。
    pub(crate) fn into_parts(self) -> (Captured, Option<Outcome>, S) {
        (self.captured, self.outcome, self.sink)
    }

    pub const fn sink(&self) -> &S {
        &self.sink
    }

    /// 入力のコールバックが壊されたか ([`Captured::is_released`])。
    #[must_use]
    pub fn is_released(&self) -> bool {
        self.captured.is_released()
    }
}
