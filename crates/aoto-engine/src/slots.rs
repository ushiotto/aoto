//! トラックごとの状態の置き場 ([`Slots`]) と、それを新しい計画に合わせること ([`Slots::adopt`])。

use aoto_core::{Beats, ClipOrigin, SampleFrame, TrackId, MAX_TRACKS};

use crate::chain::Chain;
use crate::course::{remainder, Course};
use crate::envelope::Score;
use crate::launch::{self, Entry, Fired, Lane, Now};
use crate::live::Group;
use crate::meters::Window;
use crate::monitor::Gate;
use crate::plan::{self, RenderPlan};
use crate::row::RowClock;
use crate::stream::{self, Entrant, Fingers, Flow, Hand, Origin, Outlet};
use crate::strip::Strip;
use crate::timeline::Timeline;
use crate::transport::Lead;
use crate::voices::{self, Moving, Paced, Pool, Tuning};
use crate::Work;

#[cfg(doc)]
use crate::{chain, live, monitor, row};

/// 計画のトラックに、置き場がないときの印。
const NO_SLOT: usize = usize::MAX;

/// トラックごとの状態の置き場 ([`MAX_TRACKS`] 個。`Engine::new` が確保し、増えも減りもしない)。
///
/// 持ち主の表 (`owners`) と中身 (`pools` など) を分けてある: 中身は 1 つが数 KB ある。
/// エフェクトの置き場は、ここにはない: 大きさがデバイスで決まるので、計画が持ってくる ([`chain`])。
pub(super) struct Slots {
    /// 置き場ごとの、いまそこを使っているトラック。
    pub(super) owners: Vec<Option<TrackId>>,
    /// 置き場ごとの、そのトラックのストリップ。
    pub(super) strips: Vec<Strip>,
    /// 置き場ごとの、そのトラックのメーター。
    pub(super) windows: Vec<Window>,
    /// 置き場ごとの、そのトラックの発音。
    pub(super) pools: Vec<Pool>,
    /// 置き場ごとの、そのトラックで弾いた音 ([`live`])。
    pub(super) played: Vec<Pool>,
    /// 置き場ごとの、そのトラックの音源の、動く値 ([`voices::Moving`])。
    pub(super) moving: Vec<Moving>,
    /// 置き場ごとの、そのトラックで押さえている鍵 ([`stream`])。
    pub(super) hands: Vec<Hand>,
    /// 置き場ごとの、そのトラックの入力の音の門 ([`monitor`])。
    pub(super) gates: Vec<Gate>,
    /// どれかのトラックで押さえている鍵の、弾いた音 (置き場によらない)。
    pub(super) fingers: Fingers,
    /// 置き場ごとの、そのトラックの起動の状態 ([`launch`])。
    pub(super) lanes: Vec<Lane>,
    /// 起動した行 ([`row`])。
    pub(super) row: RowClock,
    /// 計画の依頼を、最後に当てたフレーム ([`Lane::is_asked`])。
    pub(super) asked_at: SampleFrame,
    /// 置き場ごとの、発音を最後に合わせたもの ([`Lane::entry`])。違うものが鳴っていたら、入り直している。
    pub(super) sounded: Vec<Entry>,
    /// まだ何も頼まれていないトラックの出所。
    pub(super) home: launch::Source,
    /// 最後に合わせた計画のトラック (並び順) ごとの、置き場の番号。
    pub(super) route: Vec<usize>,
}

/// 動いている曲の、いまのところ ([`Slots::adopt`])。
#[derive(Clone, Copy)]
pub(super) struct Clock<'a> {
    pub(super) timeline: &'a Timeline,
    /// 次に書くフレーム。
    pub(super) frame: SampleFrame,
    /// ループを折り返したフレームで、そのフレームの頭の拍より前に受け持つ長さ (ふだんは 0)。
    pub(super) lead: Lead,
}

/// どの置き場を、計画といまの位置に合わせるか ([`Slots::adopt`])。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Whose {
    /// すべて (計画が替わった)。
    All,
    /// すべて。その前に、押さえている発音をすべて離す (鳴らし直し、頭出し、カウントインの終わり)。
    Retriggered,
    /// 鳴っている起動が変わったところだけ (計画も位置も、そのまま)。
    Changed,
}

