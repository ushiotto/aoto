//! トランスポート: 曲の上の位置を進める・止める・移す・折り返す。それと、メトロノーム。
//!
//! ここにあるのは、状態と、次に何が起きるかの計算だけ (音は [`Click`] のほかは作らない)。発音を離す・途中から鳴らすのは
//! [`crate::Engine::render`] が、ここの答えに従って行う。確保しない。
//!
//! # 契約
//!
//! - **位置。** 動いているあいだは時計 ([`Timeline`]) が、止まっているあいだは「拍 + tick に満たない端数」
//!   ([`BeatPosition`]) が持つ。その拍より前のイベントは、もう起きている。その拍ちょうどのイベントは、まだ起きていない。
//!   エンジンのフレーム ([`crate::Engine::position`]) は、止まっていても進む (書いたフレームの数)。
//! - **計画を受け取ったフレームで効く** ([`Transport::adopt`])。音声スレッドに届くのは、2 回の `render` のあいだに通った
//!   計画のうち最後の 1 つだけなので、起きたことは、**最後の計画と、エンジンが最後に当てたもの ([`Applied`]) だけ**から決める。
//!   あいだの計画を 1 つずつ (フレームを進めずに) 当てたときと、位置も状態も音も同じになる
//!   (`tests/transport.rs` の `the_last_plan_alone_does_what_every_plan_in_between_would_have_done`)。
//!   同じフレームでの順は「停止 → 頭出し → 開始」:
//!   - 頭出しの世代が違う: 位置は、命じた拍ちょうど (端数 0)。
//!   - 計画が止まっている: 止める (位置は、その場に残す)。数えている途中のカウントインは、やめる。
//!   - 新しい再生 (止まっていたか、停止の世代が違う): 前の再生を止めてから始める。カウントインつきで始まった再生
//!     ([`TransportPlan::counted_in`]) で、小節数が 1 以上なら、その場に止めて数え始める。
//!   - 同じ再生が続いている: 数えている途中なら、数え続ける (頭出しは、行き先だけを変える)。動いていて、開始か頭出しの
//!     世代が違えば、鳴らし直す ([`Turn::Retriggered`])。どちらも同じなら、続ける。
//! - **はじめは、止まっている文書。** 作ったばかりのエンジンと、別の文書を開いたところ ([`Transport::open`]) が最後に当てたものは、
//!   開いた直後の状態 (曲の頭で止まっている。世代はどれも 0)。だから、最初のコールバックより前の頭出しも、カウントインも、
//!   失われない。流れを開き直したときは、前のエンジンが当てたもの ([`Resume`]) から続ける。
//!   - [`Transport::locate`] のあとだけは、位置が決まっていない: フレーム 0 を拍 0 として数える。
//! - **ループ** ([`Transport::due`]、[`Transport::run`])。範囲 `[start, end)` が入っていて、動いているとき、`end` の拍を含む
//!   フレームで折り返す: そのフレームの頭が `start` になる。そのフレームが受け持っていた `end` より前の
//!   拍のイベントは、クリップのものなら、そのフレームで起きる (クリップの時計は、折り返しても続く: [`crate::launch`])。次のフレームからは、折り返さずに進んだ位置から範囲の長さを
//!   引いた値ちょうど ([`Timeline::turn`]。範囲の頭と終わりでテンポが違えば、そのフレームの残りは、頭のテンポで進む): 1 周は、いつも範囲の長さちょうどで、何周しても早くならない。フレームの頭が `end` より後ろなら、折り返さない
//!   (範囲の外から始めた・再生中に範囲を変えた)。ブロックをどう切っても、同じフレームで折り返す。
//! - **途中のテンポの変化** ([`Transport::cross`])。変化を含むフレームは、1 つだけで書く。行き先・折り返した先・動き出すところの
//!   テンポは、その拍のもの (ちょうどそこにある変化は、もう効いている)。カウントインと、止まっているあいだに鳴る音は、曲が
//!   動き出すところのテンポのまま進み、変化を越えない。
//! - **直前の境界へ戻っての開始。** 止まっているときの起動で始まった再生 ([`TransportPlan::align`]) は、最初のフレームを書くときに、
//!   止まっていた位置と同じか前の、最後の境界へ戻って動き出す ([`Jump::Aligned`])。1 フレームも書かないうちに頭出しか停止が
//!   通ったら、戻らない。
//! - **カウントイン。** 数えているあいだ、曲の位置は動かない。数えるのは、数え始めたフレームを拍 0 とする別の時計で、
//!   小節数ぶんの拍を含むフレームで終わり、そのフレームから曲が動く。途中でテンポが変わったら、その時計を付け替える。
//!   途中で小節数を減らして、もう過ぎていたら、計画を受け取ったフレームで終わる。
//! - **メトロノーム** ([`Click`])。拍子の分母の音符ごとに鳴り、小節の頭 (曲の頭から数える。カウントインは、数え始めから) は
//!   高い音。鳴らすフレームは、その拍を含むフレーム。音は、鳴らしてからのフレーム数だけで決まる (ブロックの切り方によらない)。
//!   鳴らす時計がなくなったら (切った、止めた、メトロノームを切ったまま数え終わった)、鳴っている音は
//!   [`CLICK_FADE_SECONDS`] で消える。そのあと、切ってあるあいだは、出力に何も足さない。
//!
//! 期待値は `tests/transport.rs`: 1 フレームずつ進める単純な実装 (時計だけを分け合う) と、どのフレームでも位置が同じ。

