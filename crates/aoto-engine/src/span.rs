//! トランスポートに何も起きない範囲 1 つを書く ([`Engine::render_span`])。

use aoto_core::{
    BeatPosition, Beats, ClipOrigin, FrameRange, Host, Monitor, SampleFrame, SampleRate,
};

use crate::broken::Broken;
use crate::chain::{Around, Chain, Frame, Sides, Tables, TailBound};
use crate::envelope::{Drive, Score};
use crate::launch::{Entry, Lane};
use crate::lfo::SongClock;
use crate::loudness::heard::Start;
use crate::meters::{self, Window};
use crate::metronome::Beat;
use crate::monitor::Gate;
use crate::notes::NoteChain;
use crate::plan::{ClipPlan, RenderPlan, TrackPlan};
use crate::route::{self, Cue, Port};
use crate::scheduler::{Offs, Sink};
use crate::stems::Taps;
use crate::stream::{self, signed, Entrant, Fingers, Flow, Hand, Moment, Origin, Outlet};
use crate::strip::{self, Mix, Paces, Strip};
use crate::timeline::Timeline;
use crate::voices::{self, Bus, Moves, Moving, Pool, Trails, Tuning};
use crate::{mix, remainder, Engine, Slots, Work, CHUNK_FRAMES};

/// 入力の音の門を開け閉めする長さ (1 秒の、これ分の 1)。
const GATE_PER_SECOND: u32 = 200;

impl Engine {
    /// トランスポートに何も起きない範囲 `out` を書く (位置は、その長さだけ進む)。`lead` は、範囲の最初のフレームでループを
    /// 折り返したときの、クリップの時計で足りない長さ ([`ClipPlan::schedule_from`])。
    #[inline]
    pub(super) fn render_span(
        &mut self,
        plan: &RenderPlan,
        lead: Beats,
        heard: &[Frame],
        out: &mut [f32],
    ) {
        let (mut start, mut offset, mut lead) = (self.frame, 0, lead);
        for chunk in out.chunks_mut(CHUNK_FRAMES * 2) {
            let len = chunk.len() / 2;
            let span = Span {
                block: FrameRange::block(start, len),
                len,
                offset,
                lead,
            };
            let mixed = self.render_tracks(plan, &span, heard.get(offset..offset + len), chunk);
            self.render_master(plan, &span, mixed, chunk);
            self.taps.pass(len);
            start = span.block.end();
            offset += len;
            lead = Beats::ZERO;
        }
        self.finish_span(plan, out);
    }

