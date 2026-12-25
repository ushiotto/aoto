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
//! - **計画を受け取ったフレームで効く** ([`Transport::adopt`])。計画が持つ世代 (開始・頭出し・カウントイン) を、最後に見た
//!   世代と比べる。違っていれば、あいだに起きている (2 回の `render` のあいだに停止 → 開始が続けて通っても、分かる)。
//!   同じフレームでの順は「停止 → 頭出し → 開始」:
//!   - 頭出しの世代が違う: 位置は、命じた拍ちょうど (端数 0)。
//!   - 計画が止まっている: 止める (位置は、その場に残す)。数えている途中のカウントインは、やめる。
//!   - カウントインの世代が違い、小節数が 1 以上: その場に止めて、数え始める (世代が進むのは、止まっているところから
//!     始めたときだけ。動いていたなら、あいだに止まっている)。
//!   - 計画が再生していて、止まっていた: 始める。
//!   - 計画が再生していて、動いていた: 開始か頭出しの世代が違えば、鳴らし直す ([`Turn::Retriggered`])。同じなら、続ける。
//!   - はじめての計画 (作ったばかり、[`Transport::forget`] のあと) は、世代を覚えるだけ (鳴らし直さず、数えない)。
//!   - 位置が決まっていないとき: 止まっている計画なら、命じた位置に置く。再生している計画なら、エンジンのフレームが 0 のときは
//!     命じた位置から、そうでなければ ([`Transport::locate`] のあと) フレーム 0 を拍 0 として数える。
//! - **ループ** ([`Transport::due`]、[`Transport::run`])。範囲 `[start, end)` が入っていて、動いているとき、`end` の拍を含む
//!   フレームで折り返す: そのフレームの頭が `start` ちょうど (端数 0) になる。そのフレームが受け持っていた `end` より前の拍の
//!   イベントは、起きない (鳴っても 1 フレームも鳴らないもの)。フレームの頭が `end` より後ろなら、折り返さない
//!   (範囲の外から始めた・再生中に範囲を変えた)。ブロックをどう切っても、同じフレームで折り返す。
//! - **カウントイン。** 数えているあいだ、曲の位置は動かない。数えるのは、数え始めたフレームを拍 0 とする別の時計で、
//!   小節数ぶんの拍を含むフレームで終わり、そのフレームから曲が動く。途中でテンポが変わったら、その時計を付け替える。
//!   途中で小節数を減らして、もう過ぎていたら、計画を受け取ったフレームで終わる。
//! - **メトロノーム** ([`Click`])。拍子の分母の音符ごとに鳴り、小節の頭 (曲の頭から数える。カウントインは、数え始めから) は
//!   高い音。鳴らすフレームは、その拍を含むフレーム。音は、鳴らしてからのフレーム数だけで決まる (ブロックの切り方によらない)。
//!   切ってあるあいだは、出力に何も足さない。
//!
//! 期待値は `tests/transport.rs`: 1 フレームずつ進める単純な実装 (時計だけを分け合う) と、どのフレームでも位置が同じ。

use aoto_core::{BeatPosition, BeatRange, Beats, Bpm, SampleFrame, SampleRate, TimeSignature};

use crate::timeline::Timeline;

/// メトロノームの音の長さ (秒)。
pub const CLICK_SECONDS: f64 = 0.03;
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
    /// 開始・頭出し・カウントインつきの開始の世代。
    pub starts: u64,
    pub seeks: u64,
    pub count_ins: u64,
    /// 入っているループの範囲。切ってあれば `None`。
    pub loop_range: Option<BeatRange>,
    pub signature: TimeSignature,
    /// 再生中にメトロノームを鳴らすか。
    pub click: bool,
    /// メトロノームの音量 (倍率)。
    pub click_gain: f64,
    /// カウントインの長さ (拍)。0 なら、数えない。
    pub count_in: Beats,
}

impl TransportPlan {
    /// 頭から再生している、ループもメトロノームもない計画 (テストと、既定の値)。
    pub const PLAYING: Self = Self {
        playing: true,
        origin: Beats::ZERO,
        starts: 0,
        seeks: 0,
        count_ins: 0,
        loop_range: None,
        signature: TimeSignature::FOUR_FOUR,
        click: false,
        click_gain: 0.0,
        count_in: Beats::ZERO,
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

/// 最後に見た世代。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Seen {
    starts: u64,
    seeks: u64,
    count_ins: u64,
}

/// エンジンが持つ、トランスポートの状態。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Transport {
    clock: Clock,
    seen: Option<Seen>,
    /// 数えている途中のカウントインの時計 (数え始めたフレームが拍 0)。
    count_in: Option<Timeline>,
}

impl Default for Transport {
    fn default() -> Self {
        Self::new()
    }
}

impl Transport {
    #[must_use]
    pub const fn new() -> Self {
        Self {
            clock: Clock::Unset,
            seen: None,
            count_in: None,
        }
    }