use aoto_core::{
    BeatPosition, BeatRange, Beats, Generation, Grid, SampleFrame, SampleRate, Tempo, TempoClock,
    TransportState,
};

use crate::course::Course;
use crate::launch::Launches;
use crate::timeline::Timeline;
use aoto_core::{Meter, SongTime};
use std::borrow::Cow;

/// メトロノームの音の長さ (秒)。
pub const CLICK_SECONDS: f64 = 0.03;
/// 鳴っている途中のメトロノームの音を消すのにかける時間 (秒)。発音の余韻と同じ。
pub(crate) const CLICK_FADE_SECONDS: f64 = crate::voices::RELEASE_SECONDS;
/// メトロノームの音の高さ (Hz): 小節の頭と、それ以外。
pub const CLICK_ACCENT_HZ: f64 = 2000.0;
pub const CLICK_BEAT_HZ: f64 = 1000.0;

/// 計画が持つ、トランスポートのぶん。`Runtime` と `Project` の、ある時点の写し。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TransportPlan {
    /// 再生しているか。
    pub playing: bool,
    /// 命じた位置 (最後の頭出しの行き先)。
    pub origin: Beats,
    /// 開始・頭出し・停止の世代。
    pub starts: u64,
    pub seeks: u64,
    pub stops: u64,
    /// いまの再生が、カウントインつきで始まったか。
    pub counted_in: bool,
    /// いまの再生が動き出す前に戻る境界 (`Grid::None` なら、戻らない)。
    pub align: Grid,
    /// 入っているループの範囲。切ってあれば `None`。
    pub loop_range: Option<BeatRange>,
    /// 再生中にメトロノームを鳴らすか。
    pub click: bool,
    /// メトロノームの音量 (倍率)。
    pub click_gain: f64,
    /// カウントインの小節の数。0 なら、数えない。長さは、曲が動き出す位置の拍子で決まる ([`Meter::count_in`])。
    pub count_in: u8,
}

impl TransportPlan {
    /// 頭から再生している、ループもメトロノームもない計画 (テストと、既定の値)。
    pub const PLAYING: Self = Self {
        playing: true,
        origin: Beats::ZERO,
        starts: 0,
        seeks: 0,
        stops: 0,
        counted_in: false,
        align: Grid::None,
        loop_range: None,
        click: false,
        click_gain: 0.0,
        count_in: 0,
    };
}

/// 計画を受け取ったフレームで、発音に何をするか。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Turn {
    /// 何もしない (続ける、止まったまま、止める・始める: 止める・始めるは、計画に合わせるだけで足りる)。
    Kept,
    /// 鳴らし直す: 押さえている発音をすべて離してから、計画に合わせる (その位置で鳴っているはずのノートを、途中から鳴らす)。
    Retriggered,
}