    /// すべてのトラックを、音の来るものから順に。返すのは、マスターに、どこまで音が入ってくるか ([`Inlet::expect`])。
    fn render_tracks(
        &mut self,
        plan: &RenderPlan,
        span: &Span,
        heard: Option<&[Frame]>,
        chunk: &mut [f32],
    ) -> (usize, bool) {
        let timeline = self.transport.timeline();
        let held = self.transport.position_at(span.block.start());
        let held = held.map_or(Beats::ZERO, BeatPosition::beats);
        let stops = self.transport.applied().stops;
        self.clock
            .record(timeline, (held, stops), span.block.start(), span.len);
        self.cues.iter_mut().for_each(Cue::clear);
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
        let mut desk = Desk {
            song: Song {
                timeline,
                live: timeline.or(self.free.as_ref()),
                held,
                stamp: plan.stamp().to_raw(),
            },
            clock: &self.clock,
            tables: &self.tables,
            broken: &self.broken,
            paces: &self.paces,
            tuning: &self.tuning,
            meter_clock: &self.meter_clock,
            fingers,
            tail: self.tail,
            rate: self.rate,
            burst: self.burst,
            rests: self.rests,
            cues: &mut self.cues,
            inlets: &mut self.inlets,
            branch: &mut self.branch,
            taps: &mut self.taps,
            dry: &mut self.dry,
            broad: &mut self.broad,
            trails: &mut self.trails,
            sides: &mut self.sides,
            wet: &mut self.wet,
            work: &mut self.work,
            mixed: (0, false),
        };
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
            let seat = Seat {
                position,
                track,
                lane,
                strip,
                window,
                pool,
                played,
                moving,
                hand,
                gate,
                chain,
                flow,
                score,
            };
            seat.render(&mut desk, span, heard, chunk);
        }
        desk.mixed
    }

    /// トラックの和 `chunk` を、マスターの音量とチェーンに通す。
    fn render_master(
        &mut self,
        plan: &RenderPlan,
        span: &Span,
        mixed: (usize, bool),
        chunk: &mut [f32],
    ) {
        let (block, len) = (span.block, span.len);
        let timeline = self.transport.timeline();
        let held = self.transport.position_at(block.start());
        let held = held.map_or(Beats::ZERO, BeatPosition::beats);
        let last = plan.tracks().len();
        let drive = self.scores.get_mut(last);
        let drive = drive.filter(|_| plan.master_moves());
        let drive = drive.map(|score| {
            // マスターは、曲から離れない。鳴っているものがなくても、時計は進める。
            score.record(None, block.start(), len);
            score.record_song(Some((0, timeline.ok_or(held))), block.start(), len);
            Drive {
                score,
                lanes: plan.master_lanes(),
                clock: &self.clock,
                mods: plan.master_mods(),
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
                broken: &self.broken,
                cues: &self.cues,
                at: 0,
                drive,
                sides: None,
            };
            chain.master(around, self.tail, mixed, chunk.as_chunks_mut::<2>().0, wet);
        }
    }

    /// 範囲の全体を書き終えた: 数え、測り、メトロノームを足して、時計を進める。
    fn finish_span(&mut self, plan: &RenderPlan, out: &mut [f32]) {
        let timeline = self.transport.timeline();
        let Slots {
            pools,
            played,
            lanes,
            gates,
            ..
        } = &mut self.slots;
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
        self.broken.cleanse_output(out.as_chunks_mut::<2>().0);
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
}

/// 範囲を [`CHUNK_FRAMES`] までに切った、1 つ。
struct Span {
    block: FrameRange,
    len: usize,
    /// 範囲の頭から、何フレームめか。
    offset: usize,
    /// クリップの時計で足りない長さ ([`ClipPlan::schedule_from`])。
    lead: Beats,
}

/// 曲の、いまのところ。
#[derive(Clone, Copy)]
struct Song<'a> {
    /// 動いている曲の時計。
    timeline: Option<&'a Timeline>,
    /// 流れの時計 ([`stream`])。曲が止まっていても動く。
    live: Option<&'a Timeline>,
    /// 止まっている曲の位置。
    held: Beats,
    /// 計画の印。
    stamp: u64,
}

/// どのトラックも、順に使うもの。
struct Desk<'a> {
    song: Song<'a>,
    clock: &'a SongClock,
    tables: &'a Tables,
    broken: &'a Broken,
    paces: &'a Paces,
    tuning: &'a Tuning,
    meter_clock: &'a meters::Clock,
    fingers: &'a Fingers,
    tail: TailBound,
    rate: SampleRate,
    burst: usize,
    rests: bool,
    cues: &'a mut [Cue],
    inlets: &'a mut [Inlet],
    branch: &'a mut [Frame],
    taps: &'a mut Taps,
    dry: &'a mut [f64],
    broad: &'a mut [Frame],
    trails: &'a mut Trails,
    sides: &'a mut Sides,
    wet: &'a mut [Frame],
    work: &'a mut Work,
    /// マスターに、どこまで音が入ってくるか ([`Inlet::expect`])。
    mixed: (usize, bool),
}

/// トラック 1 つの、計画と、持ち越す状態。
struct Seat<'a> {
    /// 計画の並び順。
    position: usize,
    track: &'a TrackPlan,
    lane: &'a Lane,
    strip: &'a mut Strip,
    window: &'a mut Window,
    pool: &'a mut Pool,
    played: &'a mut Pool,
    moving: &'a mut Moving,
    hand: &'a mut Hand,
    gate: &'a mut Gate,
    chain: &'a mut Chain,
    flow: &'a mut Flow,
    score: &'a mut Score,
}

