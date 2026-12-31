//! クリップの起動: 待っている依頼がいつ起きるかと、鳴っているクリップの頭が曲のどこにあるか。
//!
//! ここにあるのは、トラックごとの状態 ([`Lane`]) と、次に何が起きるかの計算だけ。発音を離す・鳴らすのは
//! [`crate::Engine::render`] が、ここの答えに従って行う。確保しない。
//!
//! # 契約
//!
//! - **依頼は、計画が持つ並びの順に、1 度ずつ当てる。** 計画には、トラックごとに、まだ用の済んでいない依頼がすべて入っている
//!   ([`aoto_core::Runtime::requests`])。エンジンは、当てた世代 ([`Launches::applied`]) より新しいものだけを当てる。
//!   だから、最後の計画だけを受け取っても、あいだの計画を 1 つずつ受け取ったときと同じになる。
//! - **境界は、依頼を受け取ったフレームの位置から決める。** その位置と同じか、後ろの、最初の境界。境界の拍を含むフレームで起きる
//!   ([`Timeline::frame_at`] と同じ決まり)。ブロックは、そのフレームで切る。
//!   計画が替わるたびに決め直す: 拍子を変えても、頭出しをしても、新しい曲の位置から見た次の境界になる。テンポを変えても、
//!   拍は同じ (フレームが変わる)。
//! - **パッドで押した依頼は、押したときに聞こえていた位置から決める** ([`Hearing`])。押してから計画が届くまでに位置は進むので、
//!   受け取った位置から決めると、境界の直前に押したものが、次の境界まで待つ。だから:
//!   - 境界の前に押したものは、届くのが境界のあとでも、その境界に数える。
//!   - 境界を少し過ぎて押したものも、その境界に数える ([`LATE_TOLERANCE_NS`] まで。ただし、境界の間隔の 1/4 まで)。
//!   - どれだけ過ぎたかは、押したときに動いていた時計で数える: 届くまでにテンポが変わっても、押したときの長さのまま。
//!   - どちらも、すぐに起きて、クリップの頭はその境界にある: 頭から鳴っていたのと同じ位置を、途中から鳴らす。
//!   - 届いたのが境界から [`LATE_LIMIT_NS`] よりあとなら、間に合わなかったものとして、次の境界を待つ。
//!   - 出力の時刻が分からないとき (書き出しなど) と、画面・CLI の依頼は、受け取った位置から決める。
//! - **クリップは、自分の時計で回る。** 起動した拍が 0。クリップの中の位置は `(曲の拍 - 頭) mod クリップの長さ` で、すべて整数の
//!   tick。曲の時計から引くだけなので、何周しても、曲とも、ほかのクリップともずれない。
//! - **ループの折り返し**: 鳴っているクリップの頭は、曲と一緒に、ループの長さだけ前へ動く ([`ClipOrigin::moved_back`])。だから、
//!   クリップの中の位置は飛ばず、鳴っている発音も切れない: 折り返しても、折り返さなかったときと 1 ビットも違わない音が続く。
//!   待っている依頼は、折り返したフレームで、ループの始まりを頭にして起きる: 境界がループの外にあっても、待ち続けない。
//! - **頭出し**: 鳴っているクリップは、頭が曲の頭 (拍 0) にあるものとして鳴る。待っている依頼は、移った先で待つ。
//! - **止まっているときの起動**: 曲は、止まっていた位置と同じか前の、最後の境界へ戻ってから動き出す
//!   ([`crate::transport::Jump::Aligned`])。まだ 1 tick も鳴っていないクリップ (頭が、止まっていた位置にあるもの) の頭も一緒に戻るので、
//!   起動したクリップはすぐに鳴り、格子にも合う。前から鳴っていたクリップの頭は、動かさない。
//! - **停止**: 鳴っているクリップも、待っている依頼も、そのまま残る。始め直すと、続きから鳴る・待つ。
//!   カウントインを数えているあいだは、曲が動いていないので、起きない。
//!
//! # フォローアクション
//!
//! 鳴っているクリップが、決めた長さごとに、次に何をするかを自分で決める ([`aoto_core::follow`])。
//!
//! - **エンジンだけで決まる。** 計画は、移りうるクリップをすべて持つ ([`crate::plan`] の `Cells`)。制御側は、報告 ([`Launches`]) で
//!   あとから知るだけで、答えない。起動の世代は変わらない: 移った先も、同じ依頼の続き ([`Active::moved`])。
//! - **クリップの時計で数える。** 頭からの長さが間隔の倍数になる拍を含むフレームで起き、移った先の頭は、その拍ちょうど (フレームの頭では
//!   ない)。だから、トランスポートのループを折り返しても、折り返さなかったときと 1 ビットも違わない。
//! - **1 度ずつ。** もう決めたところ ([`Active::done`]) を覚えているので、計画を取り替えても、流れを開き直しても、同じ拍で 2 度は起きない。
//!   計画で間隔や時計が変わったら、いまの位置と同じか後ろの、最初の倍数で起きる。通り過ぎた倍数を、あとから起こすことはない。
//! - **1 つのフレームで起きるのは、トラックに 1 つまで。** 間隔は [`aoto_core::MIN_FOLLOW`] 以上なので、続けて起きても、次は 120 フレーム以上先。
//! - **同じフレームで、待っている依頼も起きるなら、依頼が勝つ。** 依頼の境界がまだ先なら、それまでフォローアクションは続き、
//!   依頼は自分の境界で、そのとき鳴っているものを置き換える。
//! - **頭出し**: 移った先のクリップが、曲の頭から鳴っていたことになる。移った先の拍がちょうど倍数でも、そこでは起きず、次の倍数で起きる。