/// 折り返したフレームが、折り返す前に受け持つ長さ (1 フレームぶんより短い)。テンポが一定なら、どちらも同じ。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Lead {
    /// 自分の時計で続くクリップ: 範囲の終わりの手前の長さ。
    pub clip: Beats,
    /// 曲に置いたもの: 同じ時間に、範囲の頭の手前のテンポで進む長さ。
    pub song: Beats,
}

impl Lead {
    pub(crate) const fn of(self, placed: bool) -> Beats {
        if placed {
            self.song
        } else {
            self.clip
        }
    }
}

/// フレームの頭で起きたこと ([`Transport::due`])。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Jump {
    /// カウントインが終わって、曲が動き出した。
    Rolled,
    /// 止まっていた拍 `from` から、直前の境界 `to` へ戻って、曲が動き出した。
    Aligned { from: Beats, to: Beats },
    /// ループを折り返して、拍 `start` (範囲の頭) へ、範囲の長さ `by` だけ戻った。
    Wrapped { start: Beats, by: Beats, lead: Lead },
}

/// 位置の持ち方。
#[derive(Debug, Clone, PartialEq, Eq)]
enum Clock {
    /// まだ決まっていない (1 度も動かしていない、[`Transport::locate`] の直後)。
    Unset,
    /// 止まっている。
    Held(BeatPosition),
    /// 動いている。
    Running(Timeline),
}

impl Clock {
    fn position_at(&self, frame: SampleFrame) -> Option<BeatPosition> {
        match self {
            Self::Unset => None,
            Self::Held(position) => Some(*position),
            Self::Running(timeline) => Some(timeline.position_at(frame)),
        }
    }
}

/// エンジンが最後に当てた計画の、トランスポートのぶん。次の計画は、これと比べる。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Applied {
    pub playing: bool,
    pub starts: u64,
    pub seeks: u64,
    pub stops: u64,
}

impl Applied {
    pub(crate) const fn of(plan: &TransportPlan) -> Self {
        Self {
            playing: plan.playing,
            starts: plan.starts,
            seeks: plan.seeks,
            stops: plan.stops,
        }
    }
}

/// 別のエンジン (別のサンプルレートでもよい) が、同じところから続けるのに要るもの。[`crate::Engine::resume_point`] が作り、
/// [`crate::Engine::resume`] が受け取る。
///
/// 位置だけでは足りない: どの文書の、どの頭出し・停止までを当てたか (`document`、`applied`) と、カウントインを
/// どこまで数えたか (`counted`) がないと、流れがないあいだに通った命令と、数えている途中のものが失われる。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Resume {
    /// 次に書くフレーム (書いたフレームの数)。
    pub frame: SampleFrame,
    /// そのフレームの頭の位置。
    pub position: BeatPosition,
    /// カウントインを数えている途中なら、そのフレームの頭までに数えた拍。
    pub counted: Option<BeatPosition>,
    /// 最後に当てた計画の文書。
    pub document: Generation,
    pub applied: Applied,
    /// 起動の依頼をどこまで当てて、何が鳴り、何を待っているか。
    pub launches: Launches,
}

impl Resume {
    /// 文書 `document` の、再生の状態 `state` を当てたら、どの位置から続くか。流れがないあいだ、制御側が答えに使う。
    #[must_use]
    pub fn position_under(&self, document: Generation, state: &TransportState) -> BeatPosition {
        if document != self.document || state.seeks() != self.applied.seeks {
            BeatPosition::new(state.position(), 0)
        } else {
            self.position
        }
    }
}

/// エンジンが持つ、トランスポートの状態。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Transport {
    clock: Clock,
    applied: Applied,
    /// 数えている途中のカウントインの時計 (数え始めたフレームが拍 0)。別のエンジンから続けるときは、次の計画のテンポが
    /// 決まるまで、数えた拍だけ ([`Clock::Held`])。
    count_in: Option<Clock>,
    /// 次のフレームを書くときに、直前の境界へ戻って動き出すなら、その境界と、動かす時計のレート。
    align: Option<(Grid, SampleRate)>,
}

