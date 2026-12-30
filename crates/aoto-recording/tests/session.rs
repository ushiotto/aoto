//! 録音 1 回ぶんの組 (`session`): 呼ぶ側が忘れやすいことを、型が引き受けること。時計は、テストが進める。

#![cfg(test)]

use std::time::Duration;

use aoto_core::{Beats, RecordEdge, SampleFrame, TakeEnd, TakeGap, TakeSummary, TakeTurn};
use aoto_recording::session::QUIET;
use aoto_recording::{
    record, Format, InputSide, Line, Microphone, Outcome, OutputSide, Pick, Sink, Speaker, Stage,
    Taken, Tape,
};

const RATE: u32 = 48_000;
/// 10 ms。
const BLOCK: usize = 480;

/// 書いたフレーム数だけを数える、書く先。
#[derive(Default)]
struct Counted(u64);

impl Sink for Counted {
    type Error = String;

    fn samples(&mut self, samples: &[f32]) -> Result<(), String> {
        self.0 += samples.len() as u64;
        Ok(())
    }

    fn gap(&mut self, gap: &TakeGap) -> Result<(), String> {
        self.0 += gap.frames;
        Ok(())
    }

    fn checkpoint(&mut self) -> Result<(), String> {
        Ok(())
    }

    fn durable(&self) -> u64 {
        self.0
    }

    fn finish(&mut self, _: &TakeSummary, _: &[TakeTurn], _: &[TakeGap]) -> Result<(), String> {
        Ok(())
    }
}

/// 1 ブロックずつ進める録音。
struct Desk {
    input: Option<InputSide>,
    output: Option<OutputSide>,
    tape: Tape<Counted>,
    line: Line,
    block: u64,
}

impl Desk {
    fn new() -> Self {
        let (input, output, reel) = record(Format {
            channels: 1,
            pick: Pick { first: 0, count: 1 },
            input_rate: RATE,
            output_rate: RATE,
            offset: 0,
        });
        let line = reel.line();
        Self {
            input: Some(input),
            output: Some(output),
            tape: reel.tape(Counted::default()),
            line,
            block: 0,
        }
    }

    fn nanos(&self) -> u64 {
        1_000_000_000 + self.block * 10_000_000
    }

    fn now(&self) -> Duration {
        Duration::from_millis(self.block * 10)
    }

    /// `blocks` ブロックぶん、まだある流れだけを進める。`edge` は、最初のブロックの頭の印。
    fn run(&mut self, blocks: u64, edge: Option<RecordEdge>) -> Stage {
        let mut edge = edge;
        let mut stage = self.line.stage();
        for _ in 0..blocks {
            let at = self.nanos();
            if let Some(output) = &mut self.output {
                let frame = self.block * BLOCK as u64;
                output.clock(frame, Speaker::leaves_at(at), Beats::ZERO);
                if let Some(edge) = edge.take() {
                    output.edge(edge);
                }
            }
            if let Some(input) = &mut self.input {
                input.fill(&[0.5; BLOCK], Microphone::reached_at(at));
            }
            stage = self.tape.step(self.now());
            self.block += 1;
        }
        stage
    }

    /// いまのブロックの頭で始まる印と、終わる印。
    fn edge(&self, end: Option<TakeEnd>) -> RecordEdge {
        RecordEdge {
            frame: SampleFrame::new(self.block * BLOCK as u64),
            latency: 0,
            closed: end.map(|_| Beats::ZERO),
            complete: false,
            opened: end.is_none().then_some(Beats::ZERO),
            end,
        }
    }

    fn begin(&mut self) -> Stage {
        let edge = self.edge(None);
        self.run(200, Some(edge))
    }

    fn taken(self) -> Taken {
        match self.tape.finish().0 {
            Some(Outcome::Take(taken)) => taken,
            other => panic!("{other:?}"),
        }
    }
}

#[test]
fn a_take_goes_through_its_stages_and_the_output_side_keeps_the_clock_for_the_tail_by_itself() {
    let mut desk = Desk::new();
    assert_eq!(desk.line.stage(), Stage::Opening);
    assert_eq!(desk.run(10, None), Stage::Waiting);
    assert_eq!(desk.begin(), Stage::Recording);
    let end = desk.edge(Some(TakeEnd::Asked));
    // 終わりの印のあと、送る側は 1.5 秒 (150 ブロック) で、自分で送り終える。
    desk.run(150, Some(end));
    assert!(!desk.output.as_ref().expect("output").is_done());
    desk.run(1, None);
    assert!(desk.output.as_ref().expect("output").is_done());
    assert_eq!(desk.run(50, None), Stage::Over);
    let taken = desk.taken();
    assert_eq!((taken.frames, taken.summary.end), (96_000, TakeEnd::Asked));
}

#[test]
fn before_anything_arrives_the_tape_waits_without_a_limit_and_leaves_nothing_when_it_is_cut() {
    let mut desk = Desk::new();
    // 出力の側を動かすのは、入力が届き始めてから。
    let input = (desk.input.take(), desk.output.take());
    // OS が、マイクを使ってよいかを尋ねているあいだ。
    assert_eq!(desk.run(1_000, None), Stage::Opening);
    desk.line.cut(TakeEnd::Asked);
    assert_eq!(desk.run(1, None), Stage::Over);
    drop(input);
    assert_eq!(desk.tape.finish().0, Some(Outcome::Nothing));
}

#[test]
fn a_cut_ends_the_take_where_it_was_with_the_first_reason_and_keeps_the_sound_up_to_there() {
    let mut desk = Desk::new();
    desk.begin();
    desk.line.cut(TakeEnd::Quit);
    desk.line.cut(TakeEnd::OutputLost);
    desk.output = None;
    assert_eq!(desk.run(5, None), Stage::Over);
    let taken = desk.taken();
    assert_eq!(taken.summary.end, TakeEnd::Quit);
    // 確かめたところ (最後の時計の点) まで。
    assert_eq!(taken.frames, 199 * BLOCK as u64);
}