use aoto_core::{
    follow::{draw, follow, Followed},
    Beats, ClipId, ClipOrigin, Grid, LaunchAction, LaunchQuantize, SampleFrame, TempoClock,
    TrackId, MAX_TRACKS,
};

use crate::plan::{
    counted_after_turn, counted_from, Cell, ClipPlan, Deed, PlannedLaunch, TrackPlan,
};
use crate::row::{steps_of, RowClock, RowMove, ROW_WORDS};
use crate::song::{Placed, Spot};
use crate::timeline::Timeline;
use aoto_core::Meter;

/// 境界を過ぎて押したパッドを、その境界に数える幅 (ナノ秒)。50 ms: 拍に合わせて叩いたときのずれは、ふつうこれより小さい。
pub const LATE_TOLERANCE_NS: u64 = 50_000_000;
/// 境界からこれより遅れて届いた押しは、次の境界を待つ (ナノ秒)。遅れて起きるほど、頭の音を多く失う。
pub const LATE_LIMIT_NS: u64 = 250_000_000;

/// 押した時刻に、曲のどこが聞こえていたかを決めるもの。
#[derive(Debug, Clone, Copy)]
pub(crate) struct Hearing<'a> {
    /// 次に書くフレームと、それがスピーカーから出る時刻 (ホストの時計、ナノ秒)。
    pub(crate) frame: SampleFrame,
    pub(crate) output: u64,
    /// いまの時計。
    pub(crate) timeline: &'a Timeline,
    pub(crate) passage: Passage,
    pub(crate) past: &'a Past,
}

/// 曲が途切れずに進んでいる区間。
#[derive(Debug, Clone, Copy)]
pub(crate) struct Passage {
    /// 進み始めたフレームと、そこでの拍。
    pub(crate) at: SampleFrame,
    pub(crate) from: Beats,
    /// ループの折り返しで始まったか (折り返しは、待っている依頼が起きるところ)。
    pub(crate) wrapped: bool,
}

impl Passage {
    pub(crate) const START: Self = Self {
        at: SampleFrame::ZERO,
        from: Beats::ZERO,
        wrapped: false,
    };
}

/// 覚えておく、前のテンポの時計の数。遅れを数えるのは [`LATE_LIMIT_NS`] まで。そのあいだに、計画が届くか、曲のテンポの変化を越える
/// フレームが、これより多ければ、押したところは分からない: 起動は、当て推量をせずに、次の境界を待つ。
const PAST_CLOCKS: usize = 256;

/// いまより前のテンポの時計。置き場は最初に用意し、いっぱいなら古いものから上書きする。
#[derive(Debug)]
pub(crate) struct Past {
    clocks: Vec<Option<TempoClock>>,
    /// 終わった時計の数。
    ended: usize,
}

impl Past {
    pub(crate) fn new() -> Self {
        Self {
            clocks: vec![None; PAST_CLOCKS],
            ended: 0,
        }
    }

    /// テンポが変わって、時計 `clock` が終わった。
    pub(crate) fn push(&mut self, clock: TempoClock) {
        if let Some(slot) = self.clocks.get_mut(self.ended % PAST_CLOCKS) {
            *slot = Some(clock);
        }
        self.ended += 1;
    }

    /// いまの時計 `now` と前の時計のうち、`fits` に合う、いちばん新しいものと、その次の時計が始まったフレーム。なければ、いちばん
    /// 古いもの。ただし、忘れた時計があれば、合うのはそれかもしれないので `None`。
    fn clock<'a>(
        &'a self,
        now: &'a Timeline,
        fits: impl Fn(&TempoClock) -> bool,
    ) -> Option<(&'a TempoClock, Option<SampleFrame>)> {
        let kept = self.ended.saturating_sub(PAST_CLOCKS)..self.ended;
        let past = kept.rev().filter_map(|index| {
            let slot = self.clocks.get(index % PAST_CLOCKS)?;
            slot.as_ref()
        });
        // テンポの変わるフレームでは、その 1 フレームだけの時計と、そこまでの時計。
        let plain = now.is_blended().then(|| now.plain());
        let (mut own, mut next) = (now.clock(), None);
        for clock in plain.into_iter().chain(past) {
            if fits(own) {
                return Some((own, next));
            }
            (own, next) = (clock, Some(own.origin()));
        }
        (fits(own) || self.ended <= PAST_CLOCKS).then_some((own, next))
    }
}