impl Seat<'_> {
    /// このトラックの 1 区切りを作り、行き先 (マスターなら `chunk`) に足す。
    fn render(self, desk: &mut Desk<'_>, span: &Span, heard: Option<&[Frame]>, chunk: &mut [f32]) {
        let Self {
            position,
            track,
            lane,
            strip,
            window,
            pool,
            played,
            moving,
            hand,
            gate,
            chain,
            flow,
            score,
        } = self;
        let inlet = desk.inlets.get_mut(position);
        let inlet = inlet.filter(|inlet| inlet.fed > 0);
        if track.off && chain.route.is_shut() {
            // オフで、出口が閉じきっている。弾いた音で起きていても、何も出ないので捨てる。押さえている鍵は残す: 書き取りが見ている。
            if let Some(inlet) = inlet {
                inlet.forget();
            }
            hand.skip_entering();
            *gate = Gate::SHUT;
            let voices = (pool, played, moving, flow);
            drop_sound(voices, (chain, score, strip));
            return;
        }
        let len = span.len;
        let ramp = desk.rate.hz() / GATE_PER_SECOND;
        // 曲が止まっているあいだは、どのトラックも、クリップを鳴らしていない (余韻だけが鳴る)。
        let sounding = desk.song.timeline.and(lane.sounding(track));
        let clip = sounding.map(|(clip, _)| clip);
        let voiceless = inlet.is_some();
        let idle = clip.is_none() && pool.is_idle() && played.is_idle();
        let idle = idle && flow.is_idle() && !hand.is_entering();
        // 入力の音。届いていなければ (聞くのをやめたあとは、もう下がりきっている)、門はすぐ閉じる。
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
            return;
        }
        let drive = drive_of(
            (track, lane),
            sounding,
            score,
            (desk.song, desk.clock),
            span,
        );
        // LFO がなく、読める長さのどこにも線がなければ、エンベロープのないトラックと同じ道を通す。
        let drive =
            drive.filter(|drive| !drive.mods.is_empty() || !drive.score.is_still(drive.lanes));
        // 入ってくる音: `fed` フレームめまで。`steady` なら、このあとも続く。`heard` は、無音でないかもしれないか。
        let struck = !voiceless && !idle;
        let (fed, steady, heard) = if let Some(inlet) = inlet {
            if !chain.is_active() {
                strip.settle(&track.strip, desk.rate);
                strip.begin(inlet.since);
            }
            chain.wake(inlet.since);
            let Some(wet) = desk.wet.get_mut(..len) else {
                return;
            };
            inlet.drain(wet)
        } else if idle {
            // 余韻だけ。
            let Some(wet) = desk.wet.get_mut(..len) else {
                return;
            };
            wet.fill([0.0; 2]);
            (0, false, false)
        } else {
            let voices = Voices {
                track,
                lane,
                pool: &mut *pool,
                played: &mut *played,
                moving: &mut *moving,
                hand,
                flow: &mut *flow,
            };
            let Some((mut fed, mut steady, mut lived)) =
                voices.render(desk, span, sounding, drive.as_ref())
            else {
                return;
            };
            let Some(wet) = desk.wet.get_mut(..len) else {
                return;
            };
            if let Some(heard) = listening {
                if !chain.is_active() {
                    strip.settle(&track.strip, desk.rate);
                }
                chain.wake(0);
                let passed = gate.pass(open, ramp, heard, wet);
                (fed, steady) = (fed.max(passed), steady || !gate.is_shut());
                lived = lived.max(passed);
            }
            (fed, steady, lived > 0)
        };
        let Some(wet) = desk.wet.get_mut(..len) else {
            return;
        };
        // この先に鳴り始める道があれば、そこへ入る音は、ここの音と同じだけ前から鳴っている。
        let since = strip.heard();
        let resting = chain.is_still(desk.cues) && !chain.ramping();
        let resting = resting && chain.route.is_at_rest() && drive.is_none();
        if desk.rests && steady && fed == len && !heard && resting && !strip.ramping() {
            // 発音も余韻もなく、向かう途中の値もない: 通しても、足すのは 0。時計だけを進める
            // (メーターの区切りは、書いたフレームの数で決まるので、測らなければ無音)。
            chain.rest(len);
            let behind = chain.route.main().map_or(0, |main| main.plan.late);
            strip.skip(len, behind, desk.rate);
            for edge in chain.route.edges() {
                let reach = edge.reach(len, len, true);
                expect(desk.inlets, &mut desk.mixed, &edge.plan, (reach, since));
            }
            return;
        }
        let (sounding, silent) = wet.split_at_mut(fed);
        let around = Around {
            tables: desk.tables,
            broken: desk.broken,
            cues: desk.cues,
            at: 0,
            drive,
            // 余韻だけのブロックには、発音がない。
            sides: struck.then_some(&*desk.sides),
        };
        desk.broken.cleanse(sounding);
        chain.process(around, sounding);
        let mut lived = fed;
        if !steady {
            lived += chain.ring(around.later(fed), desk.tail, silent);
        }
        // チェーンが鳴り終わったあとも、遅らせている音が出きるまでは流す。
        let (flowing, draining) = chain.route.extent(lived, len);
        let active = steady || chain.is_live() || draining;
        for edge in chain.route.edges() {
            let reach = edge.reach(flowing, len, active);
            expect(desk.inlets, &mut desk.mixed, &edge.plan, (reach, since));
        }
        let route = Way {
            position,
            offset: span.offset,
            flow: flowing,
        };
        route.send(
            (&mut *chain, &mut *strip, window),
            (track, drive),
            desk,
            chunk,
        );
        desk.work.mixed_frames += flowing as u64;
        if !active {
            // 鳴り終わったフレームで捨てる (次のブロックの先頭まで持ち越さない): 止めているあいだを
            // どこで切っても、次に鳴らすときの状態は同じ。
            chain.clear();
            score.clear();
            strip.clear();
        } else if track.off && chain.route.is_shut() {
            // このブロックで閉じきった。次のブロックまで持ち越さない: すぐに戻しても、前の音が残っているかは、切り方によらない。
            *gate = Gate::SHUT;
            let voices = (pool, played, moving, flow);
            drop_sound(voices, (chain, score, strip));
        }
    }
}

