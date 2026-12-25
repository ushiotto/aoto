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
//! - **クリップの時計は、起動した拍が 0。** クリップの中の位置は `(曲の拍 - 頭の拍) mod クリップの長さ` で、すべて整数の tick。
//!   曲の時計から引くだけなので、何周しても、曲とも、ほかのクリップともずれない。
//! - **頭出し**: 鳴っているクリップは、頭が曲の頭 (拍 0) にあるものとして鳴る。待っている依頼は、移った先で待つ。
//! - **ループの折り返し**: 鳴っているクリップは、曲の位置についていく (頭の拍は変わらない)。待っている依頼は、折り返したフレームで
//!   起きる: 境界がループの外にあっても、待ち続けない。
//! - **停止**: 鳴っているクリップも、待っている依頼も、そのまま残る。始め直すと、続きから鳴る・待つ。
//!   カウントインを数えているあいだは、曲が動いていないので、起きない。

use aoto_core::{
    Beats, LaunchAction, LaunchQuantize, SampleFrame, TimeSignature, TrackId, MAX_TRACKS,
};

use crate::plan::{ClipPlan, Deed, PlannedLaunch, TrackPlan};
use crate::timeline::Timeline;

/// 依頼 1 つの世代と、それが起きた (起きる) 拍。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Mark {
    /// 起動の世代 ([`aoto_core::LaunchRequest::launch`])。
    pub launch: u64,
    pub beat: Beats,
}

/// トラック 1 つの、起動の状態。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Lane {
    /// 鳴っている起動と、クリップの頭がある拍。
    pub active: Option<Mark>,
    /// 待っている依頼と、起きる拍。
    pub queued: Option<Mark>,
}

impl Lane {
    pub(crate) const EMPTY: Self = Self {
        active: None,
        queued: None,
    };

    /// 鳴らしているクリップと、曲の tick をクリップの tick にするときに足す数。
    ///
    /// 足す数は、頭の拍を 0 に合わせるのに要る、最も小さい正の数 (クリップの長さより小さい)。頭が曲の頭にあるクリップでは 0 で、
    /// 曲の tick がそのままクリップの tick になる。
    pub(crate) fn sounding<'a>(&self, track: &'a TrackPlan) -> Option<(&'a ClipPlan, u64)> {
        let mark = self.active?;
        let Deed::Start(clip) = &track.find(mark.launch)?.deed else {
            return None;
        };
        let length = clip.loop_length().ticks();
        let shift = (length - mark.beat.ticks() % length) % length;
        Some((clip, shift))
    }

    /// 計画にもうない (取り消された) 依頼を忘れる。
    fn forget_cancelled(&mut self, track: &TrackPlan) {
        let stands = |mark: &Mark| {
            let found = track.find(mark.launch);
            found.is_some_and(|entry| matches!(entry.deed, Deed::Start(_) | Deed::Stop))
        };
        self.active = self.active.filter(stands);
        self.queued = self.queued.filter(stands);
    }

    /// 依頼 `entry` が、拍 `beat` で起きる。
    fn fire(&mut self, entry: &PlannedLaunch, beat: Beats) {
        self.queued = None;
        self.active = matches!(entry.deed, Deed::Start(_)).then_some(Mark {
            launch: entry.launch,
            beat,
        });
    }

    /// まだ当てていない依頼 (世代が `applied` より新しいもの) を順に当て、待っている依頼の境界を決め直す。
    /// トラックが 1 度なくなっていたら真: それまでの音は、余韻も捨てる。
    pub(crate) fn adopt(&mut self, track: &TrackPlan, applied: u64, now: &Now) -> bool {
        if now.sought {
            if let Some(active) = &mut self.active {
                active.beat = Beats::ZERO;
            }
        }
        self.forget_cancelled(track);
        let mut cut = false;
        for entry in track.launches.iter().filter(|entry| entry.launch > applied) {
            if entry.quantize == LaunchQuantize::None {
                cut |= matches!(entry.deed, Deed::Cut);
                // 依頼のあとに頭出しがあれば、頭出しをしたときに鳴っていたことになる。
                let origin = if entry.seeks < now.seeks {
                    Beats::ZERO
                } else {
                    now.launch_beat
                };
                self.fire(entry, origin);
            } else {
                self.queued = matches!(entry.deed, Deed::Start(_) | Deed::Stop).then_some(Mark {
                    launch: entry.launch,
                    beat: now.position,
                });
            }
        }
        if let Some(queued) = &mut self.queued {
            let grid = track.find(queued.launch).map(|entry| entry.quantize.grid());
            queued.beat = grid.map_or(now.position, |grid| {
                grid.at_or_after(now.position, now.signature)
            });
        }
        cut
    }

    /// 待っている依頼が、拍 `before` より前に起きるなら、起こす。起こしたら真。
    /// `wrapped` は、このフレームで折り返したときの、ループの頭: 待っている依頼は、境界によらず、そこで起きる。
    pub(crate) fn due(&mut self, track: &TrackPlan, before: Beats, wrapped: Option<Beats>) -> bool {
        let Some(queued) = self.queued else {
            return false;
        };
        let Some(beat) = wrapped.or((queued.beat < before).then_some(queued.beat)) else {
            return false;
        };
        match track.find(queued.launch) {
            Some(entry) => self.fire(entry, beat),
            None => self.queued = None,
        }
        true
    }

    /// 待っている依頼が起きるフレーム。
    pub(crate) fn next_frame(&self, timeline: &Timeline) -> Option<SampleFrame> {
        Some(timeline.frame_at(self.queued?.beat))
    }
}