impl Default for Transport {
    fn default() -> Self {
        Self::new()
    }
}

impl Transport {
    /// 開いた直後の文書: 曲の頭で止まっていて、まだ何も当てていない。
    #[must_use]
    pub const fn new() -> Self {
        Self {
            clock: Clock::Unset,
            applied: Applied {
                playing: false,
                starts: 0,
                seeks: 0,
                stops: 0,
            },
            count_in: None,
            align: None,
        }
    }

    /// 別の文書を開く: 位置も、当てたものも、カウントインも、前の文書から引き継がない。
    pub fn open(&mut self) {
        *self = Self::new();
        self.clock = Clock::Held(BeatPosition::START);
    }

    /// `resume` のところから続ける。
    pub fn resume(&mut self, resume: &Resume) {
        *self = Self {
            clock: Clock::Held(resume.position),
            applied: resume.applied,
            count_in: resume.counted.map(Clock::Held),
            align: None,
        };
    }

    /// 最後に当てたもの。
    #[must_use]
    pub const fn applied(&self) -> Applied {
        self.applied
    }

    /// 位置を「決まっていない」にする: 次に動かすとき、フレーム 0 を拍 0 として数える。
    pub fn locate(&mut self) {
        self.clock = Clock::Unset;
    }

    /// 動いていれば、その時計。
    #[must_use]
    pub const fn timeline(&self) -> Option<&Timeline> {
        match &self.clock {
            Clock::Running(timeline) => Some(timeline),
            Clock::Unset | Clock::Held(_) => None,
        }
    }

    /// 曲が動いているか (カウントインを数えているあいだは、動いていない)。
    #[must_use]
    pub const fn is_rolling(&self) -> bool {
        self.timeline().is_some()
    }

    /// カウントインを数えているか。
    #[must_use]
    pub const fn is_counting_in(&self) -> bool {
        self.count_in.is_some()
    }

    /// 数えているカウントインが、フレーム `frame` の頭までに数えた拍 (tick に満たない端数まで)。数えていなければ `None`。
    #[must_use]
    pub(crate) fn counted_at(&self, frame: SampleFrame) -> Option<BeatPosition> {
        self.count_in.as_ref()?.position_at(frame)
    }

    /// 数えている途中のカウントインの時計。
    const fn counting(&self) -> Option<&Timeline> {
        match &self.count_in {
            Some(Clock::Running(timeline)) => Some(timeline),
            Some(Clock::Unset | Clock::Held(_)) | None => None,
        }
    }

    /// フレーム `frame` の頭での位置。決まっていなければ `None`。
    #[must_use]
    pub fn position_at(&self, frame: SampleFrame) -> Option<BeatPosition> {
        self.clock.position_at(frame)
    }

    /// 曲が動き出す (か、動いている) 拍。位置が決まっていなければ、曲の頭。
    fn target(&self, frame: SampleFrame) -> Beats {
        self.position_at(frame).unwrap_or_default().beats()
    }

    /// カウントインで数える長さ。
    pub(crate) fn count_in_beats(
        &self,
        plan: &TransportPlan,
        meter: &Meter,
        frame: SampleFrame,
    ) -> Beats {
        meter.count_in(plan.count_in, self.target(frame))
    }