impl Slots {
    pub(super) fn new(home: launch::Source) -> Self {
        Self {
            owners: vec![None; MAX_TRACKS],
            strips: vec![Strip::FREE; MAX_TRACKS],
            windows: vec![Window::CLEAR; MAX_TRACKS],
            pools: (0..MAX_TRACKS).map(|_| Pool::new()).collect(),
            played: (0..MAX_TRACKS).map(|_| Pool::played()).collect(),
            moving: vec![Moving::FREE; MAX_TRACKS],
            hands: vec![Hand::default(); MAX_TRACKS],
            gates: vec![Gate::SHUT; MAX_TRACKS],
            fingers: Fingers::NONE,
            lanes: vec![Lane::at(home); MAX_TRACKS],
            row: RowClock::default(),
            asked_at: SampleFrame::ZERO,
            sounded: vec![Entry::Silent; MAX_TRACKS],
            home,
            route: vec![NO_SLOT; MAX_TRACKS],
        }
    }

    /// 持ち主が `leaves` に当てはまる置き場を空ける。鳴っている発音は、その場で捨てる。
    pub(super) fn free(&mut self, leaves: impl Fn(TrackId) -> bool) {
        self.silence(&leaves);
        for (owner, lane) in self.owners.iter_mut().zip(&mut self.lanes) {
            if owner.is_some_and(&leaves) {
                *owner = None;
                *lane = Lane::at(self.home);
            }
        }
    }

    /// 持ち主が `whose` に当てはまる置き場の発音とストリップを、その場で捨てる。何が起動しているかは、残す。
    pub(super) fn silence(&mut self, whose: impl Fn(TrackId) -> bool) {
        let levels = self.strips.iter_mut().zip(&mut self.windows);
        let pools = self.pools.iter_mut().zip(&mut self.played);
        let pools = pools.zip(&mut self.moving);
        let pools = pools.zip(self.hands.iter_mut().zip(&mut self.gates));
        let states = levels.zip(pools).zip(&mut self.sounded);
        for (owner, (((strip, window), (((pool, played), moving), (hand, gate))), sounded)) in
            self.owners.iter().zip(states)
        {
            if owner.is_some_and(&whose) {
                played.clear();
                hand.clear();
                *gate = Gate::SHUT;
                strip.clear();
                *window = Window::CLEAR;
                pool.clear();
                moving.clear();
                *sounded = Entry::Silent;
            }
        }
    }

    /// 鳴っている発音がないか (クリップの音も、弾いた音も、聞いている入力の音も)。
    pub(super) fn is_idle(&self) -> bool {
        self.gates.iter().all(|gate| gate.is_shut())
            && self.pools.iter().chain(&self.played).all(Pool::is_idle)
    }

    /// `track` の置き場。まだなければ、空いているところ。どちらもなければ `None`。
    pub(super) fn place_of(&self, track: TrackId) -> Option<usize> {
        let owners = &self.owners;
        owners
            .iter()
            .position(|owner| *owner == Some(track))
            .or_else(|| owners.iter().position(Option::is_none))
    }

    /// トラックに置き場を割り当てる: いなくなったトラックの置き場を空け、新しいトラックに割り当てる。
    pub(super) fn seat(&mut self, plan: &RenderPlan) {
        // 空けてから割り当てるので、上限ぶんのトラックには必ず置き場がある。
        self.free(|owner| !plan.tracks().iter().any(|track| track.id == owner));
        self.route.fill(NO_SLOT);
        for (position, track) in plan.tracks().iter().enumerate() {
            let Some(index) = self.place_of(track.id) else {
                continue;
            };
            if let (Some(owner), Some(route)) =
                (self.owners.get_mut(index), self.route.get_mut(position))
            {
                *owner = Some(track.id);
                *route = index;
            }
        }
    }

    /// 当てた世代 `applied` のあとで録音の対象から外れたトラックの、弾いた音を離す (いまは入れ直してあっても)。
    /// `frame` は、次に書くフレーム。
    pub(super) fn disarm(
        &mut self,
        plan: &RenderPlan,
        (applied, frame): (u64, SampleFrame),
        flows: &mut [Flow],
        tuning: &Tuning,
    ) {
        for ((track, flow), route) in plan.tracks().iter().zip(flows).zip(&self.route) {
            let (Some(played), Some(hand)) =
                (self.played.get_mut(*route), self.hands.get_mut(*route))
            else {
                continue;
            };
            if track.disarmed > applied {
                played.release_all(tuning);
                hand.clear();
                flow.drop_keys(Group::ALL, frame);
            }
        }
    }