impl Hearing<'_> {
    /// `nanos` のあいだに書くフレームの数。
    fn frames(&self, nanos: u64) -> u64 {
        const SECOND: u128 = 1_000_000_000;
        let rate = u128::from(self.timeline.sample_rate().hz());
        let frames = (u128::from(nanos) * rate + SECOND / 2) / SECOND;
        u64::try_from(frames).unwrap_or(u64::MAX)
    }

    /// フレーム `frame` の頭の拍を、そのときの時計で。いまの区間より前は、区間の頭。その時計をもう忘れていれば `None`。
    fn beats_at(&self, frame: SampleFrame) -> Option<Beats> {
        let frame = frame.max(self.passage.at);
        let playing = |clock: &TempoClock| clock.origin() <= frame;
        let (clock, _) = self.past.clock(self.timeline, playing)?;
        Some(clock.beats_at(frame))
    }

    /// 拍 `beats` を含むフレームを、そのときの時計で。
    fn frame_at(&self, beats: Beats) -> Option<SampleFrame> {
        let playing = |clock: &TempoClock| clock.beats_at(clock.origin()) <= beats;
        let (clock, next) = self.past.clock(self.timeline, playing)?;
        // 途中でテンポの変わったフレームは、前の時計が数えるより長く受け持つことがある。
        let last = next.map(|next| SampleFrame::new(next.get().saturating_sub(1)));
        let frame = clock.frame_at(beats);
        Some(last.map_or(frame, |last| frame.min(last)))
    }

    /// `pressed` に押した、格子 `grid` の依頼が起きるはずだった拍。もう過ぎているときだけ返す: まだなら、待てばよい。
    /// `position` は、次に書くフレームの頭の拍。どれだけ前かは、いまのテンポではなく、そのとき動いていた時計で数える。
    fn missed(&self, pressed: u64, grid: Grid, position: Beats, meter: &Meter) -> Option<Beats> {
        let Passage { at, from, wrapped } = self.passage;
        let back = self.frames(self.output.saturating_sub(pressed));
        let back_to = |back: u64| SampleFrame::new(self.frame.get().saturating_sub(back));
        // 折り返し・頭出しの前に押していたら、`from` より前。
        let before = back_to(back) < at;
        let heard = self.beats_at(back_to(back))?;
        let next = meter.at_or_after(grid, heard);
        let after = meter.at_or_after(grid, Beats::from_ticks(next.ticks().saturating_add(1)));
        let quarter = after.ticks().saturating_sub(next.ticks()) / 4;
        let tolerated = back.saturating_add(self.frames(LATE_TOLERANCE_NS));
        let tolerated = self.beats_at(back_to(tolerated))?;
        let earliest = tolerated.max(Beats::from_ticks(heard.ticks().saturating_sub(quarter)));
        let target = if wrapped && (before || earliest <= from) {
            from
        } else {
            meter.at_or_after(grid, earliest)
        };
        if target > position {
            return None;
        }
        let late = self
            .frame
            .get()
            .saturating_sub(self.frame_at(target)?.get());
        (late <= self.frames(LATE_LIMIT_NS)).then_some(target)
    }
}

/// 待っている依頼の世代と、起きる拍。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Mark {
    /// 起動の世代 ([`aoto_core::LaunchRequest::launch`])。
    pub launch: u64,
    pub beat: Beats,
}

/// 鳴っている起動の世代と、クリップの頭。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Active {
    pub launch: u64,
    pub origin: ClipOrigin,
    /// 小節を数える拍子のある、曲の拍: 始まったところ。曲を折り返すと `origin` は前へ動くが、ここは動かない。動くと、鳴っている途中で、
    /// フォローアクションの間隔が変わってしまう。
    pub counted: Beats,
    /// フォローアクションが移した先のクリップ。1 度も移って (頭からやり直して) いなければ `None` で、依頼のクリップが鳴っている。
    pub moved: Option<ClipId>,
    /// この起動で起きたフォローアクションの数 (何もしなかったものも数える)。
    pub step: u64,
    /// クリップの頭から、ここまでのフォローアクションは、もう済んでいる。
    pub done: Beats,
}

/// 1 つのフレームで、トラックに起きたこと。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Fired {
    /// 何も起きなかった。
    Nothing,
    /// 待っていた依頼が起きた。
    Request,
    /// フォローアクションが起きて、別のクリップへ移ったか、頭からやり直したか、止まった。
    Moved,
    /// フォローアクションが起きて、鳴り続けている。
    Stayed,
    /// 曲の配置の境を越えた。声が替わるかは、[`Lane::entry`] で分かる。
    Placed,
}

/// トラックの音の出所。「止めた」と「曲に任せた」は、どちらも起動が鳴っていないが、別のもの。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    /// 曲 ([`crate::song`])。いまの拍に配置がなければ、鳴らない。`launch` は、曲に戻した依頼の世代 (1 度も離れていなければ 0):
    /// 手の上書きが、いつのものかを見分ける。鳴っているものに入り直したかは、これでは決まらない ([`Lane::entry`])。
    Song { launch: u64 },
    /// 起動したクリップ。
    Session(Active),
    /// 止めた。
    Stopped,
}

impl Source {
    /// 開いてから 1 度も離れていない曲。
    pub(crate) const SONG: Self = Self::Song { launch: 0 };

    pub(crate) const fn is_song(&self) -> bool {
        matches!(self, Self::Song { .. })
    }

    /// 鳴っている起動。
    #[must_use]
    pub const fn active(&self) -> Option<Active> {
        match self {
            Self::Session(active) => Some(*active),
            Self::Song { .. } | Self::Stopped => None,
        }
    }

    /// 鳴らしているものの世代: 起動か、曲に戻した依頼のもの。手の上書きが、いまのものかを決める。止めてあれば 0 で、何も鳴らない。
    pub(crate) const fn launch(&self) -> u64 {
        match self {
            Self::Session(active) => active.launch,
            Self::Song { launch } => *launch,
            Self::Stopped => 0,
        }
    }