/// トラックの、鳴っているものと余韻を、その場で捨てる。何が起動しているかと、押さえている鍵は残る。
fn drop_sound(
    (pool, played, moving, flow): (&mut Pool, &mut Pool, &mut Moving, &mut Flow),
    (chain, score, strip): (&mut Chain, &mut Score, &mut Strip),
) {
    pool.clear();
    played.clear();
    moving.clear();
    flow.clear();
    chain.clear();
    score.clear();
    strip.clear();
}

/// トラック 1 つの、発音のまわり。
struct Voices<'a> {
    track: &'a TrackPlan,
    lane: &'a Lane,
    pool: &'a mut Pool,
    played: &'a mut Pool,
    moving: &'a mut Moving,
    hand: &'a mut Hand,
    flow: &'a mut Flow,
}

impl Voices<'_> {
    /// 発音の音を `desk.wet` に書く。返すのは、どこまで音が来るかと、このあとも続くかと、どこまで発音が鳴っていたか。
    fn render(
        self,
        desk: &mut Desk<'_>,
        span: &Span,
        sounding: Option<(&ClipPlan, ClipOrigin)>,
        drive: Option<&Drive<'_>>,
    ) -> Option<(usize, bool, usize)> {
        let Self {
            track,
            lane,
            pool,
            played,
            moving,
            hand,
            flow,
        } = self;
        let Song { timeline, live, .. } = desk.song;
        let (block, len, lead) = (span.block, span.len, span.lead);
        let origin = sounding.map_or(ClipOrigin::SONG_START, |(_, origin)| origin);
        let clip = sounding.map(|(clip, _)| clip);
        let wet = desk.wet.get_mut(..len)?;
        let (Some(dry), Some(broad)) = (desk.dry.get_mut(..len), desk.broad.get_mut(..len)) else {
            return None;
        };
        let moves = moving.write(&track.dials, drive, desk.trails, len);
        dry.fill(0.0);
        broad.fill([0.0; 2]);
        desk.sides.begin(len);
        let mut stage = Stage {
            outlet: Outlet {
                pool,
                played,
                source: clip.map_or(&track.source, |clip| clip.source(&track.source)),
                tuning: desk.tuning,
            },
            dry,
            broad,
            moves,
            sides: &mut *desk.sides,
            sampled: false,
            block,
            done: 0,
            lived: 0,
            clip,
            clock: timeline.map(|timeline| (timeline, origin)),
            notes: &track.notes,
            flow,
            hands: (desk.fingers, hand),
            live,
            turned: block.start(),
            together: track.source.has_chokes(),
            burst: desk.burst,
            events: 0,
        };
        if let (Some(clip), Some(timeline)) = (clip, timeline) {
            // 引けない索引 (別のテンポのために作ったもの) は、鳴らさない。エンジンは、計画のテンポで時計を作るので、
            // ここで断られることはない。
            let reads = &mut desk.work.index_reads;
            let floor = lane.placed(track).map_or(0, |own| own.floor);
            let from = (lead, floor);
            clip.schedule_from(timeline, origin, from, block, reads, &mut stage);
        }
        stage.advance(block.end());
        desk.work.events += stage.events;
        let (mut lived, mut sampled) = (stage.lived, stage.sampled);
        let written = stage.writes_keys();
        if !written {
            // 弾いた音は、クリップの音のあとに足す (足す順は、ブロックの切り方によらない)。
            let mut bus = Bus::new(dry, broad, (&mut *desk.sides, 0), moves);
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
        let steady = clip.is_some() || !pool.is_idle() || !played.is_idle() || !flow.is_idle();
        Some((fed, steady, lived))
    }
}