#[test]
fn an_input_that_is_reported_closed_ends_the_take_with_what_arrived() {
    let mut desk = Desk::new();
    desk.begin();
    desk.line.input_closed();
    // 列の側は、まだ壊れていない (デバイスの層が、コールバックを壊すのを遅らせている)。
    let input = desk.input.take();
    assert_eq!(desk.run(10, None), Stage::Over);
    drop(input);
    let taken = desk.taken();
    assert_eq!(taken.summary.end, TakeEnd::InputLost);
    assert_eq!(taken.frames, 200 * BLOCK as u64);
}

#[test]
fn when_both_streams_go_silent_without_a_word_the_tape_ends_by_itself() {
    let mut desk = Desk::new();
    desk.begin();
    let held = (desk.input.take(), desk.output.take());
    let quiet = u64::try_from(QUIET.as_millis()).expect("ms") / 10;
    assert_eq!(desk.run(quiet - 1, None), Stage::Recording);
    assert_eq!(desk.run(2, None), Stage::Over);
    drop(held);
    assert!(desk.taken().frames > 0);
}

#[test]
fn the_rings_are_released_only_after_both_callbacks_are_gone() {
    let mut desk = Desk::new();
    desk.begin();
    desk.line.cut(TakeEnd::Asked);
    desk.run(5, None);
    let (input, output) = (desk.input.take(), desk.output.take());
    let (_, husk, _) = desk.tape.finish();
    assert!(!husk.is_released());
    drop(input);
    assert!(!husk.is_released());
    drop(output);
    assert!(husk.is_released());
}

#[test]
fn a_time_inside_a_buffer_is_counted_from_its_head_at_the_rate_of_the_device() {
    let head = Speaker::leaves_at(1_000);
    assert_eq!(
        head.later(RATE as usize / 2, RATE),
        Speaker::leaves_at(500_001_000)
    );
    assert_eq!(
        Speaker::guessed_at(7).later(0, RATE),
        Speaker::guessed_at(7)
    );
}

/// 入力がまだ開いていないうちに切り離されたら (やめた、出力が止まった)、OS が尋ねている間も待たずに、その場で終わる。
#[test]
fn a_cut_before_the_input_opens_ends_at_once() {
    let mut desk = Desk::new();
    let input = desk.input.take();
    assert_eq!(desk.run(10, None), Stage::Opening);
    desk.line.cut(TakeEnd::Asked);
    assert_eq!(desk.run(1, None), Stage::Over);
    assert!(matches!(desk.tape.finish().0, Some(Outcome::Nothing)));
    drop(input);
}

/// 何も届かないうちに入力の側が壊れても、開いている側が言うまで終わらない。開けなかった理由が、そのあとで決まることがある。
#[test]
fn an_input_that_was_never_heard_ends_the_tape_only_when_that_is_said() {
    let mut desk = Desk::new();
    desk.input = None;
    let output = desk.output.take();
    assert_eq!(desk.run(1_000, None), Stage::Opening);
    desk.line.input_closed();
    assert_eq!(desk.run(1, None), Stage::Over);
    drop(output);
    // 届いたあとなら、壊れたことだけで終わる。
    let mut desk = Desk::new();
    desk.run(10, None);
    desk.begin();
    desk.input = None;
    assert_eq!(desk.run(300, None), Stage::Over);
    assert_eq!(desk.taken().summary.end, TakeEnd::InputLost);
}

/// 間違いを知らせたきり何も届けない入力は、しばらくで見限る。届けば、続ける。
#[test]
fn an_ailing_input_is_given_up_only_if_nothing_comes() {
    let quiet = u64::try_from(QUIET.as_millis()).expect("ms") / 10;
    let mut desk = Desk::new();
    let input = (desk.input.take(), desk.output.take());
    desk.run(1_000, None);
    desk.line.input_ailing();
    assert_eq!(desk.run(quiet, None), Stage::Opening);
    assert_eq!(desk.run(1, None), Stage::Over);
    drop(input);

    let mut desk = Desk::new();
    let (input, output) = (desk.input.take(), desk.output.take());
    desk.line.input_ailing();
    desk.run(quiet / 2, None);
    (desk.input, desk.output) = (input, output);
    assert_eq!(desk.run(quiet * 2, None), Stage::Waiting);
}

/// 終わりの印のあとも送り続ける長さは、印の音が**聞こえた**ところ (デバイスの遅れのあと) から数える。
#[test]
fn the_tail_is_counted_from_where_the_end_was_heard() {
    let mut desk = Desk::new();
    desk.run(10, None);
    desk.begin();
    let late = RecordEdge {
        // 100 ブロック。
        latency: 48_000,
        ..desk.edge(Some(TakeEnd::Asked))
    };
    desk.run(249, Some(late));
    assert!(!desk.output.as_ref().expect("output").is_done());
    desk.run(2, None);
    assert!(desk.output.as_ref().expect("output").is_done());
}

/// 列の置き場は、どちらの側が先に壊れても、両方が壊れるまで捨てない。
#[test]
fn either_callback_that_is_left_keeps_the_rings() {
    for input_first in [true, false] {
        let mut desk = Desk::new();
        desk.run(10, None);
        let (input, output) = (desk.input.take(), desk.output.take());
        let husk = desk.tape.finish().1;
        if input_first {
            drop(input);
            assert!(!husk.is_released());
            drop(output);
        } else {
            drop(output);
            assert!(!husk.is_released());
            drop(input);
        }
        assert!(husk.is_released());
    }
}