    pub(crate) const fn active_mut(&mut self) -> Option<&mut Active> {
        match self {
            Self::Session(active) => Some(active),
            Self::Song { .. } | Self::Stopped => None,
        }
    }
}

/// 鳴らしているものに入ったのが、いつか。同じなら、入り直していない。起動の世代と、曲に入った回数は、別々に数えるので、同じ数でも
/// 別のもの。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Entry {
    /// 何も鳴らしていない。
    Silent,
    /// 起動の世代。
    Launch(u64),
    /// 曲の配置に入ったのが、何度めか。
    Song(u64),
    /// フォローアクションで移ったばかり: 世代は同じでも、入り直す。
    Moved,
}

/// トラック 1 つの、起動の状態。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Lane {
    pub source: Source,
    /// 待っている依頼と、起きる拍。
    pub queued: Option<Mark>,
    /// 次のフォローアクションが起きるところ (クリップの頭から)。計画とほかの項目から決まるので、報告には入れない。
    pub next: Option<Beats>,
    /// 曲のどこを鳴らしているか ([`crate::song`])。計画と位置から決まるので、報告には入れない。
    pub(crate) song: Spot,
    /// 計画を受け取ったフレームで、待たずに依頼が起きた ([`Lane::adopt`])。同じフレームで行が移っても、依頼が勝つ。
    pub(crate) asked: bool,
    /// 依頼かフォローアクションで、いまの出所に替わった拍。替わったフレームでだけ見る ([`crate::marks`]) ので、報告には入れない。
    pub(crate) since: Beats,
}

/// 止まっていて、何も待っていない ([`crate::Engine::new`] のエンジンの、はじめの状態)。
impl Default for Lane {
    fn default() -> Self {
        Self::at(Source::Stopped)
    }
}

impl Lane {
    /// 出所が `source` で、何も待っていない。
    pub(crate) const fn at(source: Source) -> Self {
        Self {
            source,
            queued: None,
            next: None,
            song: Spot::NOWHERE,
            asked: false,
            since: Beats::ZERO,
        }
    }

    /// 次のフォローアクションを、曲の拍 `position` から決める: もう済んだところより後ろで、いまの位置と同じか後ろの、最初の倍数。
    fn plan_ahead(&mut self, track: &TrackPlan, position: Beats) {
        self.next = self.source.active().and_then(|active| {
            let follow = self.cell(track)?.1.follow.as_ref()?;
            let every = follow.every(active.counted).ticks();
            let elapsed = active.origin.elapsed(position).ticks();
            let from = active.done.ticks().saturating_add(1).max(elapsed);
            Some(Beats::from_ticks(
                from.div_ceil(every).saturating_mul(every),
            ))
        });
    }

    /// 曲が、止まっているあいだに前へ戻った。済んだところも、いまの位置まで戻す (戻ったぶんを、もう 1 度通る)。
    fn moved_back(&mut self, track: &TrackPlan, position: Beats) {
        if let Some(active) = self.source.active_mut() {
            active.done = active.done.min(active.origin.elapsed(position));
        }
        self.plan_ahead(track, position);
    }