/// エンベロープと LFO の時計を進めて、`track` の動く値の読みどころを作る。動かすものがなければ `None`。
fn drive_of<'a>(
    (track, lane): (&'a TrackPlan, &Lane),
    sounding: Option<(&ClipPlan, ClipOrigin)>,
    score: &'a mut Score,
    (song, clock): (Song<'a>, &'a SongClock),
    span: &Span,
) -> Option<Drive<'a>> {
    let Song {
        timeline,
        held,
        stamp,
        ..
    } = song;
    let (block, len) = (span.block, span.len);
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
            clock,
            mods: &track.mods,
            stamp,
        }
    });
    drive
}

/// トラックの音の行き先への、送り方。
struct Way {
    /// 計画の並び順。
    position: usize,
    offset: usize,
    /// 流すフレーム数。
    flow: usize,
}

impl Way {
    /// チェーンを出た `desk.wet` を、センドとストリップに通して、それぞれの行き先に足す。
    fn send(
        self,
        (chain, strip, window): (&mut Chain, &mut Strip, &mut Window),
        (track, drive): (&TrackPlan, Option<Drive<'_>>),
        desk: &mut Desk<'_>,
        chunk: &mut [f32],
    ) {
        let Self {
            position,
            offset,
            flow,
        } = self;
        let wet = desk.wet.get_mut(..flow).unwrap_or_default();
        let (inlets, sent) = (&mut *desk.inlets, &mut desk.work.sent_frames);
        let cues = &mut *desk.cues;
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
            rate: desk.rate,
            paces: desk.paces,
        };
        chain
            .route
            .branch(wet, (&*strip, &mix), desk.branch, |to, frames| {
                *sent += frames.len() as u64;
                carry(to, frames);
            });
        chain.route.delay(wet, desk.branch);
        let behind = chain.route.main().map_or(0, |main| main.plan.late);
        strip.process_with(&mix, behind, wet);
        window.add(desk.meter_clock, offset, wet);
        if let Some(main) = chain.route.main() {
            main.enter(wet);
            desk.taps.hear(position, wet);
            carry(&main.plan, wet);
        }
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

    fn skips_short(&self) -> bool {
        self.notes.is_empty()
    }

    fn note_offs(&mut self, frame: SampleFrame, base: u64, offs: Offs) {
        self.advance(frame);
        let Some(clip) = self.clip else {
            return;
        };
        let pool = &mut *self.outlet.pool;
        self.events += pool.note_offs(clip, base, &offs, self.outlet.tuning);
        self.events += self.flow.notes_off(self.notes, frame, |index, on| {
            let note = clip.note(index);
            note.is_some_and(|note| clip.turn((index, note, on), base, &offs).is_some())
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
pub(super) struct Inlet {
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
    pub(super) fn new() -> Self {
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

    /// 入ってきた音を、読まずに捨てる。
    fn forget(&mut self) {
        if self.heard {
            self.sum.fill([0.0; 2]);
        }
        (self.fed, self.steady, self.heard, self.since) = (0, false, false, 0);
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