    /// 計画 `plan` を、フレーム `frame` で受け取る (モジュール先頭の「計画を受け取ったフレームで効く」)。
    pub fn adopt(
        &mut self,
        plan: &TransportPlan,
        rate: SampleRate,
        time: &SongTime,
        frame: SampleFrame,
    ) -> Turn {
        let before = std::mem::replace(&mut self.applied, Applied::of(plan));
        let was_rolling = self.is_rolling();
        let sought = plan.seeks != before.seeks;
        if sought {
            self.align = None;
            let target = BeatPosition::new(plan.origin, 0);
            self.clock = match &self.clock {
                Clock::Running(_) => Clock::Running(started(time.tempo(), rate, frame, target)),
                Clock::Unset | Clock::Held(_) => Clock::Held(target),
            };
        }
        let same_run = plan.playing && before.playing && plan.stops == before.stops;
        if !same_run {
            // 前の再生は、終わっている: 数えるのをやめ、その場に止める。
            self.count_in = None;
            self.align = None;
            if let Clock::Running(timeline) = &self.clock {
                self.clock = Clock::Held(timeline.position_at(frame));
            }
            let counts = plan.playing && plan.counted_in && plan.count_in > 0;
            if (counts || !plan.playing) && self.clock == Clock::Unset {
                self.clock = Clock::Held(BeatPosition::new(plan.origin, 0));
            }
            if !plan.playing {
                return Turn::Kept;
            }
            self.count_in = counts.then_some(Clock::Held(BeatPosition::START));
            if !counts && plan.align != Grid::None {
                if self.clock == Clock::Unset && frame == SampleFrame::ZERO {
                    self.clock = Clock::Held(BeatPosition::new(plan.origin, 0));
                }
                if matches!(self.clock, Clock::Held(_)) {
                    self.align = Some((plan.align, rate));
                }
            }
        }
        if let Some((_, held_rate)) = &mut self.align {
            *held_rate = rate;
            return Turn::Kept;
        }
        // 数えるのは、曲が動き出すところのテンポで。
        let bpm = time.tempo().at(self.target(frame));
        match &mut self.count_in {
            Some(Clock::Running(count_in)) => {
                if count_in.bpm() != bpm {
                    count_in.retempo(frame, bpm);
                }
                return Turn::Kept;
            }
            Some(count_in) => {
                let counted = count_in.position_at(frame).unwrap_or(BeatPosition::START);
                *count_in = Clock::Running(Timeline::anchored(rate, bpm, frame, counted));
                return Turn::Kept;
            }
            None => {}
        }
        self.roll(plan, rate, time, frame);
        if was_rolling && (sought || !same_run || plan.starts != before.starts) {
            Turn::Retriggered
        } else {
            Turn::Kept
        }
    }

    /// 動かす: 止まっていれば、その位置から。動いていれば、テンポだけを合わせる。
    fn roll(
        &mut self,
        plan: &TransportPlan,
        rate: SampleRate,
        time: &SongTime,
        frame: SampleFrame,
    ) {
        let tempo = time.tempo();
        match &mut self.clock {
            Clock::Running(timeline) => timeline.adopt(tempo, frame),
            Clock::Held(position) => {
                self.clock = Clock::Running(started(tempo, rate, frame, *position));
            }
            Clock::Unset => {
                let from = if frame == SampleFrame::ZERO {
                    plan.origin
                } else {
                    Beats::ZERO
                };
                let from = BeatPosition::new(from, 0);
                let mut timeline = started(tempo, rate, SampleFrame::ZERO, from);
                let mut now = SampleFrame::ZERO;
                while let Some(run) = timeline.until_change(tempo, now) {
                    now = now.saturating_add(run);
                    if now > frame {
                        break;
                    }
                    timeline.cross(tempo, now);
                }
                self.clock = Clock::Running(timeline);
            }
        }
    }

    /// 曲の時計を、フレーム `frame` を書けるようにする ([`Timeline::cross`])。[`due`](Self::due) より先に、書くひと続きごとに 1 度呼ぶ。
    /// 返すのは、テンポが変わって終わった時計。
    pub(crate) fn cross(&mut self, time: &SongTime, frame: SampleFrame) -> Option<TempoClock> {
        match &mut self.clock {
            Clock::Running(timeline) => timeline.cross(time.tempo(), frame),
            Clock::Unset | Clock::Held(_) => None,
        }
    }