    /// 計画の起動の依頼のうち、まだ当てていないもの (世代が `applied` より新しいもの) を当てる。1 度なくなったトラックの音は、
    /// エフェクトの余韻と、ノートのデバイスの状態 (計画の並び順) も捨てる。
    pub(super) fn launch(
        &mut self,
        plan: &RenderPlan,
        applied: u64,
        now: &Now<'_>,
        (chains, flows, scores): (&mut [Chain], &mut [Flow], &mut [Score]),
    ) {
        let states = chains.iter_mut().zip(flows.iter_mut().zip(scores));
        for (position, (track, (chain, (flow, score)))) in
            plan.tracks().iter().zip(states).enumerate()
        {
            let index = self.route.get(position).copied().unwrap_or(NO_SLOT);
            let lane = self.lanes.get_mut(index);
            if lane.is_some_and(|lane| lane.adopt(track, applied, now)) {
                self.silence(|owner| owner == track.id);
                chain.clear();
                flow.clear();
                score.clear();
            }
        }
    }

    /// 待っている依頼か、次のフォローアクションがあるか。
    pub(super) fn waiting(&self) -> bool {
        self.row.is_waiting() || self.lanes.iter().any(Lane::is_waiting)
    }

    /// 起動したクリップが 1 つも鳴っていなければ、行も終わる。
    pub(super) fn end_row(&mut self) {
        if let Some(row) = self.row.active {
            if !self.lanes.iter().any(|lane| lane.keeps_row(row.launch)) {
                self.row.end();
            }
        }
    }

    /// 待っている依頼とフォローアクションのうち、頭の拍が `now.0`、次のフレームの頭の拍が `now.1` のフレームのものを起こす
    /// ([`Lane::due`])。鳴らすものが 1 つでも変わったら真。起きたフォローアクションと、越えた配置の境の数を `work` に足す。
    pub(super) fn due(
        &mut self,
        plan: &RenderPlan,
        (frame, now): (SampleFrame, (Beats, Beats)),
        wrapped: Option<Beats>,
        work: &mut Work,
    ) -> bool {
        let mut changed = false;
        let row = self.row.due(plan.rows(), plan.follow_seed(), now, wrapped);
        let fresh = self.asked_at == frame;
        for (track, route) in plan.tracks().iter().zip(&self.route) {
            let (Some(lane), Some(sounded)) =
                (self.lanes.get_mut(*route), self.sounded.get_mut(*route))
            else {
                continue;
            };
            let along = row.filter(|row| {
                let asked = lane.is_asked((row.launch, now.1), wrapped.is_some(), fresh);
                track.has_clips && !asked
            });
            let went = along.map_or(Fired::Nothing, |row| {
                lane.go_with_row(track, &row, row.place.is_none() || plan.rows().stops, now)
            });
            let fired = match went {
                Fired::Moved => went,
                _ => lane.due(track, (plan.follow_seed(), self.home), now, wrapped),
            };
            changed |= matches!(fired, Fired::Request | Fired::Moved | Fired::Placed);
            work.follows += u64::from(matches!(fired, Fired::Moved | Fired::Stayed));
            work.placements += u64::from(matches!(fired, Fired::Placed));
            if fired == Fired::Moved {
                // 起動の世代は同じでも、別のクリップか、頭からやり直したクリップ: 起動し直したのと同じに、押さえている発音を離す。
                *sounded = Entry::Moved;
            }
        }
        self.end_row();
        changed
    }