    /// 鳴らしているクリップの、移りうるクリップの中での位置。
    fn cell<'a>(&self, track: &'a TrackPlan) -> Option<(usize, &'a Cell)> {
        let place = track.cells.place(self.sounding(track)?.0.id())?;
        Some((place, track.cells.get(place)?))
    }

    /// 決めた長さだけ鳴ったので、フォローアクションをする。`position` は、このフレームの頭の拍。
    fn step(&mut self, track: &TrackPlan, seed: u32, position: Beats) -> Fired {
        let (Some(active), Some(next)) = (self.source.active(), self.next) else {
            return Fired::Nothing;
        };
        self.next = None;
        let Some((own, cell)) = self.cell(track) else {
            return Fired::Nothing;
        };
        let Some(planned) = &cell.follow else {
            return Fired::Nothing;
        };
        let draw = draw(seed, track.id, active.launch, active.step);
        let deed = planned.action.choose(draw);
        let to = follow(deed, own, &cell.group, draw, |clip| track.cells.place(clip));
        let step = active.step.saturating_add(1);
        let since = u64::try_from(active.origin.after(next)).unwrap_or(0);
        self.since = Beats::from_ticks(since);
        let fired = match to {
            Followed::Stay => {
                self.source = Source::Session(Active {
                    step,
                    done: next,
                    ..active
                });
                Fired::Stayed
            }
            Followed::Stop => {
                self.source = Source::Stopped;
                Fired::Moved
            }
            Followed::Start(place) => {
                let origin = ClipOrigin::from_ticks(active.origin.after(next));
                let to = track.cells.get(place).map(|cell| Active {
                    launch: active.launch,
                    origin,
                    counted: counted_from(origin, position),
                    moved: Some(cell.clip.id()),
                    step,
                    done: Beats::ZERO,
                });
                self.source = to.map_or(Source::Stopped, Source::Session);
                Fired::Moved
            }
        };
        self.plan_ahead(track, position);
        fired
    }

    /// 鳴らしているクリップと、その頭。
    pub(crate) fn sounding<'a>(&self, track: &'a TrackPlan) -> Option<(&'a ClipPlan, ClipOrigin)> {
        if let Some(own) = self.placed(track) {
            return Some((&own.clip, own.origin));
        }
        let active = self.source.active()?;
        let clip = match active.moved {
            Some(clip) => &track.cells.find(clip)?.clip,
            None => match &track.find(active.launch)?.deed {
                Deed::Start(clip) => clip,
                Deed::Stop | Deed::Return | Deed::Withdraw(_) | Deed::Cancelled | Deed::Cut => {
                    return None
                }
            },
        };
        Some((clip, active.origin))
    }

    /// 鳴らしている配置。
    pub(crate) fn placed<'a>(&self, track: &'a TrackPlan) -> Option<&'a Placed> {
        match self.source {
            Source::Song { .. } => self.song.of(&track.song),
            Source::Session(_) | Source::Stopped => None,
        }
    }

    /// 鳴らしているものに入ったのが、いつか。
    pub(crate) const fn entry(&self) -> Entry {
        match &self.source {
            Source::Song { .. } => self.song.entry(),
            Source::Session(active) => Entry::Launch(active.launch),
            Source::Stopped => Entry::Silent,
        }
    }

    /// 計画が替わった。`now` は、次に書くフレームの頭の拍 ([`Spot::follow`])。曲を鳴らしていなければ、曲のどこにもいない。
    pub(crate) fn follow_song(&mut self, track: &TrackPlan, now: Beats) {
        match self.source {
            Source::Song { .. } => self.song.follow(&track.song, now),
            Source::Session(_) | Source::Stopped => self.song.leave(),
        }
    }

    /// 位置が飛んだか、曲に替わった。次のフレームの頭の拍が `before` のフレームで鳴るものに入る ([`Spot::enter`])。
    pub(crate) fn enter_song(&mut self, track: &TrackPlan, before: Beats) {
        match self.source {
            Source::Song { .. } => self.song.enter(&track.song, before),
            Source::Session(_) | Source::Stopped => self.song.leave(),
        }
    }

    /// 曲がクリップの頭より前に戻っていたら (頭出し、直前の境界へ戻っての開始)、クリップの中の位置を変えずに、頭を前の周へ移す。
    /// 頭からの長さが負にならないようにする: 発音は、頭からの tick で見分ける。`position` と `next` は、次に書くフレームの頭と、
    /// その次のフレームの頭の拍。頭がそのフレームの中にあるクリップは、いま始まるところなので、動かさない。
    pub(crate) fn rewind(&mut self, track: &TrackPlan, position: Beats, next: Beats) {
        let Some(length) = self.sounding(track).map(|(clip, _)| clip.loop_length()) else {
            return;
        };
        if let Some(active) = self
            .source
            .active_mut()
            .filter(|active| active.origin >= ClipOrigin::at(next))
        {
            let ahead = u64::try_from(active.origin.after(Beats::ZERO)).unwrap_or(0);
            let ahead = ahead.saturating_sub(position.ticks());
            let laps = ahead.div_ceil(length.ticks());
            let by = Beats::from_ticks(laps.saturating_mul(length.ticks()));
            active.origin = active.origin.moved_back(by);
            self.moved_back(track, position);
        }
    }

    /// 曲がループの長さ `by` だけ戻って、`start` にいる。
    pub(crate) fn wrap(&mut self, track: &TrackPlan, by: Beats, start: Beats) {
        if let Some(active) = self.source.active_mut() {
            active.origin = active.origin.moved_back(by);
            if let Some(counted) = counted_after_turn(active.origin, start) {
                active.counted = counted;
                self.plan_ahead(track, start);
            }
        }
    }

    /// 曲が、止まっていた拍 `from` から、直前の境界 `to` へ戻って動き出す。
    pub(crate) fn align(&mut self, track: &TrackPlan, from: Beats, to: Beats, meter: &Meter) {
        if let Some(active) = self.source.active_mut() {
            if active.origin == ClipOrigin::at(from) {
                active.origin = ClipOrigin::at(to);
                active.counted = to;
            }
        }
        self.aim(track, to, meter);
        self.moved_back(track, to);
    }

    /// 待っている依頼の境界を、曲の拍 `position` から決める。
    fn aim(&mut self, track: &TrackPlan, position: Beats, meter: &Meter) {
        if let Some(queued) = &mut self.queued {
            let grid = track.find(queued.launch).map(|entry| entry.quantize.grid());
            queued.beat = grid.map_or(position, |grid| meter.at_or_after(grid, position));
        }
    }

    /// 計画にもうない (取り消された) 依頼を忘れる。フォローアクションで移った先が鳴っているなら、依頼のクリップが消えていても続き、
    /// 移った先のクリップが消えていれば (消えて、戻っていても) 止まる。
    fn forget_cancelled(&mut self, track: &TrackPlan, applied: u64) {
        let stands = |launch| {
            let found = track.find(launch);
            found.is_some_and(|entry| !matches!(entry.deed, Deed::Cancelled | Deed::Cut))
        };
        let ended = self
            .source
            .active()
            .is_some_and(|active| match active.moved {
                // 依頼は、計画になくてもよい: 行が、頼まれていないトラックで始めたものかもしれない ([`crate::row`])。
                Some(clip) => {
                    let cell = track.cells.find(clip);
                    cell.is_none_or(|cell| cell.returned > applied)
                }
                None => !stands(active.launch),
            });
        if ended {
            self.source = Source::Stopped;
        }
        self.queued = self.queued.filter(|queued| stands(queued.launch));
    }

    /// 依頼 `entry` が、拍 `beat` で起きる。`position` は、いまの曲の拍: それより前のフォローアクションは、済んだことにする。
    /// 曲に戻す依頼は、曲を鳴らさないエンジン (`home` が止めたもの。起動したものだけの書き出し) では、止めるのと同じ。
    fn fire(&mut self, entry: &PlannedLaunch, beat: Beats, position: Beats, home: Source) {
        (self.queued, self.since, self.asked) = (None, beat, true);
        let origin = ClipOrigin::at(beat);
        self.source = match entry.deed {
            Deed::Start(_) => Source::Session(Active {
                launch: entry.launch,
                origin,
                counted: beat,
                moved: None,
                step: 0,
                done: origin.elapsed(position),
            }),
            Deed::Return if home.is_song() => Source::Song {
                launch: entry.launch,
            },
            Deed::Return => home,
            Deed::Stop | Deed::Withdraw(_) | Deed::Cancelled | Deed::Cut => Source::Stopped,
        };
    }

    /// 起動 `launch` の取り下げ `entry` を当てる。まだ待っていれば、待つのをやめるだけ。もう鳴っていれば、止まるのを待つ
    /// (待たない依頼なら、いま止める)。どちらでもなければ、もう用はない。
    fn withdraw(&mut self, entry: &PlannedLaunch, launch: u64, now: &Now<'_>, late: bool) {
        let position = now.position;
        if self.queued.is_some_and(|queued| queued.launch == launch) {
            self.queued = None;
        } else if self
            .source
            .active()
            .is_some_and(|active| active.launch == launch)
        {
            if entry.quantize == LaunchQuantize::None || late {
                self.fire(entry, position, position, now.home);
            } else {
                self.queued = Some(Mark {
                    launch: entry.launch,
                    beat: position,
                });
            }
        }
    }

    /// まだ当てていない依頼 (世代が `applied` より新しいもの) を順に当て、待っている依頼の境界を決め直す。
    /// トラックが 1 度なくなっていたら真: それまでの音は、余韻も捨てる。
    pub(crate) fn adopt(&mut self, track: &TrackPlan, applied: u64, now: &Now<'_>) -> bool {
        self.asked = false;
        if now.sought {
            if let Some(active) = self.source.active_mut() {
                active.origin = ClipOrigin::SONG_START;
                active.counted = Beats::ZERO;
                active.done = active.origin.elapsed(now.position);
            }
        }
        self.forget_cancelled(track, applied);
        let mut cut = false;
        for entry in track.launches.iter().filter(|entry| entry.launch > applied) {
            let late = now.missed((entry.quantize, entry.pressed));
            if let Deed::Withdraw(launch) = entry.deed {
                self.withdraw(entry, launch, now, late.is_some());
            } else if entry.quantize == LaunchQuantize::None {
                cut |= matches!(entry.deed, Deed::Cut);
                // 依頼のあとに頭出しがあれば、頭出しをしたときに鳴っていたことになる。
                let origin = if entry.seeks < now.seeks {
                    Beats::ZERO
                } else {
                    now.launch_beat
                };
                self.fire(entry, origin, now.position, now.home);
                if matches!(entry.deed, Deed::Cut) {
                    // 別のトラックとして、はじめから。
                    self.source = now.home;
                }
            } else if let (Some(beat), Deed::Start(_) | Deed::Stop | Deed::Return) =
                (late, &entry.deed)
            {
                self.fire(entry, beat, now.position, now.home);
            } else {
                self.queued = matches!(entry.deed, Deed::Start(_) | Deed::Stop | Deed::Return)
                    .then_some(Mark {
                        launch: entry.launch,
                        beat: now.position,
                    });
            }
        }
        self.aim(track, now.position, now.meter);
        self.plan_ahead(track, now.position);
        cut
    }

    /// 待っているもの (依頼か、フォローアクション) があるか。
    pub(crate) const fn is_waiting(&self) -> bool {
        self.queued.is_some() || self.next.is_some() || self.song.next().is_some()
    }

    /// `frame` (頭の拍 `position`、次のフレームの頭の拍 `before`) のあいだに起きるものを起こす: 待っている依頼か、それがなければ
    /// 曲の配置の境 (折り返したフレームでは、同じ配置でも入り直す)、フォローアクション。依頼と境が同じフレームなら、依頼を当ててから、
    /// 何を鳴らすかを 1 度だけ決める。`wrapped` は、このフレームで折り返したときの、ループの頭: 待っている依頼は、境界によらず、そこで起きる。
    pub(crate) fn due(
        &mut self,
        track: &TrackPlan,
        (seed, home): (u32, Source),
        (position, before): (Beats, Beats),
        wrapped: Option<Beats>,
    ) -> Fired {
        let queued = self.queued.and_then(|queued| {
            let beat = wrapped.or((queued.beat < before).then_some(queued.beat))?;
            Some((queued.launch, beat))
        });
        if let Some((launch, beat)) = queued {
            let in_song = self.source.is_song();
            match track.find(launch) {
                Some(entry) => self.fire(entry, beat, position, home),
                None => self.queued = None,
            }
            self.plan_ahead(track, position);
            // 曲から曲へ戻っても、鳴っているものは続く。
            if in_song && self.source.is_song() && wrapped.is_none() {
                self.song.go(&track.song, before);
            } else {
                self.enter_song(track, before);
            }
            return Fired::Request;
        }
        if self.source.is_song() {
            if wrapped.is_some() {
                self.enter_song(track, before);
                return Fired::Placed;
            }
            if self.song.next().is_some_and(|next| next < before) {
                self.song.go(&track.song, before);
                return Fired::Placed;
            }
        }
        match self.next_beat() {
            Some(beat) if beat < ClipOrigin::at(before).ticks() => self.step(track, seed, position),
            _ => Fired::Nothing,
        }
    }

    /// このフレームで行が移っても、利用者の依頼が勝つか: 待っている依頼が起きるか (行の起動の一部なら、勝たない)、いま受け取った
    /// 計画の依頼が起きたところ (`fresh`)。
    pub(crate) fn is_asked(
        &self,
        (launch, before): (u64, Beats),
        wrapped: bool,
        fresh: bool,
    ) -> bool {
        let due = self
            .queued
            .is_some_and(|queued| queued.launch != launch && (wrapped || queued.beat < before));
        due || (fresh && self.asked)
    }

    /// 行が移った: 移った先のクリップを頭から鳴らすか、空のスロットなら、止まるか (`stops`)、そのまま続ける。
    /// 行の起動の一部で、まだ待っているものは、もう起きない。
    pub(crate) fn go_with_row(
        &mut self,
        track: &TrackPlan,
        to: &RowMove,
        stops: bool,
        (position, before): (Beats, Beats),
    ) -> Fired {
        self.queued = self.queued.filter(|queued| queued.launch != to.launch);
        let cell = to.place.and_then(|place| track.cells.at_scene(place));
        self.source = match cell {
            Some(cell) => Source::Session(Active {
                launch: to.launch,
                origin: to.origin,
                counted: counted_from(to.origin, position),
                moved: Some(cell.clip.id()),
                step: steps_of(to.step),
                done: Beats::ZERO,
            }),
            None if stops && self.source != Source::Stopped => Source::Stopped,
            None => return Fired::Nothing,
        };
        let since = to.origin.after(Beats::ZERO);
        self.since = Beats::from_ticks(u64::try_from(since).unwrap_or(0));
        self.enter_song(track, before);
        self.plan_ahead(track, position);
        Fired::Moved
    }

    /// 起動 `launch` の一部か、起動したクリップが鳴っている。
    pub(crate) fn keeps_row(&self, launch: u64) -> bool {
        let waits = self.queued.is_some_and(|queued| queued.launch == launch);
        waits || self.source.active().is_some()
    }

    /// 次のフォローアクションが起きる、曲の上の tick (ループを折り返したフレームでは、曲の頭より前にもなる)。
    fn next_beat(&self) -> Option<i64> {
        Some(self.source.active()?.origin.after(self.next?))
    }

    /// 待っている依頼か、次のフォローアクションが起きるフレーム (早いほう)。
    pub(crate) fn next_frame(&self, timeline: &Timeline) -> Option<SampleFrame> {
        let follow = self.next_beat();
        let follow = follow.map(|tick| Beats::from_ticks(u64::try_from(tick).unwrap_or(0)));
        let queued = self.queued.map(|queued| queued.beat);
        let waiting = queued.into_iter().chain(follow);
        let beat = waiting.chain(self.song.next()).min()?;
        Some(timeline.frame_at(beat))
    }
}

