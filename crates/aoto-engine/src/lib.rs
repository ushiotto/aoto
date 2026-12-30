//! 音声エンジン。[`Engine::render`] は音声スレッドから呼ばれるので、
//! メモリの確保と解放・ロック・I/O をしてはいけない (tests/realtime.rs が検査する)。
//!
//! 鳴らすものは、制御側が前もって作った計画 ([`plan::RenderPlan`]) で受け取る。
//! 計画を音声スレッドに渡し、古いものを制御側に返す口は [`exchange`]。
//!
//! 音を作るのは、トラックごとの発音プール ([`voices`])。計画の索引から、ブロックの中の発音と消音を
//! 起きるフレームの順に取り出し ([`scheduler`])、そのフレームちょうどで発音に当てる。
//! 1 ブロックの仕事は、鳴っている発音の数と、そのブロックのイベントの数で決まる ([`Engine::work`])。
//!
//! 内部は 64-bit float、出力は 32-bit float で、0 dBFS を超えても止めない。リミッターは入れていない。
//!
//! 時計は整数のフレーム。ノートの発音と消音のフレームは [`timeline`] が決める。

// 外から届かないものを `pub` にしない: `pub(crate)` なら、使われなくなったときに、コンパイラが言う。
#![deny(unreachable_pub)]

pub mod chain;
mod envelope;
pub mod exchange;
mod export;
pub mod launch;
mod lfo;
pub mod live;
pub mod loudness;
pub mod marks;
pub mod meters;
mod metronome;
pub mod monitor;
mod names;
// 見張り役は、デバッグの検査つきのビルドにしかない。
#[cfg(all(test, debug_assertions))]
mod no_alloc;
mod notes;
pub mod plan;
pub mod preview;
#[cfg(test)]
mod racks_tests;
pub mod record;
pub mod route;
pub mod row;
pub mod scheduler;
mod song;
mod stems;
mod stream;
pub mod strip;
pub mod synth;
pub mod timeline;
pub mod transport;
pub mod voices;

use aoto_core::{
    BeatPosition, BeatRange, Beats, ClipId, ClipOrigin, DeviceId, FrameRange, Generation, Host,
    Monitor, NoteId, PadId, Project, RecordEdge, Runtime, SampleFrame, SampleRate, TakeEnd,
    TrackId, MAX_TRACKS,
};
use chain::{Around, Chain, Frame, Sides, Tables, TailBound};
use envelope::{Drive, Score};
pub use export::{
    render_blocks, render_extent, render_offline, Export, Extent, Offline, Piece, Tail,
};
use launch::{Entry, Fired, Hearing, Lane, Launches, Now, Passage, Past, TrackLane};
pub use lfo::swung;
use lfo::{SongClock, TrackMods};
use live::{Group, Keys, LiveDeed, LiveEvent, Player, Presses, Strike, Tap};
use loudness::heard::{Hop, Start, Tally};
use marks::{Marker, PlayedMark};
use meters::{Board, Window};
use metronome::{Beat, Metronome};
use monitor::Gate;
use notes::NoteChain;
use plan::{ClipPlan, RenderPlan, Stamp};
use record::{AskedAt, At, RecordOrder, Recorder};
use route::{Cue, Port};
use row::RowClock;
use scheduler::Sink;
use serde::Serialize;
pub use song::{frame_of, song_end, song_frames, Play};
use stems::Taps;
use stream::{signed, Entrant, Fingers, Flow, Hand, Moment, Origin, Outlet};
use strip::{Master, Mix, Paces, Quiet, Strip};
use timeline::Timeline;
use transport::{Applied, Jump, Resume, Transport, Turn};
use voices::{Bus, Census, Moves, Moving, Pool, Trails, Tuning};

/// 1 度に処理するフレーム数の上限。これより長いブロックは、この長さに切って処理する
/// (どこで切っても出力は同じ)。
const CHUNK_FRAMES: usize = timeline::TABLE_FRAMES;

/// フィルターの積分器は、これより小さくなったら 0 にする (-1200 dB)。入力が止まったあとの余韻が、
/// 非正規化数 (denormal) のまま残り続けないようにする。出力は、その前に 0 になっている ([`to_sample`])。
pub(crate) const QUIET: f64 = 1e-60;

/// トラックとマスターの出力の、大きさの上限 (約 +720 dB)。上限の数のトラックを足しても、32-bit float に入る。
const LOUDEST: f64 = 1e36;

/// 計画のトラックに、置き場がないときの印。
const NO_SLOT: usize = usize::MAX;

/// トラックごとの状態の置き場 ([`MAX_TRACKS`] 個。`Engine::new` が確保し、増えも減りもしない)。
///
/// 持ち主の表 (`owners`) と中身 (`pools` など) を分けてある: 中身は 1 つが数 KB ある。
/// エフェクトの置き場は、ここにはない: 大きさがデバイスで決まるので、計画が持ってくる ([`chain`])。
struct Slots {
    /// 置き場ごとの、いまそこを使っているトラック。
    owners: Vec<Option<TrackId>>,
    /// 置き場ごとの、そのトラックのストリップ。
    strips: Vec<Strip>,
    /// 置き場ごとの、そのトラックのメーター。
    windows: Vec<Window>,
    /// 置き場ごとの、そのトラックの発音。
    pools: Vec<Pool>,
    /// 置き場ごとの、そのトラックで弾いた音 ([`live`])。
    played: Vec<Pool>,
    /// 置き場ごとの、そのトラックの音源の、動く値 ([`voices::Moving`])。
    moving: Vec<Moving>,
    /// 置き場ごとの、そのトラックで押さえている鍵 ([`stream`])。
    hands: Vec<Hand>,
    /// 置き場ごとの、そのトラックの入力の音の門 ([`monitor`])。
    gates: Vec<Gate>,
    /// どれかのトラックで押さえている鍵の、弾いた音 (置き場によらない)。
    fingers: Fingers,
    /// 置き場ごとの、そのトラックの起動の状態 ([`launch`])。
    lanes: Vec<Lane>,
    /// 起動した行 ([`row`])。
    row: RowClock,
    /// 計画の依頼を、最後に当てたフレーム ([`Lane::is_asked`])。
    asked_at: SampleFrame,
    /// 置き場ごとの、発音を最後に合わせたもの ([`Lane::entry`])。違うものが鳴っていたら、入り直している。
    sounded: Vec<Entry>,
    /// まだ何も頼まれていないトラックの出所。
    home: launch::Source,
    /// 最後に合わせた計画のトラック (並び順) ごとの、置き場の番号。
    route: Vec<usize>,
}

/// 入力の音の門を開け閉めする長さ (1 秒の、これ分の 1)。
const GATE_PER_SECOND: u32 = 200;

/// 動いている曲の、いまのところ ([`Slots::adopt`])。
#[derive(Clone, Copy)]
struct Clock<'a> {
    timeline: &'a Timeline,
    /// 次に書くフレーム。
    frame: SampleFrame,
    /// ループを折り返したフレームで、そのフレームの頭の拍より前に受け持つ長さ (ふだんは 0)。
    lead: Beats,
}

/// どの置き場を、計画といまの位置に合わせるか ([`Slots::adopt`])。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Whose {
    /// すべて (計画が替わった)。
    All,
    /// すべて。その前に、押さえている発音をすべて離す (鳴らし直し、頭出し、カウントインの終わり)。
    Retriggered,
    /// 鳴っている起動が変わったところだけ (計画も位置も、そのまま)。
    Changed,
}