    /// まっさらに戻す (位置も、見た世代も、カウントインも)。
    pub fn forget(&mut self) {
        *self = Self::new();
    }

    /// 位置を「決まっていない」にする: 次に動かすとき、フレーム 0 を拍 0 として数える。
    pub fn locate(&mut self) {
        self.clock = Clock::Unset;
    }

    /// 位置を `position` にして、止める (次の計画が再生していれば、そこから動く)。
    pub fn locate_beats(&mut self, position: BeatPosition) {
        self.clock = Clock::Held(position);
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

    /// 数えているカウントインが、フレーム `frame` の頭までに数えた拍。数えていなければ `None`。
    #[must_use]
    pub fn counted_at(&self, frame: SampleFrame) -> Option<Beats> {
        self.count_in
            .as_ref()
            .map(|count_in| count_in.beats_at(frame))
    }

    /// フレーム `frame` の頭での位置。決まっていなければ `None`。
    #[must_use]
    pub fn position_at(&self, frame: SampleFrame) -> Option<BeatPosition> {
        match &self.clock {
            Clock::Unset => None,
            Clock::Held(position) => Some(*position),
            Clock::Running(timeline) => Some(timeline.position_at(frame)),
        }
    }

    /// 計画 `plan` を、フレーム `frame` で受け取る (モジュール先頭の「計画を受け取ったフレームで効く」)。
    pub fn adopt(
        &mut self,
        plan: &TransportPlan,
        rate: SampleRate,
        bpm: Bpm,
        frame: SampleFrame,
    ) -> Turn {
        let seen = Seen {
            starts: plan.starts,
            seeks: plan.seeks,
            count_ins: plan.count_ins,
        };
        let before = self.seen.replace(seen).unwrap_or(seen);
        let sought = seen.seeks != before.seeks;
        let restarted = seen.starts != before.starts;
        let counted = seen.count_ins != before.count_ins;
        let was_rolling = self.is_rolling();
        if sought {
            let target = BeatPosition::new(plan.origin, 0);
            self.clock = match &self.clock {
                Clock::Running(_) => Clock::Running(Timeline::anchored(rate, bpm, frame, target)),
                Clock::Unset | Clock::Held(_) => Clock::Held(target),
            };
        }
        if !plan.playing {
            self.clock = Clock::Held(match &self.clock {
                Clock::Running(timeline) => timeline.position_at(frame),
                Clock::Held(position) => *position,
                Clock::Unset => BeatPosition::new(plan.origin, 0),
            });
            self.count_in = None;
            return Turn::Kept;
        }
        if counted && plan.count_in > Beats::ZERO {
            // カウントインつきで始めた (世代が進むのは、止まっているところから始めたときだけ)。動いていたなら、あいだに
            // 止まっている: この場に止めて、数え始める (数えている途中だったなら、数え直す)。
            self.clock = Clock::Held(match &self.clock {
                Clock::Running(timeline) => timeline.position_at(frame),
                Clock::Held(position) => *position,
                Clock::Unset => BeatPosition::new(plan.origin, 0),
            });
            self.count_in = Some(Timeline::anchored(rate, bpm, frame, BeatPosition::START));
            return Turn::Kept;
        }
        if let Some(count_in) = &mut self.count_in {
            if count_in.bpm() != bpm {
                count_in.retempo(frame, bpm);
            }
            return Turn::Kept;
        }
        self.roll(plan, rate, bpm, frame);
        if was_rolling && (sought || restarted) {
            Turn::Retriggered
        } else {
            Turn::Kept
        }
    }

    /// 動かす: 止まっていれば、その位置から。動いていれば、テンポだけを合わせる。
    fn roll(&mut self, plan: &TransportPlan, rate: SampleRate, bpm: Bpm, frame: SampleFrame) {
        match &mut self.clock {
            Clock::Running(timeline) => {
                if timeline.bpm() != bpm {
                    timeline.retempo(frame, bpm);
                }
            }
            Clock::Held(position) => {
                self.clock = Clock::Running(Timeline::anchored(rate, bpm, frame, *position));
            }
            Clock::Unset => {
                let timeline = if frame == SampleFrame::ZERO {
                    let origin = BeatPosition::new(plan.origin, 0);
                    Timeline::anchored(rate, bpm, frame, origin)
                } else {
                    Timeline::new(rate, bpm)
                };
                self.clock = Clock::Running(timeline);
            }
        }
    }

    /// フレーム `frame` を書く前に、そこで起きることを済ませる: カウントインが終わる、ループを折り返す。
    /// 何か起きたら `true` (呼んだ側は、押さえている発音を離して、計画に合わせ直す)。起きなくなるまで、続けて呼ぶ。
    pub fn due(&mut self, plan: &TransportPlan, frame: SampleFrame) -> bool {
        if let Some(count_in) = &self.count_in {
            // 数える長さを、数えている途中で短くしたら (0 にしたら)、もう過ぎている: その場で終わる。
            if plan.count_in >= count_in.beats_at(frame.saturating_add(1)) {
                return false;
            }
            let (rate, bpm) = (count_in.sample_rate(), count_in.bpm());
            self.count_in = None;
            self.roll(plan, rate, bpm, frame);
            return true;
        }
        let (Clock::Running(timeline), Some(range)) = (&self.clock, plan.loop_range) else {
            return false;
        };
        if !holds(timeline, frame, range.end()) {
            return false;
        }
        let start = BeatPosition::new(range.start(), 0);
        let (rate, bpm) = (timeline.sample_rate(), timeline.bpm());
        self.clock = Clock::Running(Timeline::anchored(rate, bpm, frame, start));
        true
    }

    /// `frame` から、何も起きずに書けるフレーム数 (`limit` まで)。[`due`](Self::due) が `false` を返したあとなら、1 以上。
    #[must_use]
    pub fn run(&self, plan: &TransportPlan, frame: SampleFrame, limit: u64) -> u64 {
        let (clock, boundary) = match (&self.count_in, &self.clock, plan.loop_range) {
            (Some(count_in), _, _) => (count_in, plan.count_in),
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
    pub fn click_clock(&self, plan: &TransportPlan) -> Option<&Timeline> {
        match &self.count_in {
            Some(count_in) => Some(count_in),
            None => self.timeline().filter(|_| plan.click),
        }
    }
}

/// フレーム `frame` が、拍 `beat` を含むか。
fn holds(timeline: &Timeline, frame: SampleFrame, beat: Beats) -> bool {
    timeline.beats_at(frame) <= beat && beat < timeline.beats_at(frame.saturating_add(1))
}

/// メトロノームの音 1 つ。鳴らしてからのフレーム数だけで決まる。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Click {
    /// 鳴っている音の、鳴らしてからのフレーム数と、小節の頭かどうか。鳴っていなければ `None`。
    sounding: Option<(u32, bool)>,
}

impl Click {
    #[must_use]
    pub const fn new() -> Self {
        Self { sounding: None }
    }

    /// 鳴っている音を、その場で切る。
    pub const fn cut(&mut self) {
        self.sounding = None;
    }

    #[must_use]
    pub const fn is_sounding(&self) -> bool {
        self.sounding.is_some()
    }

    /// フレーム `start` からの `out` (ステレオ interleaved) に、メトロノームを足す。
    ///
    /// `clock` があれば、その時計の、拍子 `signature` の分母の音符ごとに鳴らす (小節の頭は高い音)。なければ、
    /// 鳴っている音の続きだけを足す。鳴っている音がなく、鳴らす拍もなければ、`out` に触らない。
    pub fn render(
        &mut self,
        clock: Option<&Timeline>,
        signature: TimeSignature,
        gain: f64,
        sample_rate: f64,
        start: SampleFrame,
        out: &mut [f32],
    ) {
        let frames = out.len() / 2;
        let mut done = 0;
        if let Some(clock) = clock {
            let unit = signature.beat_unit().ticks();
            let bar = signature.bar().ticks();
            let end = start.saturating_add(u64::try_from(frames).unwrap_or(u64::MAX));
            let until = clock.beats_at(end).ticks();
            let mut tick = clock.beats_at(start).ticks().div_ceil(unit) * unit;
            while tick < until {
                let at = clock.frame_at(Beats::from_ticks(tick));
                let offset = at.frames_since(start).unwrap_or(0);
                let offset = usize::try_from(offset).map_or(frames, |offset| offset.min(frames));
                self.advance(gain, sample_rate, out.get_mut(done * 2..offset * 2));
                done = done.max(offset);
                self.sounding = Some((0, tick.is_multiple_of(bar)));
                tick = tick.saturating_add(unit);
            }
        }
        self.advance(gain, sample_rate, out.get_mut(done * 2..));
    }

    /// 鳴っている音の続きを `out` に足す。
    fn advance(&mut self, gain: f64, sample_rate: f64, out: Option<&mut [f32]>) {
        let (Some(out), Some((mut age, accent))) = (out, self.sounding) else {
            return;
        };
        let length = (CLICK_SECONDS * sample_rate).round();
        let hz = if accent {
            CLICK_ACCENT_HZ
        } else {
            CLICK_BEAT_HZ
        };
        for frame in out.as_chunks_mut::<2>().0 {
            let t = f64::from(age);
            if t >= length {
                self.sounding = None;
                return;
            }
            let fade = 1.0 - t / length;
            let wave = (std::f64::consts::TAU * hz * t / sample_rate).sin();
            let sample = crate::to_sample(gain * fade * fade * wave);
            frame[0] += sample;
            frame[1] += sample;
            age = age.saturating_add(1);
        }
        self.sounding = Some((age, accent));
    }
}