    /// フレーム `frame` を書く前に、そこで起きることを済ませる: カウントインが終わる、ループを折り返す。
    /// 何か起きたら、それが何か (呼んだ側は、押さえている発音を離して、計画に合わせ直す)。起きなくなるまで、続けて呼ぶ。
    pub fn due(
        &mut self,
        plan: &TransportPlan,
        time: &SongTime,
        frame: SampleFrame,
    ) -> Option<Jump> {
        if let Some((align, rate)) = self.align.take() {
            let from = self.clock.position_at(frame).unwrap_or_default().beats();
            let to = time.meter().at_or_before(align, from);
            self.clock = Clock::Held(BeatPosition::new(to, 0));
            self.roll(plan, rate, time, frame);
            return Some(Jump::Aligned { from, to });
        }
        if let Some(count_in) = self.counting() {
            // 数える長さを、数えている途中で短くしたら (0 にしたら)、もう過ぎている: その場で終わる。
            if self.count_in_beats(plan, time.meter(), frame)
                >= count_in.beats_at(frame.saturating_add(1))
            {
                return None;
            }
            let rate = count_in.sample_rate();
            self.count_in = None;
            self.roll(plan, rate, time, frame);
            return Some(Jump::Rolled);
        }
        let (Clock::Running(timeline), Some(range)) = (&mut self.clock, plan.loop_range) else {
            return None;
        };
        if !holds(timeline, frame, range.end()) {
            return None;
        }
        let lead = range.end().ticks() - timeline.beats_at(frame).ticks();
        timeline.turn(frame, range.end(), range.start(), time.tempo());
        let clip = Beats::from_ticks(lead);
        let song = Course::of(timeline, time.tempo()).reach(range.start(), frame);
        Some(Jump::Wrapped {
            start: range.start(),
            by: Beats::from_ticks(range.end().ticks() - range.start().ticks()),
            lead: Lead {
                clip,
                song: song.unwrap_or(clip),
            },
        })
    }

    /// `frame` から、何も起きずに書けるフレーム数 (`limit` まで)。[`due`](Self::due) が `None` を返したあとなら、1 以上。
    #[must_use]
    pub fn run(
        &self,
        plan: &TransportPlan,
        time: &SongTime,
        frame: SampleFrame,
        limit: u64,
    ) -> u64 {
        let change = match (self.counting(), &self.clock) {
            (None, Clock::Running(timeline)) => timeline.until_change(time.tempo(), frame),
            _ => None,
        };
        let limit = change.map_or(limit, |change| limit.min(change));
        let (clock, boundary) = match (self.counting(), &self.clock, plan.loop_range) {
            (Some(count_in), _, _) => (count_in, self.count_in_beats(plan, time.meter(), frame)),
            (None, Clock::Running(timeline), Some(range)) => (timeline, range.end()),
            (None, _, _) => return limit,
        };
        if clock.beats_at(frame) > boundary {
            return limit;
        }
        let until = clock.frame_at(boundary).frames_since(frame).unwrap_or(0);
        limit.min(until.max(1))
    }

    /// メトロノームが従う時計と、その時計で鳴らすかどうか: カウントインを数えていれば、その時計 (いつも鳴らす)。
    /// 曲が動いていて、メトロノームが入っていれば、曲の時計。どちらでもなければ `None`。
    #[must_use]
    pub(crate) fn click_clock(&self, plan: &TransportPlan) -> Option<&Timeline> {
        self.counting()
            .or_else(|| self.timeline().filter(|_| plan.click))
    }

    /// [`click_clock`](Self::click_clock) の時計で数える拍子。カウントインは、曲が動き出すところの拍子で、数え始めを小節の頭として数える。
    #[must_use]
    pub(crate) fn click_meter<'a>(&self, meter: &'a Meter, frame: SampleFrame) -> Cow<'a, Meter> {
        // 変わらない拍子は、何も確保しない。曲の拍子は、変化を並べて持つので、写さずに借りる。
        if self.is_counting_in() {
            Cow::Owned(Meter::constant(meter.at(self.target(frame))))
        } else {
            Cow::Borrowed(meter)
        }
    }
}

/// フレーム `frame` の頭が `position` で、曲のテンポ `tempo` に従って動き出す時計。
fn started(
    tempo: &Tempo,
    rate: SampleRate,
    frame: SampleFrame,
    position: BeatPosition,
) -> Timeline {
    let bpm = tempo.at(position.beats());
    let mut timeline = Timeline::anchored(rate, bpm, frame, position);
    timeline.cross(tempo, frame);
    timeline
}