impl Slots {
    fn new(home: launch::Source) -> Self {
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
    fn free(&mut self, leaves: impl Fn(TrackId) -> bool) {
        self.silence(&leaves);
        for (owner, lane) in self.owners.iter_mut().zip(&mut self.lanes) {
            if owner.is_some_and(&leaves) {
                *owner = None;
                *lane = Lane::at(self.home);
            }
        }
    }

    /// 持ち主が `whose` に当てはまる置き場の発音とストリップを、その場で捨てる。何が起動しているかは、残す。
    fn silence(&mut self, whose: impl Fn(TrackId) -> bool) {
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
    fn is_idle(&self) -> bool {
        self.gates.iter().all(|gate| gate.is_shut())
            && self.pools.iter().chain(&self.played).all(Pool::is_idle)
    }

    /// `track` の置き場。まだなければ、空いているところ。どちらもなければ `None`。
    fn place_of(&self, track: TrackId) -> Option<usize> {
        let owners = &self.owners;
        owners
            .iter()
            .position(|owner| *owner == Some(track))
            .or_else(|| owners.iter().position(Option::is_none))
    }

    /// トラックに置き場を割り当てる: いなくなったトラックの置き場を空け、新しいトラックに割り当てる。
    fn seat(&mut self, plan: &RenderPlan) {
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
    fn disarm(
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
    fn launch(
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
    fn waiting(&self) -> bool {
        self.row.is_waiting() || self.lanes.iter().any(Lane::is_waiting)
    }

    /// 起動したクリップが 1 つも鳴っていなければ、行も終わる。
    fn end_row(&mut self) {
        if let Some(row) = self.row.active {
            if !self.lanes.iter().any(|lane| lane.keeps_row(row.launch)) {
                self.row.end();
            }
        }
    }

    /// 待っている依頼とフォローアクションのうち、頭の拍が `now.0`、次のフレームの頭の拍が `now.1` のフレームのものを起こす
    /// ([`Lane::due`])。鳴らすものが 1 つでも変わったら真。起きたフォローアクションと、越えた配置の境の数を `work` に足す。
    fn due(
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
    /// 読んだノートの数を `index_reads` に足す。
    ///
    /// 同じ中身の計画で 2 度呼んでも、1 度と同じ。だから、計画も位置もそのままで起動だけが起きたとき (`whose` が
    /// [`Whose::Changed`]) は、鳴っている起動が変わったトラックだけを合わせれば足りる: 仕事は、トラックの数ではなく、
    /// 起きた数で決まる。
    fn adopt(
        &mut self,
        plan: &RenderPlan,
        whose: Whose,
        (clock, live, frame): (Option<Clock<'_>>, Option<&Timeline>, SampleFrame),
        tuning: &Tuning,
        (chains, flows): (&mut [Chain], &mut [Flow]),
        index_reads: &mut u64,
    ) {
        let song = clock.map_or(Beats::ZERO, |at| at.timeline.beats_at(at.frame));
        let lead = clock.map_or(Beats::ZERO, |at| at.lead);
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
            let position = origin.elapsed(song).ticks().saturating_sub(lead.ticks());
            // 配置の始まりを含むフレームは、始まりより手前から始まっている。
            let position = position.max(lane.placed(track).map_or(0, |own| own.floor));
            let clip = clock.and(sounding).map(|(clip, _)| clip);
            // 同じクリップを、続けて鳴らしているか。そうでなければ、前のクリップから来た音は、どれも残さない。
            let same = clip.is_some_and(|clip| pool.clip() == Some(clip.id()));
            if !same {
                flow.drop_clip(frame);
            }
            let changed = flow.take_changed();
            if changed.is_some() {
                // アルペジエーターが現れた・なくなった・並びが変わった: 前の鳴らし方の音は、どれも残さない。
                pool.release_all(tuning);
                played.release_all(tuning);
            }
            let again = flow.forget_waiting();
            let begins = clip.is_some() && pool.clip().is_none();
            let entered = pool.reconcile(clip, position, tuning) || again;
            moving.settle(&track.dials, pool.is_idle() && played.is_idle());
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
            if let (Some(clip), Some(at), true) = (clip, clock, enters) {
                let timeline = at.timeline;
                if clip.fits(timeline.whole_ticks_per_frame()) {
                    let next = origin.elapsed(timeline.beats_at(at.frame.saturating_add(1)));
                    let mut enter = |index: usize, note: &plan::PlannedNote, on: u64| {
                        let since = origin.after(Beats::from_ticks(on));
                        let age = timeline.frames_since_tick(since, at.frame);
                        if track.notes.is_empty() {
                            let source = outlet.source;
                            let counted = age as f64 * tuning.pace();
                            let age = (age, remainder(since, song, counted));
                            outlet.pool.resume(index, note, on, source, tuning, age);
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
                            age: Some(age),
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

/// [`Engine::render`] 1 回の仕事を数えたもの。鳴っている発音の数と、ブロックの中のイベントの数で決まり、
/// プロジェクトのノートの数には比例しない (`tests/voices.rs` が上限をかけている)。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Work {
    /// 索引から読んだノートの数 (上限は [`scheduler`] の「仕事の量」)。
    pub index_reads: u64,
    /// 発音に当てた、発音と消音の数。
    pub events: u64,
    /// 発音を見た回数: イベントで区切った区間ごとに、鳴っている発音と、横取りされて消えていく発音 1 つにつき 1 回。
    /// 計画が替わったブロックでは、押さえている発音 1 つにつき、もう 1 回。
    pub voice_visits: u64,
    /// ブロックの途中で起きた、トランスポートの切り替わり (ループの折り返し、カウントインの終わり) の数。
    /// 1 つにつき、置き場を計画に合わせ直す (トラックの数と、途中から鳴らす発音の数の仕事)。
    pub jumps: u64,
    /// 起きたフォローアクションの数 (何もしなかったものも数える)。1 つのフレームに、トラックごとに 1 つまで。
    pub follows: u64,
    /// 越えた、曲の配置の境の数 ([`song`])。1 つにつき、二分探索 1 回。1 つのフレームに、トラックごとに 1 つまで。
    pub placements: u64,
    /// チェーンとストリップを通し、測って、足したフレームの数 (トラックごとに数える)。無音と決まっている区間は通さない。
    pub mixed_frames: u64,
    /// センドと、つなぎ替えている途中の出力に、流したフレームの数 (道ごとに数える)。
    pub sent_frames: u64,
}

/// 発音の、もとの入力。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Input {
    /// クリップのノート。
    Note(NoteId),
    /// 弾いた鍵。何番めに弾いたものか (1 始まり)。
    Key(u64),
}

pub struct Engine {
    /// 再生を始めてからの位置 (フレーム)。拍は `timeline` がここから求める。
    frame: SampleFrame,
    rate: SampleRate,
    /// 曲の上の位置 (動いていれば時計、止まっていれば拍) と、最後に当てた計画の世代 ([`transport`])。
    transport: Transport,
    /// メトロノームの、鳴っている音。
    metronome: Metronome,
    /// `slots` と `transport` が、どの文書の状態か。まだ計画を 1 つも当てていなければ `None`。
    generation: Option<Generation>,
    /// 当てた起動の依頼の世代の、いちばん大きいもの ([`launch`])。
    launched: u64,
    /// 曲が、途切れずに進み始めたところ。
    passage: Passage,
    /// 前のテンポの時計。
    past: Past,
    /// 頼まれた録音の、境 ([`record`])。
    recorder: Recorder,
    /// 頼まれているあいだの、演奏の印 ([`marks`])。
    marker: Marker,
    /// 次に書くフレームがスピーカーから出る時刻 ([`Engine::hear_at`])。
    output: Option<u64>,
    /// `slots` を最後に合わせた計画の印。同じ印の計画が続くあいだ、合わせ直さない。
    adopted: Option<Stamp>,
    /// トラックごとの状態。並び順ではなくトラックの ID に結びつくので、トラックを消したり並べ替えたりしても、
    /// 残ったトラックは自分の状態を使い続ける。
    /// render 中に確保しないよう、上限ぶん (トラックの数 × 発音の数) を最初に用意する。
    /// 上限を超えたトラック (コマンドでは作れない) は鳴らさない。
    slots: Slots,
    /// 最後に受け取った計画の、トラックごとのエフェクトの状態 (計画の並び順。最後に、マスターのものが 1 つ)。その中のデバイスの状態は、デバイスの ID に
    /// 結びつく。置き場は計画が持ってくる: render 中に確保も解放もしない ([`chain`])。
    chains: Vec<Chain>,
    /// 同じ計画が持ってきた、コンプレッサーの鍵の置き場 ([`route`])。ブロックをまたいで持ち越すものは入らない。
    cues: Vec<Cue>,
    /// 同じ計画が持ってきた、トラックごとのノートのデバイスの状態 (計画の並び順。[`stream`])。`chains` と同じに受け渡す。
    flows: Vec<Flow>,
    /// 同じ計画が持ってきた、トラックごとの、エンベロープの時計 (計画の並び順。[`envelope`])。`chains` と同じに受け渡す。
    scores: Vec<Score>,
    /// 同じ計画が持ってきた、曲の時計の履歴。LFO が読む ([`lfo`])。
    clock: SongClock,
    /// `chains` がどの計画のものか。
    housed: Option<Stamp>,
    /// サチュレーターのフィルターのタップ。
    tables: Tables,
    /// ストリップとセンドの、エンベロープの値を追う速さ。
    paces: Paces,
    /// 止めたトラックの余韻を、どこまで待つか。
    tail: TailBound,
    /// 発音を作るのに使う、サンプルレートとテンポで決まる値。
    tuning: Tuning,
    /// 弾いて、押さえている鍵。
    keys: Keys,
    /// 聞くために鳴らして、離すのを待っているパッド。
    presses: Presses,
    /// 曲が止まっているあいだの、弾いた音の時計 ([`Self::clock_in`])。曲が動いていれば `None`。
    free: Option<Timeline>,
    /// 弾いた音の時計が、次に書くフレームの頭で指すはずの時刻。違うところを指していたら、時計が跳んだ。
    beat: i64,
    /// マスターの音量。
    master: Master,
    /// 計画のトラック (並び順) ごとの、ほかのトラックから入ってくる音 ([`route`])。
    inlets: Vec<Inlet>,
    /// 道 1 本ぶんの音を作るところ (`CHUNK_FRAMES` ぶん)。
    branch: Vec<Frame>,
    /// 書き出すステムの取り出し口 ([`stems`])。ふだんは空。
    taps: Taps,
    /// 処理中のトラックの、音源の音 (モノラル。`CHUNK_FRAMES` ぶん)。
    dry: Vec<f64>,
    /// 処理中のトラックの、ステレオの音源 (サンプラー) の音 (`CHUNK_FRAMES` ぶん)。
    broad: Vec<Frame>,
    /// 処理中のトラックの、音源の動いている値 (`CHUNK_FRAMES` ぶん)。
    trails: Trails,
    /// 名指ししたチェーンに向かう、パッドの音。
    sides: Sides,
    /// 処理中のトラックの、チェーンとストリップを通る音 (ステレオ。`CHUNK_FRAMES` ぶん)。
    wet: Vec<Frame>,
    /// マスターのメーター。
    window: Window,
    /// メーターの時計。再生位置と違って、戻らない。
    meter_clock: meters::Clock,
    /// 鳴らしながら測るマスターの大きさ。頼まれていなければ `None` (書き出しは、出来たファイルの音を測る)。
    tally: Option<Box<Tally>>,
    /// 同じフレームのイベントを、いくつからまとめて受け取るか ([`scheduler`] の「まとまり」)。
    /// いつも [`voices::VOICES_PER_TRACK`]。テストだけが、まとめない経路 (`usize::MAX`) と比べるために変える。
    burst: usize,
    /// 無音と決まっている区間の、加工と計測と足し算を省くか。いつも真。テストだけが、省かない経路と比べるために変える。
    rests: bool,
    work: Work,
}

impl Engine {
    /// `sample_rate` が対応する範囲 (`aoto_core::MIN_SAMPLE_RATE_HZ` 以上 `MAX_SAMPLE_RATE_HZ` 以下) の外なら、
    /// 近いほうの端として扱う。
    #[must_use]
    pub fn new(sample_rate: u32) -> Self {
        Self::playing(sample_rate, Play::Launched)
    }

    /// [`new`](Self::new) と同じだが、まだ何も頼まれていないトラックが何を鳴らすかを選べる。
    #[must_use]
    pub fn playing(sample_rate: u32, play: Play) -> Self {
        let rate = SampleRate::clamped(sample_rate);
        let home = match play {
            Play::Launched => launch::Source::Stopped,
            Play::Song => launch::Source::SONG,
        };
        Self {
            frame: SampleFrame::ZERO,
            rate,
            transport: Transport::new(),
            metronome: Metronome::new(rate),
            generation: None,
            launched: 0,
            passage: Passage::START,
            past: Past::new(),
            recorder: Recorder::new(),
            marker: Marker::new(rate),
            output: None,
            adopted: None,
            slots: Slots::new(home),
            chains: Vec::new(),
            cues: Vec::new(),
            flows: Vec::new(),
            scores: Vec::new(),
            clock: SongClock::none(),
            housed: None,
            tables: Tables::new(),
            paces: Paces::new(rate),
            tail: TailBound::at(rate),
            tuning: Tuning::new(rate),
            keys: Keys::NEW,
            presses: Presses::NEW,
            free: None,
            beat: 0,
            master: Master::FREE,
            inlets: (0..MAX_TRACKS).map(|_| Inlet::new()).collect(),
            branch: vec![[0.0; 2]; CHUNK_FRAMES],
            taps: Taps::default(),
            dry: vec![0.0; CHUNK_FRAMES],
            broad: vec![[0.0; 2]; CHUNK_FRAMES],
            trails: Trails::new(CHUNK_FRAMES),
            sides: Sides::new(CHUNK_FRAMES),
            wet: vec![[0.0; 2]; CHUNK_FRAMES],
            window: Window::CLEAR,
            meter_clock: meters::Clock::new(rate.hz()),
            tally: None,
            burst: voices::VOICES_PER_TRACK,
            rests: true,
            work: Work::default(),
        }
    }

    /// 余韻を待つ長さを `tail` にしたエンジン。長さを変えても同じ決まりが成り立つことを、短い時間で確かめるためのもの:
    /// アプリも書き出しも [`Engine::new`] を使う。
    #[must_use]
    pub fn with_tail(mut self, tail: TailBound) -> Self {
        self.tail = tail;
        self
    }

    /// 再生を頭に戻し、トラックごとの状態を捨てる (鳴っている発音も、余韻も)。
    pub fn reset(&mut self) {
        self.frame = SampleFrame::ZERO;
        self.transport = Transport::new();
        self.generation = None;
        self.launched = 0;
        self.metronome.cut();
        self.clear_tracks();
        self.clock.forget();
        self.keys = Keys::NEW;
        self.presses = Presses::NEW;
        self.master.clear();
        self.adopted = None;
        (self.free, self.beat) = (None, 0);
    }

    /// すべてのトラックの音を、その場で捨てる (発音も、エフェクトの余韻も)。何が起動していて、何を待っているかは残す。
    fn silence(&mut self) {
        self.slots.silence(|_| true);
        self.chains.iter_mut().for_each(Chain::clear);
        self.flows.iter_mut().for_each(Flow::clear);
        self.scores.iter_mut().for_each(Score::clear);
    }

    /// トラックごとの状態をすべて捨てる (何が起動しているかも)。
    fn clear_tracks(&mut self) {
        self.slots.free(|_| true);
        self.slots.row = RowClock::default();
        self.chains.iter_mut().for_each(Chain::clear);
        self.flows.iter_mut().for_each(Flow::clear);
        self.scores.iter_mut().for_each(Score::clear);
    }

    /// 鳴っているものがないか (発音も、消えていく発音も、エフェクトの余韻も)。フレームごとの状態だけで決まり、
    /// ブロックの切り方によらない。
    fn is_silent(&self) -> bool {
        self.slots.is_idle() && {
            let resting = |chain: &Chain| chain.is_at_rest() && chain.route.is_quiet();
            self.chains.iter().all(resting)
        }
    }

    /// 鳴っているものがなければ `why`。
    fn quiet(&self, why: Quiet) -> Quiet {
        if self.is_silent() {
            why
        } else {
            Quiet::Sounding
        }
    }

    /// [`is_silent`](Self::is_silent) で、メトロノームも鳴り終わっているか。止めたあとなら、この先はちょうど 0 しか出ない。
    fn is_finished(&self) -> bool {
        self.is_silent() && !self.metronome.is_sounding()
    }

    /// `plan` が持ってきたエフェクトの置き場を、自分のものにする。続けて鳴るデバイスの状態は引き継ぎ、それまでの置き場は
    /// 計画に預ける (制御側が、計画と一緒に解放する)。確保も解放もしない。
    ///
    /// 置き場は 1 度しか受け取れない。ほかのエンジンが受け取ったあとの計画なら偽 ([`RenderPlan`] の写しを渡す)。
    fn house(&mut self, plan: &RenderPlan) -> bool {
        if self.housed == Some(plan.stamp()) {
            return true;
        }
        let Some((mut chains, cues, mut flows, mut scores, mut clock)) = plan.racks().take() else {
            return false;
        };
        let index = plan.index();
        for (own, chain) in chains.iter_mut().enumerate() {
            let mut old = self.chains.iter_mut().enumerate();
            let Some((before, old)) = old.find(|(_, old)| old.host() == chain.host()) else {
                continue;
            };
            // ノートの流れがあるのは、トラックだけ (マスターのチェーンにはない)。
            if let (Some(flow), Some(before)) = (flows.get_mut(own), self.flows.get_mut(before)) {
                flow.follow(before);
            }
            if let (Some(score), Some(before)) = (scores.get_mut(own), self.scores.get_mut(before))
            {
                // 鳴っていないトラックの履歴は、もう捨ててある。マスターの時計は、鳴っていなくても進んでいて、このあと着く音の拍を
                // 遅れのぶん前で読むので、いつも引き継ぐ。
                if old.is_active() || chain.host() == Host::Master {
                    score.follow(before);
                }
            }
            let place = |id: TrackId| index.place(id).filter(|place| *place > own);
            chain.follow(old, place, |id: DeviceId| index.cue(id));
        }
        clock.follow(&mut self.clock);
        self.metronome.aim(plan.latency_frames());
        plan.racks().give_back((
            std::mem::replace(&mut self.chains, chains),
            std::mem::replace(&mut self.cues, cues),
            std::mem::replace(&mut self.flows, flows),
            std::mem::replace(&mut self.scores, scores),
            std::mem::replace(&mut self.clock, clock),
        ));
        self.housed = Some(plan.stamp());
        true
    }

    /// 次の `render` が書くブロックの先頭の位置 (再生を始めてからのフレーム数)。
    #[must_use]
    pub const fn position(&self) -> SampleFrame {
        self.frame
    }

    /// 次の `render` が書くブロックの先頭の位置 (拍。tick に満たない端数まで)。これより前の拍のイベントは、もう起きている。
    ///
    /// 時計がまだないとき (1 度も鳴らしていない、[`locate`](Self::locate) の直後) は `None`: 拍は、次の `render` の
    /// テンポで、頭から [`position`](Self::position) まで数えた位置になる。[`resume`](Self::resume) の
    /// あとなら、1 度も鳴らしていなくても、そこで決めた位置。確保しない。
    #[must_use]
    pub fn beat_position(&self) -> Option<BeatPosition> {
        self.transport.position_at(self.frame)
    }

    /// 曲が動いているか (止まっているあいだと、カウントインを数えているあいだは、動いていない)。
    #[must_use]
    pub const fn is_rolling(&self) -> bool {
        self.transport.is_rolling()
    }

    /// カウントインを数えているか。
    #[must_use]
    pub const fn is_counting_in(&self) -> bool {
        self.transport.is_counting_in()
    }

    /// 数えているカウントインが、次に書くフレームまでに数えた拍。数えていなければ `None`。
    #[must_use]
    pub fn counted(&self) -> Option<Beats> {
        self.transport
            .counted_at(self.frame)
            .map(BeatPosition::beats)
    }

    /// 別のエンジンが、次のブロックから続けるのに要るもの ([`resume`](Self::resume) に渡す)。計画をまだ 1 つも当てて
    /// いなければ `None`: 続けるものがないので、新しいエンジンが、計画をはじめから当てる。確保しない。
    #[must_use]
    pub fn resume_point(&self) -> Option<Resume> {
        Some(Resume {
            frame: self.frame,
            position: self.beat_position()?,
            counted: self.transport.counted_at(self.frame),
            document: self.generation?,
            applied: self.transport.applied(),
            launches: self.launches(),
        })
    }

    /// 起動の依頼をどこまで当てて、いま何が鳴り、何を待っているか。確保しない。
    #[must_use]
    pub fn launches(&self) -> Launches {
        let mut launches = Launches {
            applied: self.launched,
            row: self.slots.row,
            ..Launches::default()
        };
        let seated = self.slots.owners.iter().zip(&self.slots.lanes);
        for (place, (owner, lane)) in launches.lanes.iter_mut().zip(seated) {
            *place = owner
                .filter(|_| lane.source != self.slots.home || lane.queued.is_some())
                .map(|track| TrackLane {
                    track,
                    // 次のフォローアクションと、曲のどこにいるかは、計画と位置から決め直せる。
                    lane: Lane {
                        next: None,
                        song: song::Spot::NOWHERE,
                        since: Beats::ZERO,
                        asked: false,
                        ..*lane
                    },
                });
        }
        launches
    }

    /// 最後に合わせた計画の印。まだ 1 つも合わせていなければ `None`。
    #[must_use]
    pub const fn adopted(&self) -> Option<Stamp> {
        self.adopted
    }

    /// 再生位置を `frame` に移す。拍は、次の `render` のテンポで頭から数えた位置になる (テンポを変えた履歴は捨てる)。
    /// 押さえている発音は離す (余韻は鳴る)。移った先で鳴っている途中のノートは、次の `render` の先頭から、途中から鳴る。
    /// トラックごとのエフェクトの状態 (フィルターなど) は捨てない。
    pub fn locate(&mut self, frame: SampleFrame) {
        self.frame = frame;
        self.transport.locate();
        self.adopted = None;
        for pool in &mut self.slots.pools {
            pool.release_all(&self.tuning);
        }
        self.flows.iter_mut().for_each(Flow::renumber);
        // 移った先では、そこから先の最初のフォローアクションから。
        let lanes = self.slots.lanes.iter_mut();
        for active in lanes.filter_map(|lane| lane.source.active_mut()) {
            active.done = Beats::ZERO;
        }
        if let Some(row) = &mut self.slots.row.active {
            row.done = Beats::ZERO;
        }
    }

    /// `resume` のところから続ける: 次の `render` は、書くブロックの先頭を `resume.position` とし、受け取った計画を、
    /// `resume` を作ったエンジンが最後に当てた計画と比べて当てる。だから、そのあいだに通った頭出し・停止・開始も、
    /// 文書が替わったことも、続けて鳴らしていたときと同じに効き、カウントインは残りを数える。
    /// そのあいだにテンポが変わっても、位置は動かない。
    ///
    /// `position` より前の拍のイベントは、もう起きたものとして扱う: 発音し直さない (鳴っている途中のノートは、
    /// 途中から鳴る)。押さえている発音は離す ([`locate`](Self::locate) と同じ)。トラックごとの状態 (フィルターなど) は捨てない。
    pub fn resume(&mut self, resume: &Resume) {
        self.locate(resume.frame);
        self.transport.resume(resume);
        self.generation = Some(resume.document);
        self.launched = resume.launches.applied;
        self.slots.lanes.fill(Lane::at(self.slots.home));
        self.slots.row = resume.launches.row;
        for TrackLane { track, lane } in resume.launches.lanes.iter().flatten() {
            let Some(index) = self.slots.place_of(*track) else {
                continue;
            };
            if let (Some(owner), Some(place)) = (
                self.slots.owners.get_mut(index),
                self.slots.lanes.get_mut(index),
            ) {
                *owner = Some(*track);
                *place = *lane;
            }
        }
    }

    /// 発音の出入りを数えたもの (すべてのトラックの合計。[`Engine::new`] から)。
    #[must_use]
    pub fn census(&self) -> Census {
        let pools = self.slots.pools.iter().chain(&self.slots.played);
        let pools = pools.map(Pool::census);
        pools.fold(Census::default(), Census::plus)
    }

    /// いま押さえている発音の、トラック・クリップ・ノート。分けた配置のものは、もとの名前 ([`names`])。
    pub fn held(&self) -> impl Iterator<Item = (TrackId, ClipId, NoteId)> + '_ {
        let pools = self.slots.owners.iter().zip(&self.slots.pools);
        pools.flat_map(|(owner, pool)| {
            let held = owner.map(|track| pool.held().map(move |(clip, note)| (track, clip, note)));
            held.into_iter().flatten()
        })
    }

    /// 押さえている発音の、トラックと高さと強さ (発音した順)。弾いた音も、ノートを加工するデバイスが作った音も入る。
    pub fn sounding(&self) -> impl Iterator<Item = (TrackId, u8, u8)> + '_ {
        self.sounding_from().map(|(own, _)| own)
    }

    /// [`sounding`](Self::sounding) と、それぞれの音のもとの入力。
    pub fn sounding_from(&self) -> impl Iterator<Item = ((TrackId, u8, u8), Input)> + '_ {
        let pools = self.slots.pools.iter().zip(&self.slots.played);
        let tracks = self.slots.owners.iter().zip(pools);
        tracks.flat_map(|(owner, (pool, played))| {
            let clip = pool.sounding().map(|(pitch, velocity, note, _)| {
                (pitch, velocity, Input::Note(note.unwrap_or(NoteId::PLAYED)))
            });
            let keys = played.sounding();
            let keys = keys
                .map(|(pitch, velocity, _, tag)| (pitch, velocity, Input::Key(Group::order(tag))));
            clip.chain(keys)
                .filter_map(|(pitch, velocity, from)| Some((((*owner)?, pitch, velocity), from)))
        })
    }

    /// 弾いて、押さえている鍵の数 (ペダルで伸びているものを含む)。
    #[must_use]
    pub fn keys(&self) -> usize {
        self.keys.count()
    }

    /// 最後の [`render`](Self::render) の仕事。
    #[must_use]
    pub const fn work(&self) -> Work {
        self.work
    }

    /// `out` (ステレオ interleaved) を次のブロックで上書きする。
    /// 同じ入力ならブロックの切り方によらず同じ出力になる。
    ///
    /// 何をどう鳴らすかは `plan` がすべて決める (読むだけ)。確保も解放もしない。
    /// `plan` は、前のブロックと別のものでよい。持ち越す状態 (鳴っている発音、トラックごとのフィルターなど、
    /// 再生位置、時計の起点) はエンジンが持っていて、計画を取り替えても途切れない: 中身が同じ計画に取り替えても、
    /// 出力は 1 ビットも変わらない。
    ///
    /// - 計画が前のブロックと違えば、このブロックの先頭で、鳴っている発音を新しい計画に合わせる ([`voices`])。
    ///   新しい計画のノートは、このブロックの先頭のフレームから効く。
    /// - 世代 ([`RenderPlan::generation`]) が前のブロックと違えば、別のプロジェクトに切り替わったので、
    ///   トラックごとの状態をすべて捨てる (別のプロジェクトの同じ数の `TrackId` は、別のトラック)。再生位置も引き継がない:
    ///   曲の頭で止まっているところから、受け取った計画を当てる。
    /// - テンポが前のブロックと違えば、このブロックの先頭で時計を付け替える (位置は途切れない)。
    /// - 止めたトラックは、発音の余韻のあと、チェーンの余韻が聞こえなくなるまで鳴り ([`chain::INAUDIBLE`]。長くても
    ///   [`chain::TAIL_LIMIT_SECONDS`])、そこでエフェクトの状態を捨てる。そのあとの仕事は 0。
    /// - 計画のサンプルレートがエンジンのものと違えば、このブロックは無音にする (位置は進める)。
    ///   違うレートのために作った係数と索引で鳴らすと、高さも長さも違う音になるため。
    ///   鳴っていた発音とエフェクトの状態と、メトロノームの音は、そこで捨てる (余韻もない)。合う計画に戻ると、そのフレームで鳴っている途中の
    ///   ノートは、途中から鳴る ([`voices`] の「途中から鳴らす」)。
    /// - 計画が持ってきたエフェクトの置き場を、ほかのエンジンが先に受け取っていたら ([`chain`])、このブロックは同じように無音にする。
    ///   1 つの計画を 2 つのエンジンで鳴らすときや、前に鳴らした計画に戻すときは、計画の写し ([`Clone`]) を渡す。
    ///
    /// 時計は整数のフレームで、ノートの発音と消音は [`timeline`] が決めたフレームちょうどで起きる。
    pub fn render(&mut self, plan: &RenderPlan, out: &mut [f32]) {
        self.render_live(plan, &[], out);
    }

    /// [`render`](Self::render) と同じだが、弾いた音 `events` を、それぞれのフレームちょうどで鳴らす ([`live`])。
    /// `events` は、起きるフレームの順。同じフレームのものは、並びの順に効く。
    /// 鳴らせないブロック (計画のレートが違う) でも、鍵とペダルの状態は進む: 離した鍵が、押さえたままにならない。
    pub fn render_live(&mut self, plan: &RenderPlan, events: &[LiveEvent], out: &mut [f32]) {
        self.render_heard(plan, events, &[], out);
    }

    /// [`render_live`](Self::render_live) と同じだが、入力の音 `heard` ([`monitor::Ear`] が読んだもの。`out` と同じ長さ) を、
    /// 聞くことにしてあるトラックのチェーンの頭に足す。入力を開いていなければ、空の列を渡す: どのトラックにも、何も足さない。
    ///
    /// 足すところは、クリップの音と同じ。だから、デバイス・音量・パン・ミュート・ソロ・行き先・遅れの補正が、録ったものを鳴らすときと同じに効く。
    pub fn render_heard(
        &mut self,
        plan: &RenderPlan,
        events: &[LiveEvent],
        heard: &[[f64; 2]],
        out: &mut [f32],
    ) {
        out.fill(0.0);
        self.work = Work::default();
        self.recorder.forget_edges();
        self.marker.forget_marks();
        let frames = u64::try_from(out.len() / 2).unwrap_or(u64::MAX);
        let output = self.output;
        self.output = output.map(|output| output.saturating_add(self.nanos(frames)));
        let changed = self.adopted != Some(plan.stamp());
        let opened = self
            .generation
            .is_some_and(|before| before != plan.generation());
        if changed && self.recorder.is_active() {
            self.record_adopting(plan);
        }
        if self.marker.is_active() {
            self.mark_adopting(plan, changed);
        }
        if changed && opened && plan.sample_rate() == self.rate {
            self.open_document(plan);
        }
        // 置き場を受け取る前に見る: 受け取ったあとでは、抜いたデバイスの余韻が見えない。
        let quiet = if changed {
            self.quiet(Quiet::Replaced)
        } else {
            Quiet::Sounding
        };
        if plan.sample_rate() != self.rate || (changed && !self.house(plan)) {
            self.pass_unheard(events, frames);
            return;
        }
        if changed {
            self.adopt(plan, output, quiet);
        }

        let whole = out.len() / 2;
        let mut events = events.iter().peekable();
        let mut rest = out;
        while rest.len() >= 2 {
            let written = whole - rest.len() / 2;
            while let Some(tap) = self.presses.due(self.frame) {
                self.untap(plan, tap);
            }
            while let Some(event) = events.next_if(|event| event.offset <= written) {
                self.play(plan, event.deed);
            }
            // このフレームで起きること (カウントインの終わり、ループの折り返し、起動) を済ませてから、次に起きるフレームの
            // 手前までを書く。1 つのフレームで起きるのは、多くても 1 つずつ (カウントインが終わったフレームが、ループの終わりでも、
            // 境界でもある)。
            let (wrapped, lead) = self.take_jumps(plan);
            if self.launch_due(plan, wrapped.map(|(start, _)| start)) {
                self.work.jumps += 1;
                let quiet = self.quiet(Quiet::Moved);
                self.enter(plan, Whose::Changed, lead, quiet);
            }
            self.clock_in(plan, false);
            if self.recorder.is_active() {
                self.record_due(plan, wrapped);
            }
            if self.marker.is_active() {
                self.mark(plan, wrapped);
            }
            let left = u64::try_from(rest.len() / 2).unwrap_or(u64::MAX);
            let run = self.transport.run(plan.transport(), self.frame, left);
            let run = run.min(self.frames_to_launch(plan).unwrap_or(u64::MAX));
            let run = usize::try_from(run).map_or(rest.len() / 2, |run| run.max(1));
            // 次に弾いた音と、聞くために鳴らしたパッドを離すところの、手前まで。
            let run = events
                .peek()
                .map_or(run, |event| run.min(event.offset - written));
            let end = self.presses.next();
            let end = end.and_then(|end| end.frames_since(self.frame));
            let end = end.and_then(|end| usize::try_from(end).ok());
            let run = end.map_or(run, |end| run.min(end.max(1)));
            let (span, later) = rest.split_at_mut((run * 2).min(rest.len()));
            let heard = heard.get(written..written + span.len() / 2);
            self.render_span(plan, lead, heard.unwrap_or_default(), span);
            if let Some(clock) = self.live_clock() {
                self.beat = signed(clock.beats_at(self.frame).ticks());
            }
            rest = later;
        }
        for event in events {
            self.play(plan, event.deed);
        }
    }

    /// 別の文書: 前の文書の音 (発音も、メトロノームの鳴りかけも)、位置、当てたもの、カウントインを持ち越さない
    /// (再生中でも)。新しい文書は、曲の頭で止まっているところから、この計画を当てる。別の文書の同じ ID は別のものなので、
    /// エフェクトの置き場を受け取る前に、まっさらにしておく。
    fn open_document(&mut self, plan: &RenderPlan) {
        self.generation = Some(plan.generation());
        self.clear_tracks();
        self.clock.forget();
        self.keys.forget();
        self.presses.forget();
        self.metronome.cut();
        self.transport.open();
        self.launched = 0;
        self.master.clear();
        self.window = Window::CLEAR;
    }

    /// 鳴らせない `frames` フレームが過ぎた。鳴らさないあいだに過ぎたイベントは、当てられない。押さえたままの発音を残さないよう、ここで捨てて、
    /// 合う計画が来たら (同じ印でも) 合わせ直す。
    fn pass_unheard(&mut self, events: &[LiveEvent], frames: u64) {
        if self.adopted.take().is_some() {
            self.silence();
            self.metronome.cut();
            self.master.clear();
        }
        for event in events {
            self.keys.apply(event.deed, &mut Mute);
        }
        self.meter_clock.advance(frames);
        self.frame = self.frame.saturating_add(frames);
    }

    /// 新しい計画を当てる: 位置、頼まれた起動、曲の時計。`output` は、このブロックの先頭が出る時刻、`quiet` は、当てる前に鳴っていたか。
    fn adopt(&mut self, plan: &RenderPlan, output: Option<u64>, quiet: Quiet) {
        self.adopted = Some(plan.stamp());
        let transport = plan.transport();
        self.generation = Some(plan.generation());
        self.tuning.set_tempo(plan.bpm().get());
        let unset = self.transport.position_at(self.frame).is_none();
        let sought = transport.seeks != self.transport.applied().seeks;
        let halted = !self.is_rolling();
        let before = self.transport.timeline().cloned();
        let turn = self
            .transport
            .adopt(transport, self.rate, plan.bpm(), self.frame);
        let position = self.transport.position_at(self.frame);
        let position = position.map_or(transport.origin, BeatPosition::beats);
        self.slots.seat(plan);
        if halted || sought || turn == Turn::Retriggered {
            self.pass_from(position, false);
        } else if let Some(before) = before.filter(|before| before.bpm() != plan.bpm()) {
            self.past.push(before);
        }
        let hearing = output.zip(self.transport.timeline());
        let now = Now {
            hearing: hearing.map(|(output, timeline)| Hearing {
                frame: self.frame,
                output,
                timeline,
                passage: self.passage,
                past: &self.past,
            }),
            position,
            launch_beat: match unset {
                true if self.frame == SampleFrame::ZERO => transport.origin,
                true => Beats::ZERO,
                false => position,
            },
            signature: transport.signature,
            seeks: transport.seeks,
            sought,
            home: self.slots.home,
        };
        self.slots.disarm(
            plan,
            (self.launched, self.frame),
            &mut self.flows,
            &self.tuning,
        );
        let states = (&mut *self.chains, &mut *self.flows, &mut *self.scores);
        self.slots.launch(plan, self.launched, &now, states);
        let mut lanes = self.slots.lanes.iter();
        let going = lanes.any(|lane| lane.source.active().is_some() && !lane.asked);
        self.slots
            .row
            .adopt(plan.rows(), self.launched, &now, going);
        self.slots.asked_at = self.frame;
        self.slots.end_row();
        self.launched = plan.launches();
        let whose = match turn {
            Turn::Retriggered => Whose::Retriggered,
            Turn::Kept => Whose::All,
        };
        let moved = quiet != Quiet::Sounding && (sought || turn == Turn::Retriggered);
        let quiet = if moved { Quiet::Moved } else { quiet };
        self.enter(plan, whose, Beats::ZERO, quiet);
    }

    /// このフレームで起きることを済ませる (多くても 2 つ)。返すのは、ループを折り返したなら、その始まりと戻した長さと、
    /// クリップの時計で足りない長さ ([`ClipPlan::schedule_from`])。
    fn take_jumps(&mut self, plan: &RenderPlan) -> (Option<(Beats, Beats)>, Beats) {
        let (mut wrapped, mut lead) = (None, Beats::ZERO);
        for _ in 0..2 {
            let Some(jump) = self.transport.due(plan.transport(), self.frame) else {
                break;
            };
            self.work.jumps += 1;
            match jump {
                Jump::Rolled => self.pass_here(),
                Jump::Aligned { from, to } => {
                    self.pass_here();
                    let signature = plan.transport().signature;
                    for (track, route) in plan.tracks().iter().zip(&self.slots.route) {
                        if let Some(lane) = self.slots.lanes.get_mut(*route) {
                            lane.align(track, from, to, signature);
                        }
                    }
                    let row = &mut self.slots.row;
                    row.align(plan.rows(), from, to, signature);
                }
                Jump::Wrapped {
                    start,
                    by,
                    lead: before,
                } => {
                    // クリップは自分の時計で続く: 頭だけを動かし、鳴っている発音には触らない。
                    self.slots.lanes.iter_mut().for_each(|lane| lane.wrap(by));
                    self.slots.row.wrap(by);
                    // ノートの流れも同じ: ちょうど 1 周ぶん戻す (フレームに満たない端数で、ステップの頭からずれない)。
                    self.shift_live(-signed(by.ticks()));
                    self.beat = signed(start.ticks());
                    self.pass_from(start, true);
                    (wrapped, lead) = (Some((start, by)), before);
                    continue;
                }
            }
            let quiet = self.quiet(Quiet::Moved);
            self.enter(plan, Whose::Retriggered, lead, quiet);
        }
        (wrapped, lead)
    }

    /// 次に書くフレームが、スピーカーから出る時刻 (ホストの時計、ナノ秒)。コールバックの頭で 1 度呼ぶ。分からなければ `None`。
    ///
    /// パッドで押した起動が、どの境界に数えるものだったかを決めるのにだけ使う ([`launch`])。書いた長さのぶんは、自分で進める。
    pub const fn hear_at(&mut self, output: Option<u64>) {
        self.output = output;
    }

    /// 弾いた音のイベント 1 つを、次に書くフレームで起こす。
    fn play(&mut self, plan: &RenderPlan, deed: LiveDeed) {
        self.work.events += 1;
        let now = self.clock_in(plan, true);
        // 鳴っているものがないときに片づけたマスターの音量は、鳴り始めるときの値から。
        self.master.settle(plan, self.rate, Quiet::Sounding);
        if let LiveDeed::Pad {
            track,
            pad,
            velocity,
        } = deed
        {
            self.tap(plan, (track, pad), velocity);
            return;
        }
        if deed == LiveDeed::ReleaseAll {
            // 離してから: 離したあとも鳴り続けるワンショットは、鍵のものと一緒に止まる。
            while let Some(tap) = self.presses.due(SampleFrame::new(u64::MAX)) {
                self.untap(plan, tap);
            }
        }
        let mut band = Band {
            plan,
            slots: &mut self.slots,
            chains: &mut self.chains,
            flows: &mut self.flows,
            tuning: &self.tuning,
            frame: self.frame,
            now,
        };
        self.keys.apply(deed, &mut band);
    }

    /// `track` のドラムのパッド `pad` を、次に書くフレームで 1 度鳴らす ([`live`])。鳴らないパッドなら、何もしない。
    fn tap(&mut self, plan: &RenderPlan, (track, pad): (TrackId, PadId), velocity: u8) {
        let tracks = plan.tracks().iter().zip(self.chains.iter_mut());
        let mut tracks = tracks.zip(&self.slots.route);
        let Some(((track, chain), route)) = tracks.find(|((own, _), _)| own.id == track) else {
            return;
        };
        let (Some(patch), Some(played), Some(strip)) = (
            track.source.pad(pad),
            self.slots.played.get_mut(*route),
            self.slots.strips.get_mut(*route),
        ) else {
            return;
        };
        let until = self.frame.saturating_add(self.tuning.tap_frames());
        let (tap, before) = self.presses.press(track.id, until);
        played.tap((tap.index, tap.tag), patch, velocity, &self.tuning);
        chain.wake(0);
        strip.settle(&track.strip, plan.sample_rate());
        if let Some(before) = before {
            self.untap(plan, before);
        }
    }

    /// 聞くために鳴らしたパッドを離す。
    fn untap(&mut self, plan: &RenderPlan, tap: Tap) {
        let tracks = plan.tracks().iter().zip(&self.slots.route);
        for (_, route) in tracks.filter(|(track, _)| track.id == tap.track) {
            if let Some(played) = self.slots.played.get_mut(*route) {
                played.note_off(tap.index, tap.tag, &self.tuning);
            }
        }
    }

    /// 弾いた音の時計: 曲が動いていれば曲の、止まっていれば自分の。
    fn live_clock(&self) -> Option<&Timeline> {
        self.transport.timeline().or(self.free.as_ref())
    }

    /// 押さえている鍵と、ノートのデバイスが持っている音の時刻を、`by` だけずらす。
    fn shift_live(&mut self, by: i64) {
        self.slots.fingers.shift(by);
        self.flows.iter_mut().for_each(|flow| flow.shift(by));
    }

    /// 弾いた音の時計が、次に書くフレームの頭で指す時刻。時計が跳んでいたら (曲が動き出した・止まった、頭出し)、
    /// 押さえている鍵と、鳴っている音の離す時刻を、同じだけずらす。
    ///
    /// 曲が動いていれば、曲の時計。止まっていれば自分で進み、止めたときは、止めた位置から続く。ただし、どのトラックでも何も押さえて
    /// いない (デバイスも何も持っていない) ところで弾いたら (`played`)、そこが拍 0 になる: 弾いた鍵は、すぐ鳴る。
    fn clock_in(&mut self, plan: &RenderPlan, played: bool) -> i64 {
        // 曲が動いていれば、何を押さえているかは見ない。
        let rolling = self.transport.timeline();
        let holding = rolling.is_none()
            && (self.slots.hands.iter().any(|hand| !hand.is_empty())
                || self.flows.iter().any(Flow::is_holding));
        let restarts = played && !holding;
        let now = if let Some(timeline) = rolling {
            self.free = None;
            timeline.beats_at(self.frame)
        } else if let Some(free) = self.free.as_mut().filter(|_| !restarts) {
            if free.bpm() != plan.bpm() {
                free.retempo(self.frame, plan.bpm());
            }
            free.beats_at(self.frame)
        } else if restarts || holding || !self.flows.iter().all(Flow::is_idle) {
            let from = if restarts { 0 } else { self.beat };
            let from = Beats::from_ticks(u64::try_from(from).unwrap_or(0));
            let position = BeatPosition::new(from, 0);
            let free = Timeline::anchored(self.rate, plan.bpm(), self.frame, position);
            self.free = Some(free);
            from
        } else {
            return self.beat;
        };
        let now = signed(now.ticks());
        let by = now.saturating_sub(self.beat);
        if by != 0 {
            self.shift_live(by);
        }
        self.beat = now;
        now
    }

    /// 曲が、次に書くフレームの、拍 `from` から進み始めた。
    const fn pass_from(&mut self, from: Beats, wrapped: bool) {
        self.passage = Passage {
            at: self.frame,
            from,
            wrapped,
        };
    }

    /// 曲が、いまの位置から進み始めた。
    fn pass_here(&mut self) {
        let position = self.transport.position_at(self.frame);
        self.pass_from(position.map_or(Beats::ZERO, BeatPosition::beats), false);
    }

    /// `frames` フレームの長さ (ナノ秒)。
    fn nanos(&self, frames: u64) -> u64 {
        let nanos = u128::from(frames) * 1_000_000_000 / u128::from(self.rate.hz());
        u64::try_from(nanos).unwrap_or(u64::MAX)
    }

    /// 曲が動いていれば、次に書くフレームで起きる起動・停止・フォローアクションを起こす。鳴らすものが 1 つでも変わったら真。
    fn launch_due(&mut self, plan: &RenderPlan, wrapped: Option<Beats>) -> bool {
        if wrapped.is_none() && !self.slots.waiting() {
            return false;
        }
        let Some(timeline) = self.transport.timeline() else {
            return false;
        };
        let next = self.frame.saturating_add(1);
        let now = (timeline.beats_at(self.frame), timeline.beats_at(next));
        self.slots
            .due(plan, (self.frame, now), wrapped, &mut self.work)
    }

    /// 録音を頼む ([`record`])。次の `render` から効く。前の録音が終わっていなければ、それは印なしで忘れられる
    /// (呼ぶ側が、1 度に 1 本にする)。
    pub const fn record(&mut self, order: RecordOrder) {
        self.recorder.begin(order);
    }

    /// 頼んだ録音を終える: 次の境界で。まだ始まっていなければ、すぐ。
    pub const fn stop_recording(&mut self) {
        self.recorder.stop();
    }

    /// 頼まれた録音を、印を出さずにやめる: 書く側が、もう終わっている。
    pub const fn cancel_recording(&mut self) {
        self.recorder.cancel();
    }

    /// 頼まれた録音が、まだ終わっていないか。
    #[must_use]
    pub const fn is_recording(&self) -> bool {
        self.recorder.is_active()
    }

    /// 最後の `render` のあいだに起きた、録音の境 (起きた順)。
    pub fn record_edges(&self) -> impl Iterator<Item = RecordEdge> + '_ {
        self.recorder.edges()
    }

    /// 演奏の印を頼む ([`marks`])。次の `render` から、終わりの印まで。前の頼みが終わっていなければ、それは印なしで忘れられる。
    pub fn mark_played(&mut self, asked: AskedAt) {
        self.marker.begin(asked);
    }

    /// 頼んだ印を終える: 次の `render` の頭で。
    pub const fn stop_marking(&mut self) {
        self.marker.stop();
    }

    /// 頼まれた印を、終わりの印を出さずにやめる: 受け取る側が、もういない。
    pub const fn cancel_marking(&mut self) {
        self.marker.cancel();
    }

    /// 最後の `render` のあいだの、演奏の印 (起きた順)。
    #[must_use]
    pub fn played_marks(&self) -> &[PlayedMark] {
        self.marker.marks()
    }

    /// `render` の頭で、計画を当てる前に: 終えるよう頼まれたか、計画が、曲を止める・動かす・別の文書にするものなら、ここで終わる。
    fn mark_adopting(&mut self, plan: &RenderPlan, changed: bool) {
        let position = self.transport.position_at(self.frame);
        let position = position.map_or(Beats::ZERO, BeatPosition::beats);
        self.marker.give_up(self.frame, position);
        if plan.sample_rate() != self.rate {
            self.marker.end(TakeEnd::OutputLost, self.frame, position);
        } else if changed {
            let next = (plan.generation(), Applied::of(plan.transport()));
            self.marker.adopt(next, self.frame, position);
        }
    }

    /// 次に書くフレームで起きることが、すべて済んだ。曲が動いていれば、鳴らすものの替わったトラックに印を付ける。
    fn mark(&mut self, plan: &RenderPlan, wrapped: Option<(Beats, Beats)>) {
        let Some(timeline) = self.transport.timeline() else {
            return;
        };
        let at = marks::Sight {
            frame: self.frame,
            position: timeline.beats_at(self.frame),
            next: timeline.beats_at(self.frame.saturating_add(1)),
            wrapped,
        };
        let lanes = &self.slots.lanes;
        let tracks = plan.tracks().iter().zip(&self.slots.route);
        let tracks = tracks.filter_map(|(track, slot)| Some((track, lanes.get(*slot)?, *slot)));
        let now = (plan.generation(), self.transport.applied());
        self.marker.look(&at, now, tracks);
    }

    /// 計画を当てる前に: それが、録っている曲を止める・動かす・別の文書にするものなら、録音はここで終わる。
    fn record_adopting(&mut self, plan: &RenderPlan) {
        let position = self.transport.position_at(self.frame);
        let position = position.map_or(Beats::ZERO, BeatPosition::beats);
        let latency = plan.latency_frames();
        if plan.sample_rate() == self.rate {
            let next = (plan.generation(), Applied::of(plan.transport()));
            self.recorder.adopt(next, self.frame, position, latency);
        } else {
            self.recorder
                .end(TakeEnd::OutputLost, self.frame, position, latency);
        }
    }

    /// 次に書くフレームにある、録音の境を起こす。
    fn record_due(&mut self, plan: &RenderPlan, wrapped: Option<(Beats, Beats)>) {
        let latency = plan.latency_frames();
        if self.recorder.is_given_up() {
            let position = self.transport.position_at(self.frame);
            let position = position.map_or(Beats::ZERO, BeatPosition::beats);
            self.recorder
                .end(TakeEnd::Asked, self.frame, position, latency);
        }
        let Some(timeline) = self.transport.timeline() else {
            return;
        };
        let at = At {
            frame: self.frame,
            position: timeline.beats_at(self.frame),
            next: timeline.beats_at(self.frame.saturating_add(1)),
            wrapped: wrapped.and_then(|(start, by)| {
                BeatRange::new(start, Beats::from_ticks(start.ticks() + by.ticks())).ok()
            }),
            looped: plan.transport().loop_range,
            signature: plan.transport().signature,
            latency,
        };
        self.recorder
            .due(&at, plan.generation(), self.transport.applied());
    }

    /// 次に起動・停止・フォローアクション・録音の境が起きるまでのフレーム数。曲が止まっているか、待っているものがなければ `None`。
    fn frames_to_launch(&self, plan: &RenderPlan) -> Option<u64> {
        let timeline = self.transport.timeline()?;
        let waiting = self.slots.lanes.iter();
        let waiting = waiting.filter_map(|lane| lane.next_frame(timeline));
        let waiting = waiting.chain(self.slots.row.next_frame(timeline));
        let edge = self
            .recorder
            .next_frame(timeline, self.frame, plan.transport().signature);
        let next = waiting.chain(edge).min()?;
        Some(next.frames_since(self.frame).unwrap_or(0).max(1))
    }

    /// 置き場を、計画といまの位置に合わせる。[`Whose::Retriggered`] なら、その前に、押さえている発音をすべて離す
    /// (鳴らし直し・頭出し・カウントインの終わり: 移った先で鳴っているはずのノートは、途中から鳴る)。
    ///
    /// 値の目標が同じなら、向かう途中のもの (ストリップ、マスター) は、そのまま続く: 頭出しをしても、傾斜は
    /// やり直しにも飛ばしにもならない。`quiet` は、合わせる前に、鳴っているものがなかったか ([`Self::quiet`])。
    fn enter(&mut self, plan: &RenderPlan, whose: Whose, lead: Beats, quiet: Quiet) {
        if whose == Whose::Retriggered {
            for pool in &mut self.slots.pools {
                pool.release_all(&self.tuning);
            }
        }
        self.clock_in(plan, false);
        let clock = self.transport.timeline().map(|timeline| Clock {
            timeline,
            frame: self.frame,
            lead,
        });
        let live = self.transport.timeline().or(self.free.as_ref());
        self.slots.adopt(
            plan,
            whose,
            (clock, live, self.frame),
            &self.tuning,
            (&mut self.chains, &mut self.flows),
            &mut self.work.index_reads,
        );
        self.master.settle(plan, self.rate, quiet);
    }

    /// トランスポートに何も起きない範囲 `out` を書く (位置は、その長さだけ進む)。`lead` は、範囲の最初のフレームでループを
    /// 折り返したときの、クリップの時計で足りない長さ ([`ClipPlan::schedule_from`])。
    #[inline]
    fn render_span(&mut self, plan: &RenderPlan, lead: Beats, heard: &[Frame], out: &mut [f32]) {
        let ramp = self.rate.hz() / GATE_PER_SECOND;
        let timeline = self.transport.timeline();
        let live = timeline.or(self.free.as_ref());
        let Slots {
            strips,
            windows,
            pools,
            played,
            moving,
            route,
            lanes,
            hands,
            gates,
            fingers,
            owners: _,
            sounded: _,
            row: _,
            asked_at: _,
            home: _,
        } = &mut self.slots;
        let (mut start, mut offset, mut lead) = (self.frame, 0, lead);
        for chunk in out.chunks_mut(CHUNK_FRAMES * 2) {
            let len = chunk.len() / 2;
            let block = FrameRange::block(start, len);
            let held = self.transport.position_at(start);
            let held = held.map_or(Beats::ZERO, BeatPosition::beats);
            let stops = self.transport.applied().stops;
            self.clock.record(timeline, (held, stops), start, len);
            self.cues.iter_mut().for_each(Cue::clear);
            // マスターに、どこまで音が入ってくるか ([`Inlet::expect`])。
            let mut mixed = (0, false);
            // 音の来るものが先に並んでいるので、頭から 1 度なぞれば、入ってくる音はそろっている。
            let states = self.chains.iter_mut().zip(&mut self.flows);
            let states = states.zip(&mut self.scores);
            let tracks = plan.tracks().iter().zip(states).enumerate();
            for ((position, (track, ((chain, flow), score))), route) in tracks.zip(route.iter()) {
                let (
                    Some(lane),
                    Some(strip),
                    Some(window),
                    Some(pool),
                    Some(played),
                    Some(moving),
                    Some(hand),
                    Some(gate),
                ) = (
                    lanes.get(*route),
                    strips.get_mut(*route),
                    windows.get_mut(*route),
                    pools.get_mut(*route),
                    played.get_mut(*route),
                    moving.get_mut(*route),
                    hands.get_mut(*route),
                    gates.get_mut(*route),
                )
                else {
                    continue;
                };
                // 曲が止まっているあいだは、どのトラックも、クリップを鳴らしていない (余韻だけが鳴る)。
                let sounding = timeline.and(lane.sounding(track));
                let origin = sounding.map_or(ClipOrigin::SONG_START, |(_, origin)| origin);
                let clip = sounding.map(|(clip, _)| clip);
                let inlet = self.inlets.get_mut(position);
                let inlet = inlet.filter(|inlet| inlet.fed > 0);
                let voiceless = inlet.is_some();
                let idle = clip.is_none() && pool.is_idle() && played.is_idle();
                let idle = idle && flow.is_idle() && !hand.is_entering();
                // 入力の音。届いていなければ (聞くのをやめたあとは、もう下がりきっている)、門はすぐ閉じる。
                let heard = heard.get(offset..offset + len);
                if heard.is_none() {
                    *gate = Gate::SHUT;
                }
                let open = match track.monitor {
                    Monitor::Off => false,
                    Monitor::Auto => clip.is_none(),
                    Monitor::In => true,
                };
                if idle {
                    moving.clear();
                }
                let listening = heard.filter(|_| open || !gate.is_shut());
                let idle = idle && listening.is_none();
                if idle && inlet.is_none() && !chain.is_active() {
                    strip.clear();
                    continue;
                }
                let drive = !(track.lanes.is_empty() && track.mods.is_empty());
                let drive = drive.then(|| {
                    let playing = sounding.zip(timeline);
                    let launch = lane.source.launch();
                    let playing = playing.map(|((clip, origin), timeline)| {
                        let drawn = lane.placed(track).map_or(clip.id(), |own| own.line);
                        (launch, drawn, clip.loop_length(), origin, timeline)
                    });
                    score.record(playing, block.start(), len);
                    // 配置のないところでも、曲が止まっていても、曲の線は動かす。
                    let song = lane.source.is_song();
                    let song = song.then(|| (launch, timeline.ok_or(held)));
                    score.record_song(song, block.start(), len);
                    Drive {
                        score,
                        lanes: &track.lanes,
                        clock: &self.clock,
                        mods: &track.mods,
                        stamp: plan.stamp().to_raw(),
                    }
                });
                // LFO がなく、読める長さのどこにも線がなければ、エンベロープのないトラックと同じ道を通す。
                let drive = drive
                    .filter(|drive| !drive.mods.is_empty() || !drive.score.is_still(drive.lanes));
                let Some(wet) = self.wet.get_mut(..len) else {
                    continue;
                };
                // 入ってくる音: `fed` フレームめまで。`steady` なら、このあとも続く。`heard` は、無音でないかもしれないか。
                let struck = !voiceless && !idle;
                let (fed, steady, heard) = if let Some(inlet) = inlet {
                    if !chain.is_active() {
                        strip.settle(&track.strip, self.rate);
                        strip.begin(inlet.since);
                    }
                    chain.wake(inlet.since);
                    inlet.drain(wet)
                } else if idle {
                    // 余韻だけ。
                    wet.fill([0.0; 2]);
                    (0, false, false)
                } else {
                    let (Some(dry), Some(broad)) =
                        (self.dry.get_mut(..len), self.broad.get_mut(..len))
                    else {
                        continue;
                    };
                    let moves = moving.write(&track.dials, drive.as_ref(), &mut self.trails, len);
                    dry.fill(0.0);
                    broad.fill([0.0; 2]);
                    self.sides.begin(len);
                    let mut stage = Stage {
                        outlet: Outlet {
                            pool,
                            played,
                            source: clip.map_or(&track.source, |clip| clip.source(&track.source)),
                            tuning: &self.tuning,
                        },
                        dry,
                        broad,
                        moves,
                        sides: &mut self.sides,
                        sampled: false,
                        block,
                        done: 0,
                        lived: 0,
                        clip,
                        clock: timeline.map(|timeline| (timeline, origin)),
                        notes: &track.notes,
                        flow,
                        hands: (fingers, hand),
                        live,
                        turned: block.start(),
                        together: track.source.has_chokes(),
                        burst: self.burst,
                        events: 0,
                    };
                    if let (Some(clip), Some(timeline)) = (clip, timeline) {
                        // 引けない索引 (別のテンポのために作ったもの) は、鳴らさない。エンジンは、計画のテンポで時計を作るので、
                        // ここで断られることはない。
                        let reads = &mut self.work.index_reads;
                        let floor = lane.placed(track).map_or(0, |own| own.floor);
                        let from = (lead, floor);
                        clip.schedule_from(timeline, origin, from, block, reads, &mut stage);
                    }
                    stage.advance(block.end());
                    self.work.events += stage.events;
                    let (mut lived, mut sampled) = (stage.lived, stage.sampled);
                    let written = stage.writes_keys();
                    if !written {
                        // 弾いた音は、クリップの音のあとに足す (足す順は、ブロックの切り方によらない)。
                        let mut bus = Bus::new(dry, broad, (&mut self.sides, 0), moves);
                        lived = lived.max(played.render(&mut bus));
                        sampled |= bus.sampled;
                    }
                    if clip.is_none() && pool.is_idle() && played.is_idle() && flow.is_idle() {
                        // このブロックで鳴り終わった。ブロックの切り方によらず、次に鳴る音は、そのときの値から始まる。
                        moving.clear();
                    }
                    for (frame, x) in wet.iter_mut().zip(dry.iter()) {
                        *frame = [*x; 2];
                    }
                    if sampled {
                        for ([l, r], [a, b]) in wet.iter_mut().zip(broad.iter()) {
                            *l += a;
                            *r += b;
                        }
                    }
                    // 発音かクリップのあるところまで。そこから先は、チェーンの余韻だけ。
                    let fed = if clip.is_some() { len } else { lived };
                    let (mut fed, mut steady) = (
                        fed,
                        clip.is_some() || !pool.is_idle() || !played.is_idle() || !flow.is_idle(),
                    );
                    if let Some(heard) = listening {
                        if !chain.is_active() {
                            strip.settle(&track.strip, self.rate);
                        }
                        chain.wake(0);
                        let passed = gate.pass(open, ramp, heard, wet);
                        (fed, steady) = (fed.max(passed), steady || !gate.is_shut());
                        lived = lived.max(passed);
                    }
                    (fed, steady, lived > 0)
                };
                // この先に鳴り始める道があれば、そこへ入る音は、ここの音と同じだけ前から鳴っている。
                let since = strip.heard();
                let resting = chain.is_still(&self.cues) && !chain.ramping();
                let resting = resting && chain.route.is_at_rest() && drive.is_none();
                if self.rests && steady && fed == len && !heard && resting && !strip.ramping() {
                    // 発音も余韻もなく、向かう途中の値もない: 通しても、足すのは 0。時計だけを進める
                    // (メーターの区切りは、書いたフレームの数で決まるので、測らなければ無音)。
                    chain.rest(len);
                    let behind = chain.route.main().map_or(0, |main| main.plan.late);
                    strip.skip(len, behind, self.rate);
                    for edge in chain.route.edges() {
                        let reach = edge.reach(len, len, true);
                        expect(&mut self.inlets, &mut mixed, &edge.plan, (reach, since));
                    }
                    continue;
                }
                let (sounding, silent) = wet.split_at_mut(fed);
                let around = Around {
                    tables: &self.tables,
                    cues: &self.cues,
                    at: 0,
                    drive,
                    // 余韻だけのブロックには、発音がない。
                    sides: struck.then_some(&self.sides),
                };
                chain.process(around, sounding);
                let mut lived = fed;
                if !steady {
                    let around = Around { at: fed, ..around };
                    lived += chain.ring(around, self.tail, silent);
                }
                // チェーンが鳴り終わったあとも、遅らせている音が出きるまでは流す。
                let (flow, draining) = chain.route.extent(lived, len);
                let active = steady || chain.is_live() || draining;
                for edge in chain.route.edges() {
                    let reach = edge.reach(flow, len, active);
                    expect(&mut self.inlets, &mut mixed, &edge.plan, (reach, since));
                }
                let wet = wet.get_mut(..flow).unwrap_or_default();
                let (inlets, sent) = (&mut self.inlets, &mut self.work.sent_frames);
                let cues = &mut self.cues;
                let mut carry = |to: &route::EdgePlan, frames: &[Frame]| {
                    if let Port::Key(_) = to.port {
                        if let Some(cue) = to.cue.and_then(|cue| cues.get_mut(cue)) {
                            cue.add(frames);
                        }
                        return;
                    }
                    match to.feeds() {
                        Some(Host::Track(at)) => {
                            if let Some(next) = inlets.get_mut(at) {
                                next.add(frames);
                            }
                        }
                        Some(Host::Master) => mix(frames, chunk),
                        None => {}
                    }
                };
                let mix = Mix {
                    drive,
                    plan: &track.strip,
                    rate: self.rate,
                    paces: &self.paces,
                };
                chain
                    .route
                    .branch(wet, (&*strip, &mix), &mut self.branch, |to, frames| {
                        *sent += frames.len() as u64;
                        carry(to, frames);
                    });
                chain.route.delay(wet, &mut self.branch);
                let behind = chain.route.main().map_or(0, |main| main.plan.late);
                strip.process_with(&mix, behind, wet);
                window.add(&self.meter_clock, offset, wet);
                if let Some(main) = chain.route.main() {
                    main.enter(wet);
                    self.taps.hear(position, wet);
                    carry(&main.plan, wet);
                }
                self.work.mixed_frames += flow as u64;
                if !active {
                    // 鳴り終わったフレームで捨てる (次のブロックの先頭まで持ち越さない): 止めているあいだを
                    // どこで切っても、次に鳴らすときの状態は同じ。
                    chain.clear();
                    score.clear();
                    strip.clear();
                }
            }
            let last = plan.tracks().len();
            let drive = self.scores.get_mut(last);
            let drive = drive.filter(|_| !plan.master_lanes().is_empty());
            let drive = drive.map(|score| {
                // マスターは、曲から離れない。鳴っているものがなくても、時計は進める。
                score.record(None, block.start(), len);
                score.record_song(Some((0, timeline.ok_or(held))), block.start(), len);
                Drive {
                    score,
                    lanes: plan.master_lanes(),
                    clock: &self.clock,
                    mods: TrackMods::NONE,
                    stamp: plan.stamp().to_raw(),
                }
            });
            let mix = Mix {
                drive,
                plan: &strip::Master::plan(plan.master_db()),
                rate: self.rate,
                paces: &self.paces,
            };
            self.master.process(&mix, plan.mixed_after(), chunk);
            // マスターのチェーンは、トラックのものの次 ([`plan`])。鍵の置き場は、このブロックのものなので、ここで通す。
            let last = self.chains.get_mut(last);
            if let (Some(chain), Some(wet)) = (last, self.wet.get_mut(..len)) {
                let around = Around {
                    tables: &self.tables,
                    cues: &self.cues,
                    at: 0,
                    drive,
                    sides: None,
                };
                chain.master(around, self.tail, mixed, chunk.as_chunks_mut::<2>().0, wet);
            }
            self.taps.pass(len);
            start = block.end();
            offset += len;
            lead = Beats::ZERO;
        }
        for pool in pools.iter_mut().chain(played.iter_mut()) {
            self.work.voice_visits += pool.take_work();
        }
        // 曲が止まっているあいだは、どのトラックも鳴らしていない (上と同じ)。
        let playing = timeline.is_some() && lanes.iter().any(|lane| lane.entry() != Entry::Silent);
        let mut sounding = pools.iter().chain(played.iter());
        let listening = gates.iter().any(|gate| !gate.is_shut());
        if !playing
            && !listening
            && sounding.all(Pool::is_idle)
            && !self.chains.iter().any(Chain::is_active)
        {
            // すべて鳴り終わった。次に鳴らすのは新しい計画なので、その値から始める (ストリップと同じ)。
            self.master.clear();
        }
        let frames = u64::try_from(out.len() / 2).unwrap_or(u64::MAX);
        self.window
            .add(&self.meter_clock, 0, out.as_chunks::<2>().0);
        self.meter_clock.advance(frames);
        if let Some(tally) = &mut self.tally {
            let start = Start {
                document: plan.generation(),
                starts: plan.transport().starts,
            };
            tally.add(start, out);
        }

        // メトロノームは、マスターを通ったあとの出力に、測ったあとで足す: マスターの音量にも、ミュートやソロにもよらず、
        // マスターのデバイスにも入らず (クリックでコンプレッサーが動かない)、メーターにも数えない (曲の音ではない)。だから、鳴らして
        // いるあいだの出力は、マスターのリミッターの天井を、クリックのぶんだけ超えることがある。鳴らす拍も、鳴っている音もなければ、出力に触らない。
        let transport = plan.transport();
        let beat = Beat {
            clock: self.transport.click_clock(transport),
            signature: transport.signature,
            gain: transport.click_gain,
            start: self.frame,
        };
        self.metronome.render(&beat, self.rate, out);

        self.frame = self.frame.saturating_add(frames);
    }

    /// これから書くマスターの大きさを、鳴らしながら測る ([`loudness::heard`])。確保するので、鳴らし始める前に呼ぶ。
    #[must_use]
    pub fn with_loudness(mut self) -> Self {
        self.tally = Some(Box::new(Tally::new(self.rate.hz())));
        self
    }

    /// 最後の `render` のあいだにそろった、100 ms ごとの大きさ (古い順)。頼んでいなければ、いつも空。
    #[must_use]
    pub fn loudness_hops(&self) -> &[Hop] {
        self.tally.as_deref().map_or(&[], Tally::hops)
    }

    /// いまのメーターの値を `board` に書く。待たず、確保しない。書くのは 1 つのエンジンだけ ([`meters`])。
    pub fn publish_meters(&self, board: &Board) {
        // まだ計画を 1 つも当てていなければ、測ったものもない (読み手には「まだ書かれていない」のまま)。
        let Some(generation) = self.generation else {
            return;
        };
        let tracks = self.slots.owners.iter().zip(&self.slots.windows);
        let tracks = tracks.filter_map(|(owner, window)| owner.map(|track| (track, window)));
        let reductions = self.chains.iter().flat_map(Chain::reductions);
        board.write(
            generation,
            &self.meter_clock,
            tracks,
            &self.window,
            reductions,
        );
    }

    /// `project` を `runtime` が鳴らしているもので鳴らす計画を作って、[`render`](Self::render) する。
    ///
    /// 計画を作るので確保する。テストやオフラインの書き出しのように、1 ブロックだけ書きたいときのためのもの。
    /// 音声スレッドでは、前もって作った計画を `render` に渡す。
    pub fn render_project(
        &mut self,
        generation: Generation,
        project: &Project,
        runtime: &Runtime,
        out: &mut [f32],
    ) {
        let plan = RenderPlan::new(generation, project, runtime, self.rate.hz());
        self.render(&plan, out);
    }
}

/// 弾いた音を、アームしたトラックで鳴らす。
struct Band<'a> {
    plan: &'a RenderPlan,
    slots: &'a mut Slots,
    /// 計画の並び順。
    chains: &'a mut [Chain],
    flows: &'a mut [Flow],
    tuning: &'a Tuning,
    /// 次に書くフレームと、弾いた音の時計での、その頭の時刻。
    frame: SampleFrame,
    now: i64,
}

impl Player for Band<'_> {
    fn strike(&mut self, struck: Strike, bend: f64) {
        self.slots.fingers.press(struck, bend, self.now);
        let tracks = self.plan.tracks().iter().zip(self.chains.iter_mut());
        for ((track, chain), route) in tracks.zip(&self.slots.route) {
            let (Some(played), Some(hand), Some(strip)) = (
                self.slots.played.get_mut(*route),
                self.slots.hands.get_mut(*route),
                self.slots.strips.get_mut(*route),
            ) else {
                continue;
            };
            if track.armed {
                // ノートのデバイスがあれば、そのフレームを書く直前に入る ([`Flow::admit`])。
                let plain = track.notes.is_empty();
                hand.press(struck.index, !plain);
                if plain {
                    played.strike(struck, bend, (&track.source, self.tuning), 0);
                }
                chain.wake(0);
                strip.settle(&track.strip, self.plan.sample_rate());
            }
        }
    }

    fn release(&mut self, index: usize, tag: u64) {
        let tracks = self.plan.tracks().iter().zip(self.flows.iter_mut());
        for ((track, flow), route) in tracks.zip(&self.slots.route) {
            // まだ流れに入っていない鍵は、なかったことになる。
            let hand = self.slots.hands.get_mut(*route);
            if hand.is_some_and(|hand| hand.release(index)) {
                flow.key_off(&track.notes, (index, tag), self.frame);
            }
        }
        for pool in &mut self.slots.played {
            pool.note_off(index, tag, self.tuning);
        }
    }

    fn stop(&mut self, whose: Group) {
        for flow in self.flows.iter_mut() {
            flow.drop_keys(whose, self.frame);
        }
        for pool in &mut self.slots.played {
            pool.drop_step(whose, self.tuning);
            pool.stop(whose, self.tuning);
        }
    }

    fn bend(&mut self, channel: u8, bend: f64) {
        let whose = Group::channel(channel);
        for flow in self.flows.iter_mut() {
            flow.bend(whose, bend);
        }
        self.slots.fingers.bend(whose, bend);
        for pool in &mut self.slots.played {
            pool.bend(whose, bend, self.tuning);
        }
    }
}

/// 鳴らせないあいだ。
struct Mute;

impl Player for Mute {
    fn strike(&mut self, _: Strike, _: f64) {}
    fn release(&mut self, _: usize, _: u64) {}
    fn stop(&mut self, _: Group) {}
    fn bend(&mut self, _: u8, _: f64) {}
}

/// 曲の上の tick `since` から `now` までの拍から、`counted` 拍 (数え終えたフレームのぶん) を引いた残り。1 フレームに満たない。
///
/// 位置は tick の単位でしか分からないので、1 tick に満たない残りは、位置ではなく丸めの誤差: 0 にする。残すと、拍がフレームの頭
/// ちょうどのときに、頭から鳴らし続けた音と、丸めの向きが変わる。
fn remainder(since: i64, now: Beats, counted: f64) -> f64 {
    let ticks = now.ticks().cast_signed().saturating_sub(since);
    let beats = Beats::from_ticks(ticks.unsigned_abs()).to_f64();
    let rest = if ticks < 0 { -beats } else { beats } - counted;
    if rest.abs() <= Beats::from_ticks(1).to_f64() {
        0.0
    } else {
        rest
    }
}

/// トラック 1 つの、エフェクトに入る前の音を、ブロック 1 つぶん作る。イベントを受け取るたびに、
/// そのフレームの手前までを書いてから、発音に当てる。
///
/// アルペジエーターのあるトラックでは、その出来事 ([`Flow::tick`]) も起きるフレームで当てる。同じフレームなら、クリップの出来事のあと。
struct Stage<'a> {
    outlet: Outlet<'a>,
    /// `block` のぶんの音 (同じ長さ。0 で埋めてある)。
    dry: &'a mut [f64],
    /// 同じ長さの、ステレオの音源の音 (0 で埋めてある)。`sampled` は、そこに足したか。
    broad: &'a mut [Frame],
    /// 音源の、動いている値。
    moves: Option<Moves<'a>>,
    sides: &'a mut Sides,
    sampled: bool,
    block: FrameRange,
    /// `dry` の、ここまで書いた。
    done: usize,
    /// `dry` の、ここまで発音が鳴っていた (これより後は、足していない)。
    lived: usize,
    clip: Option<&'a ClipPlan>,
    /// クリップの時計と、その頭。
    clock: Option<(&'a Timeline, ClipOrigin)>,
    /// 音源の前の、ノートの加工。
    notes: &'a NoteChain,
    flow: &'a mut Flow,
    /// 押さえている鍵。
    hands: (&'a Fingers, &'a mut Hand),
    /// 流れの時計 ([`stream`])。
    live: Option<&'a Timeline>,
    /// このフレームの手前まで、アルペジエーターの出来事を済ませた。
    turned: SampleFrame,
    /// 弾いた音とクリップの音が、互いを止めることがあるか (チョーク)。
    together: bool,
    burst: usize,
    events: u64,
}

impl<'a> Stage<'a> {
    /// `frame` の手前までの出来事を当てて、そこまでを書く。
    fn advance(&mut self, frame: SampleFrame) {
        if self.turned < frame && (self.flow.is_waiting() || self.hands.1.is_entering()) {
            // `turned` で鳴り始めるものは、すべて受け取った。
            let now = (self.live, self.turned, false);
            let hands = (self.hands.0, &mut *self.hands.1);
            self.flow.admit(self.notes, hands, now, &mut self.outlet);
        }
        while let Some((clock, due)) = self.due(frame) {
            self.write(due);
            let at = Moment::of(clock, due);
            self.events += self.flow.tick(self.notes, at, &mut self.outlet);
            self.turned = due.saturating_add(1);
        }
        self.turned = self.turned.max(frame);
        self.write(frame);
    }

    /// 次にアルペジエーターの出来事が起きるフレームが、`frame` の手前にあれば、それ。
    fn due(&self, frame: SampleFrame) -> Option<(&'a Timeline, SampleFrame)> {
        if !self.flow.is_stepped() || self.turned >= frame {
            return None;
        }
        let clock = self.live?;
        let now = signed(clock.beats_at(self.turned).ticks());
        let next = u64::try_from(self.flow.next(self.notes, now)?).unwrap_or(0);
        let due = clock.frame_at(Beats::from_ticks(next)).max(self.turned);
        (due < frame).then_some((clock, due))
    }

    /// 弾いた音も、クリップの音と同じ区切りで、[`write`](Self::write) が書くか。
    fn writes_keys(&self) -> bool {
        self.together || self.flow.is_stepped()
    }

    /// `frame` の手前までの音を書く。
    fn write(&mut self, frame: SampleFrame) {
        let offset = frame.frames_since(self.block.start()).unwrap_or(0);
        let to = usize::try_from(offset).map_or(self.dry.len(), |to| to.min(self.dry.len()));
        if to <= self.done {
            return;
        }
        let range = self.done..to;
        let moves = self.moves.map(|own| own.part(range.clone()));
        let parts = (self.dry.get_mut(range.clone()), self.broad.get_mut(range));
        if let (Some(mono), Some(stereo)) = parts {
            let mut bus = Bus::new(mono, stereo, (&mut *self.sides, self.done), moves);
            let Outlet {
                pool,
                played,
                tuning,
                ..
            } = &mut self.outlet;
            if self.together {
                voices::choke(pool, played, tuning);
            }
            let mut lived = pool.render(&mut bus);
            if self.together || self.flow.is_stepped() {
                // 弾いた音は、クリップの音のあとに足す。
                lived = lived.max(played.render(&mut bus));
                if self.flow.is_stepped() && !self.flow.is_idle() {
                    // 次のステップを待っているあいだも、トラックは鳴っているものとして扱う。
                    lived = to - self.done;
                }
            }
            self.sampled |= bus.sampled;
            if lived > 0 {
                self.lived = self.done + lived;
            }
        }
        self.done = to;
    }
}

impl Sink for Stage<'_> {
    fn burst(&self) -> usize {
        self.burst
    }

    fn note_offs(
        &mut self,
        frame: SampleFrame,
        base: u64,
        first: (u64, usize),
        last: (u64, usize),
    ) {
        self.advance(frame);
        let Some(clip) = self.clip else {
            return;
        };
        let pool = &mut *self.outlet.pool;
        self.events += pool.note_offs(clip, base, first, last, self.outlet.tuning);
        self.events += self.flow.notes_off(self.notes, frame, |index, on| {
            clip.note(index).is_some_and(|note| {
                let key = (note.end, index);
                let own = on == base.saturating_add(note.start);
                own && clip.is_long(note) && first <= key && key <= last
            })
        });
    }

    fn note_ons_skipped(&mut self, frame: SampleFrame, count: usize) {
        self.advance(frame);
        if self.notes.is_empty() {
            self.outlet.pool.note_ons_skipped(count);
        } else {
            // このフレームに入れる数は、あとに続くノートが使いきる。
            self.outlet.pool.refuse(count * self.notes.width());
        }
    }

    fn note_off(&mut self, frame: SampleFrame, note: usize, tick: u64) {
        self.advance(frame);
        self.events += 1;
        self.outlet.pool.note_off(note, tick, self.outlet.tuning);
        if self.flow.is_stepped() {
            self.flow.note_off(self.notes, frame, (note, tick));
        }
    }

    fn note_on(&mut self, frame: SampleFrame, note: usize, tick: u64) {
        self.advance(frame);
        self.events += 1;
        let Some(planned) = self.clip.and_then(|clip| clip.note(note)) else {
            return;
        };
        if self.notes.is_empty() {
            let Outlet {
                pool,
                source,
                tuning,
                ..
            } = &mut self.outlet;
            // 拍は、フレームの頭ちょうどとは限らない。
            let spare = self.clock.map_or(0.0, |(timeline, origin)| {
                let since = origin.after(Beats::from_ticks(tick));
                remainder(since, timeline.beats_at(frame), 0.0)
            });
            pool.note_on(note, planned, (tick, spare), source, tuning);
            return;
        }
        let own = Entrant {
            origin: Origin::Clip {
                id: planned.id,
                index: note,
                on: tick,
            },
            planned: *planned,
            bend: 1.0,
            on: stream::NEXT,
            age: None,
        };
        self.flow.wait(self.notes, own, &mut self.outlet);
    }
}

/// トラック 1 つに、ほかのトラックから入ってくる音 (ブロック 1 つぶん)。
struct Inlet {
    /// 入ってきた音の和 (`CHUNK_FRAMES` ぶん。使っていないところは 0)。
    sum: Vec<Frame>,
    /// ここまで入ってきた (無音でも、出どころが鳴っているあいだは入ってきている)。0 なら、何も入ってこない。
    fed: usize,
    /// このブロックのあとも続くか。
    steady: bool,
    /// `sum` に足したか。
    heard: bool,
    /// 入ってくる音が、このブロックの頭で、何フレーム前から鳴っているか (いちばん古いもの)。
    since: u32,
}

impl Inlet {
    fn new() -> Self {
        Self {
            sum: vec![[0.0; 2]; CHUNK_FRAMES],
            fed: 0,
            steady: false,
            heard: false,
            since: 0,
        }
    }

    /// 出どころ 1 つが、`frames` フレームめまで鳴っている。`steady` なら、このあとも続く。
    /// 道が閉じていても、出どころが無音でも言う: いつ余韻だけになるかが、ブロックの切り方によらない。
    fn expect(&mut self, frames: usize, steady: bool, since: u32) {
        self.fed = self.fed.max(frames);
        if frames > 0 {
            self.since = self.since.max(since);
        }
        self.steady |= steady;
    }

    fn add(&mut self, frames: &[Frame]) {
        self.heard = true;
        for (sum, frame) in self.sum.iter_mut().zip(frames) {
            sum[0] += frame[0];
            sum[1] += frame[1];
        }
    }

    /// 入ってきた音を `out` に写し、空に戻す。返すのは、[`Engine::render_span`] の `(fed, steady, heard)`。
    fn drain(&mut self, out: &mut [Frame]) -> (usize, bool, bool) {
        let taken = (self.fed, self.steady, self.heard);
        if let Some(sum) = self.sum.get_mut(..out.len()) {
            out.copy_from_slice(sum);
            if self.heard {
                sum.fill([0.0; 2]);
            }
        }
        (self.fed, self.steady, self.heard, self.since) = (0, false, false, 0);
        taken
    }
}

/// 道 `to` の先に、`fed` フレームめまで (`steady` なら、そのあとも) 音が来ると伝える。`since` は、その音が何フレーム前から鳴っているか。
/// `mixed` は、マスターのぶん。
fn expect(
    inlets: &mut [Inlet],
    mixed: &mut (usize, bool),
    to: &route::EdgePlan,
    ((fed, steady), since): ((usize, bool), u32),
) {
    match to.feeds() {
        Some(Host::Track(at)) => {
            if let Some(next) = inlets.get_mut(at) {
                next.expect(fed, steady, since);
            }
        }
        Some(Host::Master) => *mixed = (mixed.0.max(fed), mixed.1 | steady),
        None => {}
    }
}

/// トラックの音 `wet` を、`chunk` に足す。
fn mix(wet: &[Frame], chunk: &mut [f32]) {
    for (frame, [left, right]) in chunk.as_chunks_mut::<2>().0.iter_mut().zip(wet) {
        frame[0] += to_sample(*left);
        frame[1] += to_sample(*right);
    }
}

/// 出力形式の 32-bit float にする。大きさは止めない (0 dBFS を超えてもそのまま)。
/// 32-bit float の非正規化数 (約 1.2e-38 より小さい、-758 dB) になる値は、0 にする: 余韻が消えたあとの出力は、ちょうど 0。
/// [`LOUDEST`] を超える値は、そこに寄せる: 上限いっぱいの EQ を何段も重ねると 32-bit float に入らない大きさになり、
/// 無限大どうしの和は数でなくなる。-0.0 と、数でないもの (NaN) は、そのまま。
#[expect(
    clippy::cast_possible_truncation,
    reason = "出力は f32 と決まっている。ここで桁を落とすのがこの関数の役目"
)]
fn to_sample(x: f64) -> f32 {
    let sample = x.clamp(-LOUDEST, LOUDEST) as f32;
    if sample.is_subnormal() {
        return 0.0;
    }
    sample
}

/// 書き出した音の要約。AI が音を「数値で」確認するために使う。
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Stats {
    pub frames: usize,
    pub seconds: f64,
    /// ピーク (dBFS)。0 を超えていれば割れている。無音は null。
    pub peak_db: Option<f64>,
    /// RMS (dBFS)。無音は null。
    pub rms_db: Option<f64>,
    /// 0 dBFS を超えたサンプル数。
    pub samples_over_0db: usize,
}

#[must_use]
pub fn analyze(samples: &[f32], sample_rate: u32) -> Stats {
    let mut levels = Levels::default();
    levels.add(samples);
    levels.stats(sample_rate)
}

/// 少しずつ渡された音の音量 ([`analyze`] と同じもの)。
#[derive(Debug, Clone, Default)]
pub struct Levels {
    peak: f64,
    sum_sq: f64,
    over: usize,
    count: usize,
}

impl Levels {
    /// ステレオ interleaved の続き。
    pub fn add(&mut self, samples: &[f32]) {
        self.count += samples.len();
        for s in samples {
            let a = f64::from(s.abs());
            self.peak = self.peak.max(a);
            self.sum_sq += a * a;
            self.over += usize::from(a > 1.);
        }
    }
    #[must_use]
    pub fn stats(self, sample_rate: u32) -> Stats {
        let Self {
            peak,
            sum_sq,
            over,
            count,
        } = self;
        let to_db = |v: f64| (v > 0.0).then(|| 20.0 * v.log10());
        let rms = if count == 0 {
            0.0
        } else {
            (sum_sq / count as f64).sqrt()
        };
        let frames = count / 2;
        Stats {
            frames,
            seconds: frames as f64 / f64::from(sample_rate),
            peak_db: to_db(peak),
            rms_db: to_db(rms),
            samples_over_0db: over,
        }
    }
}

#[cfg(test)]
mod tests {
    use aoto_core::{Command, DeviceKind, Filter, Instrument, MixParam, ParamId, Session};
    use proptest::prelude::*;

    use super::{Board, Engine, Generation, RenderPlan};

    const SR: u32 = 48_000;

    /// 出力の値の端。正規化数は、いちばん小さいものもそのまま。非正規化数は、どちらの符号でも +0.0。-0.0 と NaN は、そのまま。
    #[test]
    fn only_subnormals_and_values_above_the_limit_change_on_the_way_out() {
        let out = |x: f32| super::to_sample(f64::from(x)).to_bits();
        let least = f32::MIN_POSITIVE;
        for x in [0.0, -0.0, least, -least, 1.0, -3.5, 1e35, f32::NAN] {
            assert_eq!(out(x), x.to_bits(), "{x:e}");
        }
        for x in [f32::from_bits(1), least.next_down(), -least.next_down()] {
            assert_eq!(out(x), 0, "{x:e}");
        }
        for x in [1.1e36, f32::MAX, f32::INFINITY] {
            assert_eq!((out(x), out(-x)), (1e36f32.to_bits(), (-1e36f32).to_bits()));
        }
    }

    /// 1 トラックに 1 クリップを置いて鳴らす。`notes` は (位置, 長さ)。
    fn session(instrument: Instrument, length: f64, notes: &[(f64, f64)]) -> Session {
        let mut commands = vec![
            Command::TrackAdd {
                name: "Voice".to_owned(),
            },
            Command::SceneAdd {
                name: "A".to_owned(),
            },
            Command::ClipSet {
                track: 1.into(),
                scene: 1.into(),
                name: "Clip".to_owned(),
            },
            Command::ClipSetLength {
                track: 1.into(),
                scene: 1.into(),
                beats: length,
            },
            Command::tune(1, ParamId::Instrument, instrument),
        ];
        for (index, (start, length)) in notes.iter().enumerate() {
            commands.push(Command::NoteAdd {
                track: 1.into(),
                scene: 1.into(),
                pitch: 30 + u8::try_from(index % 60).expect("pitch"),
                start: *start,
                length: *length,
                velocity: 100,
            });
        }
        commands.push(Command::ClipLaunch {
            track: 1.into(),
            scene: 1.into(),
        });
        let mut session = Session::default();
        for command in &commands {
            session.dispatch(command).expect("setup");
        }
        session
    }

    /// 途切れ途切れに鳴るトラック 2 を足し、それを鍵にするコンプレッサーと、リミッターを、トラック 1 のうしろに挿す。
    fn ducked(session: &mut Session) {
        let insert = |position, kind| Command::DeviceInsert {
            track: 1.into(),
            position,
            kind,
            chain: None,
        };
        let track = 2.into();
        let commands = [
            Command::TrackAdd {
                name: "Key".to_owned(),
            },
            Command::ClipSet {
                track,
                scene: 1.into(),
                name: "Key".to_owned(),
            },
            Command::NoteAdd {
                track,
                scene: 1.into(),
                pitch: 40,
                start: 0.3,
                length: 0.05,
                velocity: 100,
            },
            insert(6, DeviceKind::Compressor),
            insert(7, DeviceKind::Limiter),
            Command::DeviceSetKey {
                track: 1.into(),
                device: 6.into(),
                source: Some(track),
            },
            set(6, ParamId::CompReleaseMs, 5.0),
            set(7, ParamId::LimReleaseMs, 5.0),
            Command::ClipLaunch {
                track,
                scene: 1.into(),
            },
        ];
        for command in &commands {
            session.dispatch(command).expect("setup");
        }
    }

    fn set(device: usize, param: ParamId, value: f32) -> Command {
        Command::DeviceSetParam {
            track: 1.into(),
            device: device.into(),
            param,
            value: value.into(),
        }
    }

    /// 音と、トラックのチェーン・ストリップ・マスターを動かすもの。
    fn edit() -> impl Strategy<Value = Command> {
        prop_oneof![
            2 => prop::sample::select(&[0.0f32, 300.0, 7_001.0, 44_100.0][..])
                .prop_map(|hz| Command::tune(1, ParamId::CrushRateHz, hz)),
            2 => (200.0f32..9_000.0).prop_map(|hz| Command::tune(1, ParamId::CutoffHz, hz)),
            1 => (0.0f32..1.0).prop_map(|q| Command::tune(1, ParamId::Resonance, q)),
            1 => prop::sample::select(&[Filter::Off, Filter::Lowpass, Filter::Highpass][..])
                .prop_map(|filter| Command::tune(1, ParamId::Filter, filter)),
            1 => (0.0f32..24.0).prop_map(|db| Command::tune(1, ParamId::DriveDb, db)),
            1 => prop::sample::select(&[0u8, 4, 12][..])
                .prop_map(|bits| Command::tune(1, ParamId::CrushBits, bits)),
            2 => (-1.0f32..1.0).prop_map(|value| Command::TrackSetMix {
                track: 1.into(),
                param: MixParam::Pan,
                value,
            }),
            1 => any::<bool>().prop_map(|muted| Command::TrackSetMute { track: 1.into(), muted }),
            1 => (-20.0f32..6.0).prop_map(|volume_db| Command::MasterSetVolume { volume_db }),
            1 => Just(Command::TrackStop { track: 1.into() }),
            2 => Just(Command::ClipLaunch { track: 1.into(), scene: 1.into() }),
            1 => (-60.0f32..0.0).prop_map(|db| set(6, ParamId::CompThresholdDb, db)),
            1 => (0.0f32..30.0).prop_map(|db| set(7, ParamId::LimInputDb, db)),
            1 => Just(Command::TrackStopNow { track: 2.into() }),
            // 音のないあいだも、エンベロープは値を動かし続ける。
            2 => prop::sample::select(&[
                ("device_param/4/cutoff_hz", "0:200 1:9000"),
                ("track_mix/pan", "0:-1 1:1 1.2:-1:hold"),
            ][..])
            .prop_map(|(target, points)| Command::EnvelopeSet {
                track: 1.into(),
                scene: 1.into(),
                target: target.parse().expect("target"),
                points: points
                    .split(' ')
                    .map(|own| own.parse().expect("point"))
                    .collect(),
            }),
        ]
    }

    proptest! {
        #![proptest_config(aoto_cases::usual(128))]

        /// 無音の区間を省いても、省かなかったときと、音もメーターも 1 ビットも変わらない。
        /// クラッシャーの位相、フィルターの余韻、値の動かしかけ、途中で鳴り始めるノートを通る。
        #[test]
        fn resting_through_silence_changes_neither_the_sound_nor_the_meters(
            steps in prop::collection::vec((edit(), 1usize..9_000), 1..16),
            instrument in prop::sample::select(&[Instrument::Saw, Instrument::Kick, Instrument::Hat, Instrument::Fm, Instrument::Wavetable, Instrument::Analog][..]),
            keyed in any::<bool>(),
        ) {
            let mut session = session(instrument, 2.0, &[(0.05, 0.02), (0.9, 0.1), (0.903, 0.1)]);
            if keyed {
                ducked(&mut session);
            }
            let mut resting = Engine::new(SR);
            let mut full = Engine::new(SR);
            full.rests = false;
            for (command, frames) in steps {
                let _ = session.dispatch(&command);
                let plan = RenderPlan::new(Generation::FIRST, session.project(), session.runtime(), SR);
                let mut heard = [vec![0.0f32; frames * 2], vec![0.0f32; frames * 2]];
                let mut read = Vec::new();
                let plans = [plan.clone(), plan];
                let engines = [&mut resting, &mut full].into_iter().zip(&plans);
                for ((engine, plan), out) in engines.zip(&mut heard) {
                    // 省く区間は、ブロックで決まる: 細かく切って、鳴る区間のすぐ隣まで省かせる。
                    for block in out.chunks_mut(200) {
                        engine.render(plan, block);
                    }
                    let board = Board::default();
                    engine.publish_meters(&board);
                    read.push(board.read().expect("a reading"));
                }
                prop_assert!(resting.work().mixed_frames <= full.work().mixed_frames);
                let bits = |out: &[f32]| out.iter().map(|x| x.to_bits()).collect::<Vec<u32>>();
                prop_assert!(bits(&heard[0]) == bits(&heard[1]), "{:?} のあと", command);
                prop_assert_eq!(&read[0], &read[1]);
            }
        }
    }

    proptest! {
        #![proptest_config(aoto_cases::usual(256))]

        /// 同じフレームに来たイベントをまとめて受け取っても (消音は押さえている発音のぶんだけ、発音は置き場を 1 周する
        /// ぶんを飛ばす)、1 つずつ受け取ったときと、音は 1 ビットも変わらず、数えたものも、押さえている発音も同じ。
        /// 同じ拍に何十・何百と重なるノート、短いループ (折り返しで、消音と発音が同じフレームに来る)、
        /// 余韻や消えていく発音が残っているところへの発音、断られる発音を含む。
        #[test]
        fn taking_same_frame_events_in_bulk_changes_nothing(
            groups in prop::collection::vec(
                (
                    // 位置 (ループの中の割合)、長さ (拍)、重ねる数。
                    prop::sample::select(&[0.0, 0.0, 0.25, 0.251, 0.252, 0.5, 0.9][..]),
                    prop::sample::select(&[0.000_5, 0.002, 0.01, 0.05, 8.0][..]),
                    prop::sample::select(&[1usize, 3, 31, 32, 33, 63, 64, 65, 97, 200, 500][..]),
                ),
                1..6,
            ),
            length in prop::sample::select(&[0.002, 0.01, 0.04, 0.25][..]),
            instrument in prop::sample::select(&[Instrument::Saw, Instrument::Kick, Instrument::Hat, Instrument::Fm, Instrument::Wavetable, Instrument::Analog][..]),
            blocks in prop::collection::vec(1usize..700, 1..8),
        ) {
            let notes: Vec<(f64, f64)> = groups
                .iter()
                .flat_map(|(at, long, count)| std::iter::repeat_n((at * length, *long), *count))
                .take(aoto_core::MAX_NOTES_PER_CLIP)
                .collect();
            let session = session(instrument, length, &notes);
            let plan = RenderPlan::new(Generation::FIRST, session.project(), session.runtime(), SR);
            let same = plan.clone();
            let mut bulk = Engine::new(SR);
            let mut single = Engine::new(SR);
            single.burst = usize::MAX;
            let mut most = 0;
            for frames in blocks {
                let mut heard = [vec![0.0f32; frames * 2], vec![0.0f32; frames * 2]];
                bulk.render(&plan, &mut heard[0]);
                single.render(&same, &mut heard[1]);
                let bits = |out: &[f32]| out.iter().map(|x| x.to_bits()).collect::<Vec<u32>>();
                prop_assert_eq!(bits(&heard[0]), bits(&heard[1]));
                prop_assert_eq!(bulk.census(), single.census());
                prop_assert_eq!(bulk.held().collect::<Vec<_>>(), single.held().collect::<Vec<_>>());
                prop_assert!(bulk.work().events <= single.work().events);
                most = most.max(single.work().events);
            }
            // まとめる数に届く例を、実際に通っている (届かない例も混ざる)。
            prop_assume!(most > 0);
        }
    }
}