/// 計画を受け取ったフレームの、曲のようす。
#[derive(Debug, Clone, Copy)]
pub(crate) struct Now<'a> {
    pub(crate) position: Beats,
    /// 待たない起動の、クリップの頭になる拍。たいていは `position`。位置がまだ決まっていないエンジンが、途中のフレームで
    /// はじめて計画を受け取ったときは、曲が始まった拍 (遅れて届いた計画は、その途中から鳴らす)。
    pub(crate) launch_beat: Beats,
    pub(crate) meter: &'a Meter,
    pub(crate) seeks: u64,
    /// この計画で、頭出しをしたか。
    pub(crate) sought: bool,
    /// まだ何も頼まれていないトラックの出所。
    pub(crate) home: Source,
    /// 曲が動いていて、出力の時刻が分かっていれば、いつ、どこが聞こえていたか。
    pub(crate) hearing: Option<Hearing<'a>>,
}

impl Now<'_> {
    /// 時刻 `pressed` に押した、境界 `quantize` を待つ依頼が、もう過ぎた境界に数えるものなら、その拍 ([`Hearing::missed`])。
    pub(crate) fn missed(
        &self,
        (quantize, pressed): (LaunchQuantize, Option<u64>),
    ) -> Option<Beats> {
        let waits = quantize != LaunchQuantize::None;
        let (hearing, pressed) = (self.hearing.as_ref()?, pressed.filter(|_| waits)?);
        hearing.missed(pressed, quantize.grid(), self.position, self.meter)
    }
}

