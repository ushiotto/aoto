//! トランスポートに何も起きない範囲 1 つを書く ([`Engine::render_span`])。

use aoto_core::{BeatPosition, Beats, ClipOrigin, FrameRange, Host, Monitor, SampleFrame};

use crate::chain::{Around, Chain, Frame, Sides};
use crate::envelope::Drive;
use crate::launch::Entry;
use crate::lfo::TrackMods;
use crate::loudness::heard::Start;
use crate::metronome::Beat;
use crate::monitor::Gate;
use crate::notes::NoteChain;
use crate::plan::{ClipPlan, RenderPlan};
use crate::route::{self, Cue, Port};
use crate::scheduler::Sink;
use crate::stream::{self, signed, Entrant, Fingers, Flow, Hand, Moment, Origin, Outlet};
use crate::strip::{self, Mix};
use crate::timeline::Timeline;
use crate::voices::{self, Bus, Moves, Pool};
use crate::{mix, remainder, Engine, Slots, CHUNK_FRAMES};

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