    /// 割り当てた置き場 ([`seat`](Self::seat)) の、エフェクトとストリップの値と、押さえている発音を、計画 `plan` と、
    /// いま鳴っている起動に合わせ、鳴るトラックのチェーンを起こす (`chains` は計画の並び順)。`clock` は、曲が動いていれば、その時計と、次に書くフレーム。
    /// 止まっていれば `None`: どのトラックも、クリップを鳴らしていないものとして扱う (押さえている発音は離す)。
    /// `live` は、ノートの流れの時計 ([`stream`]。止まっていて、何も弾いていなければ `None`)。`frame` は、次に書くフレーム。
    ///
    /// 同じフレームでの順は「消音 (止まった・替わった・起動し直したトラックの発音を離す) → パラメータの目標値 → 発音
    /// (途中から鳴らすもの)」。どれも、このフレームの音を作る前に済む。
    ///
    /// クリップに入ったトラック (起動した・起動し直した、別のクリップに替えた、再生位置を移した、鳴らせる計画がはじめて届いた)
    /// では、そのフレームで鳴っている途中のノートを、途中から鳴らし始める ([`voices`] の「途中から鳴らす」)。
    /// 読んだノートの数を `index_reads` に足す。`retimed` は、曲のテンポの並びが、前に合わせた計画と違うか。
    ///
    /// 同じ中身の計画で 2 度呼んでも、1 度と同じ。だから、計画も位置もそのままで起動だけが起きたとき (`whose` が
    /// [`Whose::Changed`]) は、鳴っている起動が変わったトラックだけを合わせれば足りる: 仕事は、トラックの数ではなく、
    /// 起きた数で決まる。
    pub(super) fn adopt(
        &mut self,
        plan: &RenderPlan,
        whose: Whose,
        (clock, live, frame): (Option<Clock<'_>>, Option<Course<'_>>, SampleFrame),
        (tuning, retimed): (&Tuning, bool),
        (chains, flows): (&mut [Chain], &mut [Flow]),
        index_reads: &mut u64,
    ) {
        let song = clock.map_or(Beats::ZERO, |at| at.timeline.beats_at(at.frame));
        let lead = clock.map_or(Lead::default(), |at| at.lead);
        if let Some(at) = clock.filter(|_| whose != Whose::Changed) {
            let next = at.timeline.beats_at(at.frame.saturating_add(1));
            self.row.rewind(plan.rows(), song, next);
        }
        let tracks = plan.tracks().iter().zip(chains.iter_mut().zip(flows));
        for ((track, (chain, flow)), index) in tracks.zip(self.route.iter().copied()) {
            let (
                Some(lane),
                Some(strip),
                Some(pool),
                Some(played),
                Some(moving),
                Some(hand),
                Some(sounded),
            ) = (
                self.lanes.get_mut(index),
                self.strips.get_mut(index),
                self.pools.get_mut(index),
                self.played.get_mut(index),
                self.moving.get_mut(index),
                self.hands.get_mut(index),
                self.sounded.get_mut(index),
            )
            else {
                continue;
            };
            if whose == Whose::Changed && *sounded == lane.entry() {
                continue;
            }
            if let Some(at) = clock {
                let next = at.timeline.beats_at(at.frame.saturating_add(1));
                lane.rewind(track, song, next);
                match whose {
                    Whose::Retriggered => lane.enter_song(track, next),
                    Whose::All => lane.follow_song(track, song),
                    Whose::Changed => {}
                }
            }
            if track.off && chain.route.is_shut() {
                // オフで、もう何も出ない。拍だけは進めておき、戻したときに、いまの位置から入る。
                *sounded = Entry::Silent;
                continue;
            }
            let sounding = lane.sounding(track);
            let launch = lane.entry();
            // 起動し直した (か、フォローアクションで移った) トラック: 押さえている発音を離して、クリップに入り直したものとして扱う。
            if *sounded != launch {
                pool.release_all(tuning);
            }
            *sounded = launch;
            // ここから先の位置は、クリップの頭から数える。
            let origin = sounding.map_or(ClipOrigin::SONG_START, |(_, origin)| origin);
            // ループを折り返したフレームは、折り返す前の拍から始まっている。続けて書く範囲 (`ClipPlan::schedule_from`) と同じところから
            // 数えないと、そのあいだに始まるノートが、途中から鳴るものと、これから始まるものの、2 つになる。
            let on_song = lane.placed(track);
            let lead = lead.of(on_song.is_some());
            let position = origin.elapsed(song).ticks().saturating_sub(lead.ticks());
            // 配置の始まりを含むフレームは、始まりより手前から始まっている。
            let position = position.max(on_song.map_or(0, |own| own.floor));
            let clip = clock.and(sounding).map(|(clip, _)| clip);
            // 同じクリップを、続けて鳴らしているか。そうでなければ、前のクリップから来た音は、どれも残さない。
            let same = clip.is_some_and(|clip| pool.clip() == Some(clip.id()));
            if !same {
                flow.drop_clip(frame, clip.is_some());
            }
            let changed = flow.take_changed();
            if changed.is_some() {
                // アルペジエーターが現れた・なくなった・並びが変わった: 前の鳴らし方の音は、どれも残さない。
                pool.release_all(tuning);
                played.release_all(tuning);
            }
            let again = flow.forget_waiting();
            let begins = clip.is_some() && pool.clip().is_none();
            let paced = |on| {
                let since = origin.after(Beats::from_ticks(on));
                retimed.then(|| live.map_or(Paced::NOW, |course| course.paced(since)))
            };
            let entered = pool.reconcile(clip, position, tuning, paced) || again;
            moving.settle(&track.dials, pool.is_idle() && played.is_idle());
            pool.unsettle();
            played.unsettle();
            if flow.is_stepped() && live.is_some() {
                let clip = clip.filter(|_| same).map(|clip| (clip, position));
                flow.reconcile(&track.notes, clip, frame);
            }
            // 鳴り終わって、遅らせている音だけが残っているトラックは、ストリップの値だけを合わせる。
            // 止めたトラックの余韻が終わったかは、ここでは見ない (1 フレームでも進むところで render が見る):
            // 1 フレームも進まないうちに止めて始めたら、続けて鳴らしていたのと同じになる。
            if clip.is_some() || !pool.is_idle() || !played.is_idle() || !flow.is_idle() {
                chain.wake(0);
            }
            if begins {
                chain.restart_clocks();
            }
            if chain.is_active() {
                strip.settle(&track.strip, plan.sample_rate());
            }
            let mut outlet = Outlet {
                pool,
                played,
                source: clip.map_or(&track.source, |clip| clip.source(&track.source)),
                tuning,
            };
            // 途中から: クリップのノートと弾いた鍵を集めてから、前のデバイスから順に行き渡らせる。
            let from_top = !same || changed == Some(0);
            let enters = if flow.is_stepped() { from_top } else { entered };
            if let (Some(clip), Some((at, course)), true) = (clip, clock.zip(live), enters) {
                let timeline = at.timeline;
                if clip.reads(timeline.whole_ticks_per_frame()) {
                    let next = origin.elapsed(timeline.beats_at(at.frame.saturating_add(1)));
                    let mut enter = |index: usize, note: &plan::PlannedNote, on: u64| {
                        let since = origin.after(Beats::from_ticks(on));
                        let onset = course.onset(since, at.frame);
                        if track.notes.is_empty() {
                            let source = outlet.source;
                            let age = onset.age.unwrap_or(0);
                            let counted = age as f64 * tuning.pace();
                            let onset = (onset, remainder(since, song, counted));
                            outlet.pool.resume(index, note, on, source, tuning, onset);
                            return;
                        }
                        let own = Entrant {
                            origin: Origin::Clip {
                                id: note.id,
                                index,
                                on,
                            },
                            planned: *note,
                            bend: 1.0,
                            on: stream::floored(timeline, since),
                            onset,
                        };
                        flow.wait(&track.notes, own, &mut outlet);
                    };
                    let order = if track.notes.is_empty() {
                        plan::Order::Oldest
                    } else {
                        // 続けて鳴らしてきたときに残るのは、新しいほう ([`stream`])。
                        plan::Order::Newest
                    };
                    let picked = (order, voices::VOICES_PER_TRACK);
                    clip.under_way(position, next.ticks(), picked, index_reads, &mut enter);
                }
            }
            let Some(live) = live else {
                continue;
            };
            match changed {
                Some(0) => hand.reenter(),
                Some(from) => flow.hand_over(&track.notes, from, (live, frame), &mut outlet),
                None => {}
            }
            if flow.is_stepped() {
                let now = (Some(live), frame, true);
                flow.admit(&track.notes, (&self.fingers, hand), now, &mut outlet);
            }
            flow.begin(&track.notes, (live, frame), &mut outlet);
        }
    }
}