/// 計画を受け取ったフレームの、曲のようす。
#[derive(Debug, Clone, Copy)]
pub(crate) struct Now {
    pub(crate) position: Beats,
    /// 待たない起動の、クリップの頭になる拍。たいていは `position`。位置がまだ決まっていないエンジンが、途中のフレームで
    /// はじめて計画を受け取ったときは、曲が始まった拍 (遅れて届いた計画は、その途中から鳴らす)。
    pub(crate) launch_beat: Beats,
    pub(crate) signature: TimeSignature,
    pub(crate) seeks: u64,
    /// この計画で、頭出しをしたか。
    pub(crate) sought: bool,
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
    /// 鳴っているか、待っているトラック (並びに決まりはない)。
    pub lanes: [Option<TrackLane>; MAX_TRACKS],
}

impl Default for Launches {
    fn default() -> Self {
        Self {
            applied: 0,
            lanes: [None; MAX_TRACKS],
        }
    }
}

/// [`Launches`] を数にしたものの長さ: 当てた世代と、トラックごとに 5 つ。
pub const LAUNCH_WORDS: usize = 1 + MAX_TRACKS * LANE_WORDS;
const LANE_WORDS: usize = 5;

impl Launches {
    /// 音声スレッドから制御側へ、原子的な数の並びで渡すための形。確保しない。
    ///
    /// トラックは ID + 1 (0 は空き)、鳴っているもの・待っているものは、世代 (0 は無い。世代は 1 から) と拍。
    #[must_use]
    pub fn to_words(&self) -> [u64; LAUNCH_WORDS] {
        let mut words = [0; LAUNCH_WORDS];
        let mark = |mark: Option<Mark>| mark.map_or([0; 2], |m| [m.launch, m.beat.ticks()]);
        let lanes = self.lanes.iter().map(|held| {
            held.map_or([0; LANE_WORDS], |TrackLane { track, lane }| {
                let ([playing, origin], [waiting, target]) = (mark(lane.active), mark(lane.queued));
                [
                    track.get().saturating_add(1),
                    playing,
                    origin,
                    waiting,
                    target,
                ]
            })
        });
        let all = std::iter::once(self.applied).chain(lanes.flatten());
        for (place, word) in words.iter_mut().zip(all) {
            *place = word;
        }
        words
    }

    /// [`to_words`](Self::to_words) の逆。
    #[must_use]
    pub fn from_words(words: &[u64; LAUNCH_WORDS]) -> Self {
        let [applied, rest @ ..] = words;
        let mark = |launch, beat| {
            (launch != 0).then_some(Mark {
                launch,
                beat: Beats::from_ticks(beat),
            })
        };
        let mut lanes = [None; MAX_TRACKS];
        for (place, words) in lanes.iter_mut().zip(rest.as_chunks::<LANE_WORDS>().0) {
            let [track, playing, origin, waiting, target] = *words;
            *place = track.checked_sub(1).map(|track| TrackLane {
                track: TrackId::from_number(track),
                lane: Lane {
                    active: mark(playing, origin),
                    queued: mark(waiting, target),
                },
            });
        }
        Self {
            applied: *applied,
            lanes,
        }
    }

    /// 制御側が使う形 ([`aoto_core::Session::settle_launches`])。確保する。
    #[must_use]
    pub fn report(&self) -> aoto_core::LaunchReport {
        let pair = |mark: Mark| (mark.launch, mark.beat);
        aoto_core::LaunchReport {
            applied: self.applied,
            lanes: self
                .lanes
                .iter()
                .flatten()
                .map(|TrackLane { track, lane }| aoto_core::LaneReport {
                    track: *track,
                    active: lane.active.map(pair),
                    queued: lane.queued.map(pair),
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
        (LaunchAction::Cut, _) => Deed::Cut,
        (LaunchAction::Start { .. } | LaunchAction::Cancelled, _) => Deed::Cancelled,
    }
}