/// トラック 1 つの起動の状態と、どのトラックのものか。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TrackLane {
    pub track: TrackId,
    pub lane: Lane,
}

/// エンジンが、起動の依頼をどこまで当てて、いま何が鳴り、何を待っているか。固定の大きさで、音声スレッドが確保せずに作る。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Launches {
    /// 当てた依頼の世代の、いちばん大きいもの。
    pub applied: u64,
    /// まだ何も頼まれていないものとは違うトラック (並びに決まりはない)。
    pub lanes: [Option<TrackLane>; MAX_TRACKS],
    /// 起動した行。
    pub row: RowClock,
}

impl Default for Launches {
    fn default() -> Self {
        Self {
            applied: 0,
            lanes: [None; MAX_TRACKS],
            row: RowClock::default(),
        }
    }
}

/// [`Launches`] を数にしたものの長さ: 当てた世代と、行と、トラックごとに [`LANE_WORDS`]。
pub const LAUNCH_WORDS: usize = 1 + ROW_WORDS + MAX_TRACKS * LANE_WORDS;
const LANE_WORDS: usize = 10;

impl Launches {
    /// 音声スレッドから制御側へ、原子的な数の並びで渡すための形。確保しない。
    ///
    /// トラックは ID + 1 (0 は空き)、鳴っているもの・待っているものは、世代 (0 は無い。世代は 1 から) と拍。
    /// 移った先のクリップも ID + 1。最後は、出所 (0 は曲、1 は止めた、2 は起動)。曲なら、鳴っているものの世代は、曲に戻した依頼のもの。
    #[must_use]
    pub fn to_words(&self) -> [u64; LAUNCH_WORDS] {
        let mut words = [0; LAUNCH_WORDS];
        let lanes = self.lanes.iter().map(|held| {
            held.map_or([0; LANE_WORDS], |TrackLane { track, lane }| {
                let (kind, [playing, origin, counted, moved, step, done]) = match lane.source {
                    Source::Song { launch } => (0, [launch, 0, 0, 0, 0, 0]),
                    Source::Stopped => (1, [0; 6]),
                    Source::Session(active) => (
                        2,
                        [
                            active.launch,
                            active.origin.ticks().cast_unsigned(),
                            active.counted.ticks(),
                            active.moved.map_or(0, |clip| clip.get().saturating_add(1)),
                            active.step,
                            active.done.ticks(),
                        ],
                    ),
                };
                let [waiting, target] = lane
                    .queued
                    .map_or([0; 2], |queued| [queued.launch, queued.beat.ticks()]);
                [
                    track.get().saturating_add(1),
                    playing,
                    origin,
                    counted,
                    moved,
                    step,
                    done,
                    waiting,
                    target,
                    kind,
                ]
            })
        });
        let head = std::iter::once(self.applied).chain(self.row.to_words());
        let all = head.chain(lanes.flatten());
        for (place, word) in words.iter_mut().zip(all) {
            *place = word;
        }
        words
    }

