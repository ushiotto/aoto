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

use aoto_core::{
    Beats, ClipOrigin, LaunchAction, LaunchQuantize, SampleFrame, TimeSignature, TrackId,
    MAX_TRACKS,
};

use crate::plan::{ClipPlan, Deed, PlannedLaunch, TrackPlan};
use crate::timeline::Timeline;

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
}

/// トラック 1 つの、起動の状態。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Lane {
    /// 鳴っている起動。
    pub active: Option<Active>,
    /// 待っている依頼と、起きる拍。
    pub queued: Option<Mark>,
}

impl Lane {
    pub(crate) const EMPTY: Self = Self {
        active: None,
        queued: None,
    };

    /// 鳴らしているクリップと、その頭。
    pub(crate) fn sounding<'a>(&self, track: &'a TrackPlan) -> Option<(&'a ClipPlan, ClipOrigin)> {
        let active = self.active?;
        let Deed::Start(clip) = &track.find(active.launch)?.deed else {
            return None;
        };
        Some((clip, active.origin))
    }

    /// 曲がクリップの頭より前に戻っていたら (頭出し、直前の境界へ戻っての開始)、クリップの中の位置を変えずに、頭を前の周へ移す。
    /// 頭からの長さが負にならないようにする: 発音は、頭からの tick で見分ける。`position` と `next` は、次に書くフレームの頭と、
    /// その次のフレームの頭の拍。頭がそのフレームの中にあるクリップは、いま始まるところなので、動かさない。
    pub(crate) fn rewind(&mut self, track: &TrackPlan, position: Beats, next: Beats) {
        let Some(length) = self.sounding(track).map(|(clip, _)| clip.loop_length()) else {
            return;
        };
        if let Some(active) = self
            .active
            .as_mut()
            .filter(|active| active.origin >= ClipOrigin::at(next))
        {
            let ahead = u64::try_from(active.origin.after(Beats::ZERO)).unwrap_or(0);
            let ahead = ahead.saturating_sub(position.ticks());
            let laps = ahead.div_ceil(length.ticks());
            let by = Beats::from_ticks(laps.saturating_mul(length.ticks()));
            active.origin = active.origin.moved_back(by);
        }
    }

    /// 曲がループの長さ `by` だけ戻った。
    pub(crate) fn wrap(&mut self, by: Beats) {
        if let Some(active) = &mut self.active {
            active.origin = active.origin.moved_back(by);
        }
    }

    /// 曲が、止まっていた拍 `from` から、直前の境界 `to` へ戻って動き出す。
    pub(crate) fn align(
        &mut self,
        track: &TrackPlan,
        from: Beats,
        to: Beats,
        signature: TimeSignature,
    ) {
        if let Some(active) = &mut self.active {
            if active.origin == ClipOrigin::at(from) {
                active.origin = ClipOrigin::at(to);
            }
        }
        self.aim(track, to, signature);
    }

    /// 待っている依頼の境界を、曲の拍 `position` から決める。
    fn aim(&mut self, track: &TrackPlan, position: Beats, signature: TimeSignature) {
        if let Some(queued) = &mut self.queued {
            let grid = track.find(queued.launch).map(|entry| entry.quantize.grid());
            queued.beat = grid.map_or(position, |grid| grid.at_or_after(position, signature));
        }
    }

    /// 計画にもうない (取り消された) 依頼を忘れる。
    fn forget_cancelled(&mut self, track: &TrackPlan) {
        let stands = |launch| {
            let found = track.find(launch);
            found.is_some_and(|entry| !matches!(entry.deed, Deed::Cancelled | Deed::Cut))
        };
        self.active = self.active.filter(|active| stands(active.launch));
        self.queued = self.queued.filter(|queued| stands(queued.launch));
    }

    /// 依頼 `entry` が、拍 `beat` で起きる。
    fn fire(&mut self, entry: &PlannedLaunch, beat: Beats) {
        self.queued = None;
        self.active = matches!(entry.deed, Deed::Start(_)).then_some(Active {
            launch: entry.launch,
            origin: ClipOrigin::at(beat),
        });
    }

    /// 起動 `launch` の取り下げ `entry` を当てる。まだ待っていれば、待つのをやめるだけ。もう鳴っていれば、止まるのを待つ
    /// (待たない依頼なら、いま止める)。どちらでもなければ、もう用はない。
    fn withdraw(&mut self, entry: &PlannedLaunch, launch: u64, position: Beats) {
        if self.queued.is_some_and(|queued| queued.launch == launch) {
            self.queued = None;
        } else if self.active.is_some_and(|active| active.launch == launch) {
            if entry.quantize == LaunchQuantize::None {
                self.fire(entry, position);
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
    pub(crate) fn adopt(&mut self, track: &TrackPlan, applied: u64, now: &Now) -> bool {
        if now.sought {
            if let Some(active) = &mut self.active {
                active.origin = ClipOrigin::SONG_START;
            }
        }
        self.forget_cancelled(track);
        let mut cut = false;
        for entry in track.launches.iter().filter(|entry| entry.launch > applied) {
            if let Deed::Withdraw(launch) = entry.deed {
                self.withdraw(entry, launch, now.position);
            } else if entry.quantize == LaunchQuantize::None {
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
        self.aim(track, now.position, now.signature);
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
        let lanes = self.lanes.iter().map(|held| {
            held.map_or([0; LANE_WORDS], |TrackLane { track, lane }| {
                let [playing, origin] = lane.active.map_or([0; 2], |active| {
                    [active.launch, active.origin.ticks().cast_unsigned()]
                });
                let [waiting, target] = lane
                    .queued
                    .map_or([0; 2], |queued| [queued.launch, queued.beat.ticks()]);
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
        let mut lanes = [None; MAX_TRACKS];
        for (place, words) in lanes.iter_mut().zip(rest.as_chunks::<LANE_WORDS>().0) {
            let [track, playing, origin, waiting, target] = *words;
            *place = track.checked_sub(1).map(|track| TrackLane {
                track: TrackId::from_number(track),
                lane: Lane {
                    active: (playing != 0).then_some(Active {
                        launch: playing,
                        origin: ClipOrigin::from_ticks(origin.cast_signed()),
                    }),
                    queued: (waiting != 0).then_some(Mark {
                        launch: waiting,
                        beat: Beats::from_ticks(target),
                    }),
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
        aoto_core::LaunchReport {
            applied: self.applied,
            lanes: self
                .lanes
                .iter()
                .flatten()
                .map(|TrackLane { track, lane }| aoto_core::LaneReport {
                    track: *track,
                    active: lane.active.map(|active| (active.launch, active.origin)),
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
        (LaunchAction::Withdraw { launch }, _) => Deed::Withdraw(launch),
        (LaunchAction::Cut, _) => Deed::Cut,
        (LaunchAction::Start { .. } | LaunchAction::Cancelled, _) => Deed::Cancelled,
    }
}