/// フレーム `frame` が、拍 `beat` を含むか。
fn holds(timeline: &Timeline, frame: SampleFrame, beat: Beats) -> bool {
    timeline.beats_at(frame) <= beat && beat < timeline.beats_at(frame.saturating_add(1))
}

/// メトロノームの音 1 つ。鳴らしてからのフレーム数 (と、消し始めてからのフレーム数) だけで決まる。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Click {
    /// 鳴っている音。鳴っていなければ `None`。
    sounding: Option<Beep>,
}

/// 鳴っている音 1 つ。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Beep {
    /// 鳴らしてからのフレーム数。
    age: u32,
    /// 小節の頭か。
    accent: bool,
    /// 消し始めていれば、それからのフレーム数。
    fading: Option<u32>,
}

impl Click {
    #[must_use]
    pub const fn new() -> Self {
        Self { sounding: None }
    }

    /// 鳴っている音を、その場で切る (別の文書を開いた)。
    pub const fn cut(&mut self) {
        self.sounding = None;
    }

    #[must_use]
    pub(crate) const fn is_sounding(&self) -> bool {
        self.sounding.is_some()
    }

    /// フレーム `start` からの `out` (ステレオ interleaved) に、メトロノームを足す。
    ///
    /// `clock` があれば、その時計の、拍子 `meter` の分母の音符ごとに鳴らす (小節の頭は高い音)。なければ、
    /// 鳴っている音を [`CLICK_FADE_SECONDS`] で消す。鳴っている音がなく、鳴らす拍もなければ、`out` に触らない。
    pub fn render(
        &mut self,
        clock: Option<&Timeline>,
        meter: &Meter,
        gain: f64,
        sample_rate: f64,
        start: SampleFrame,
        out: &mut [f32],
    ) {
        let frames = out.len() / 2;
        let mut done = 0;
        if let Some(clock) = clock {
            let end = start.saturating_add(u64::try_from(frames).unwrap_or(u64::MAX));
            let until = clock.beats_at(end);
            let mut pulse = meter.pulse_at_or_after(clock.beats_at(start));
            while pulse.at < until {
                let at = clock.frame_at(pulse.at);
                let offset = at.frames_since(start).unwrap_or(0);
                let offset = usize::try_from(offset).map_or(frames, |offset| offset.min(frames));
                self.advance(gain, sample_rate, out.get_mut(done * 2..offset * 2));
                done = done.max(offset);
                self.sounding = Some(Beep {
                    age: 0,
                    accent: pulse.accent,
                    fading: None,
                });
                let after = pulse.at.saturating_add(Beats::from_ticks(1));
                pulse = meter.pulse_at_or_after(after);
            }
        } else if let Some(beep) = &mut self.sounding {
            beep.fading.get_or_insert(0);
        }
        self.advance(gain, sample_rate, out.get_mut(done * 2..));
    }

    /// 鳴っている音の続きを `out` に足す。
    fn advance(&mut self, gain: f64, sample_rate: f64, out: Option<&mut [f32]>) {
        let (Some(out), Some(mut beep)) = (out, self.sounding) else {
            return;
        };
        let length = (CLICK_SECONDS * sample_rate).round();
        let fade_length = (CLICK_FADE_SECONDS * sample_rate).round().max(1.0);
        let hz = if beep.accent {
            CLICK_ACCENT_HZ
        } else {
            CLICK_BEAT_HZ
        };
        for frame in out.as_chunks_mut::<2>().0 {
            let t = f64::from(beep.age);
            let leaving = beep
                .fading
                .map_or(1.0, |faded| (1.0 - f64::from(faded) / fade_length).max(0.0));
            if t >= length || leaving <= 0.0 {
                self.sounding = None;
                return;
            }
            let fade = 1.0 - t / length;
            let wave = (std::f64::consts::TAU * hz * t / sample_rate).sin();
            let sample = crate::to_sample(gain * fade * fade * leaving * wave);
            frame[0] += sample;
            frame[1] += sample;
            beep.age = beep.age.saturating_add(1);
            beep.fading = beep.fading.map(|faded| faded.saturating_add(1));
        }
        self.sounding = Some(beep);
    }
}