    /// [`to_words`](Self::to_words) の逆。
    #[must_use]
    pub fn from_words(words: &[u64; LAUNCH_WORDS]) -> Self {
        let [applied, r0, r1, r2, r3, r4, r5, r6, r7, r8, rest @ ..] = words;
        let row = RowClock::from_words([*r0, *r1, *r2, *r3, *r4, *r5, *r6, *r7, *r8]);
        let mut lanes = [None; MAX_TRACKS];
        for (place, words) in lanes.iter_mut().zip(rest.as_chunks::<LANE_WORDS>().0) {
            let [track, playing, origin, counted, moved, step, done, waiting, target, kind] =
                *words;
            *place = track.checked_sub(1).map(|track| TrackLane {
                track: TrackId::from_number(track),
                lane: Lane {
                    queued: (waiting != 0).then_some(Mark {
                        launch: waiting,
                        beat: Beats::from_ticks(target),
                    }),
                    ..Lane::at(match kind {
                        0 => Source::Song { launch: playing },
                        1 => Source::Stopped,
                        _ => Source::Session(Active {
                            launch: playing,
                            origin: ClipOrigin::from_ticks(origin.cast_signed()),
                            counted: Beats::from_ticks(counted),
                            moved: moved.checked_sub(1).map(ClipId::from_number),
                            step,
                            done: Beats::from_ticks(done),
                        }),
                    })
                },
            });
        }
        Self {
            applied: *applied,
            lanes,
            row,
        }
    }

    /// 制御側が使う形 ([`aoto_core::Session::settle_launches`])。確保する。
    #[must_use]
    pub fn report(&self) -> aoto_core::LaunchReport {
        aoto_core::LaunchReport {
            applied: self.applied,
            row: self.row.report(),
            lanes: self
                .lanes
                .iter()
                .flatten()
                .map(|TrackLane { track, lane }| aoto_core::LaneReport {
                    track: *track,
                    active: lane.source.active().map(|active| aoto_core::ActiveReport {
                        launch: active.launch,
                        origin: active.origin,
                        counted: active.counted,
                        moved: active.moved,
                    }),
                    song: match lane.source {
                        Source::Song { launch } => Some(launch),
                        Source::Session(_) | Source::Stopped => None,
                    },
                    queued: lane.queued.map(|queued| (queued.launch, queued.beat)),
                })
                .collect(),
        }
    }
}

/// 計画に入る、依頼の中身。`clip` は、鳴らすクリップの索引 (起動のときだけ)。
pub(crate) fn deed(action: LaunchAction, clip: Option<std::sync::Arc<ClipPlan>>) -> Deed {
    match (action, clip) {
        (LaunchAction::Start { .. }, Some(clip)) => Deed::Start(clip),
        (LaunchAction::Stop, _) => Deed::Stop,
        (LaunchAction::Return, _) => Deed::Return,
        (LaunchAction::Withdraw { launch }, _) => Deed::Withdraw(launch),
        (LaunchAction::Cut, _) => Deed::Cut,
        (LaunchAction::Start { .. } | LaunchAction::Cancelled, _) => Deed::Cancelled,
    }
}
