//! 計画を続けて作る ([`Planner`])。変わっていないクリップの索引と線は、前の計画のものを使い回す。

use std::collections::BTreeMap;
use std::sync::Arc;

use aoto_core::{
    turned_by_lines, Beats, ChainPart, Clip, ClipContent, ClipId, Device, DeviceId, Envelope,
    Generation, Host, LaunchAction, MacroId, MacroTarget, Monitor, Project, Rack, Runtime,
    SampleRate, Track, TrackId, MAX_TRACKS,
};
use aoto_pcm::Samples;

use super::clip::Ear;
use super::dub::{Dub, Dubbed, Passed};
use super::{racks, Cells, ClipPlan, Index, PlannedLaunch, RenderPlan, Rows, Stamp, TrackPlan};
use crate::chain::{effects_of, DevicePlan, Layouts, Tanks, MAX_ALIVE};
use crate::course::frames_per_beat;
use crate::envelope::{Lanes, TrackLanes};
use crate::larder::starts::sound_of;
use crate::lfo::TrackMods;
use crate::names::{name, Names};
use crate::notes::NoteChain;
use crate::route;
use crate::song::Row;
use crate::strip::StripPlan;
use crate::timeline::whole_ticks_per_frame;
use crate::transport::TransportPlan;
use crate::voices::{Dials, Lender, Patch, Sound, Source};
use aoto_core::{SongTime, Tempo};

/// 1 つのクリップについて控えておく索引の数。テンポを行き来して短い・長いの分かれ方 ([`ClipPlan::fits`]) が
/// 2 通りを行き来しても、作り直さずに済む数。
const KEPT_INDEXES: usize = 2;

/// 最後に作った計画で鳴らしていたクリップ 1 つの、索引の控え。
#[derive(Debug)]
pub(super) struct Kept {
    /// 索引を作ったときのクリップの中身。ノートの並びは、握っているあいだ、この `Arc` の中身が変わらない
    /// (書き換える側は `Arc::make_mut` で写しを作り、別の `Arc` になる)。だから、同じ `Arc` なら、同じノート。
    /// 中身を比べないので、Undo の枝をまたいでも取り違えない (同じ中身に戻っても、別の `Arc` なら作り直すだけ)。
    pub(super) content: ClipContent,
    /// 索引を作ったときの、オーディオクリップの音。
    pub(super) sound: Option<Sound>,
    /// ループの長さ (拍) のビット。
    pub(super) length_bits: u64,
    /// 索引 (最後に使ったものが先頭。[`KEPT_INDEXES`] 個まで)。分かれ方か、音になる高さが違うものを、1 つずつ。
    pub(super) indexes: Vec<Arc<ClipPlan>>,
}

impl Kept {
    fn is_of(&self, clip: &Clip, sound: Option<&Sound>) -> bool {
        let same = match (&self.content, &clip.content) {
            (ClipContent::Notes(own), ClipContent::Notes(notes)) => Arc::ptr_eq(own, notes),
            (ClipContent::Audio(own), ClipContent::Audio(audio)) => {
                own == audio && self.sound.as_ref() == sound
            }
            (ClipContent::Notes(_), ClipContent::Audio(_))
            | (ClipContent::Audio(_), ClipContent::Notes(_)) => false,
        };
        same && self.length_bits == clip.length_beats.to_bits()
    }

    /// `frame_ticks` の時計で引ける索引。控えになければ作り、先頭に置く。
    fn index(
        &mut self,
        (clip, named, passed): (&Clip, ClipId, &Passed),
        (frame_ticks, ear): (u64, &Ear),
        (rate, lender): (SampleRate, &mut Lender),
    ) -> Arc<ClipPlan> {
        let usable = |plan: &Arc<ClipPlan>| {
            plan.fits(frame_ticks)
                && plan.heard == ear.pitches
                && plan.chokes == ear.chokes
                && plan.passed == *passed
        };
        let found = self.indexes.iter().position(usable);
        let plan = if let Some(position) = found {
            self.indexes.remove(position)
        } else {
            let sound = clip.audio().zip(self.sound.as_ref());
            let patch = sound.and_then(|(audio, sound)| {
                let mut patch = Patch::of_clip(audio, sound, rate, |warp| Some(lender.lend(warp)))?;
                patch.prepare(lender);
                Some(patch)
            });
            let mut plan = ClipPlan::indexed(clip, named, frame_ticks, (patch, ear));
            plan.passed = Arc::clone(passed);
            Arc::new(plan)
        };
        self.indexes.insert(0, Arc::clone(&plan));
        self.indexes.truncate(KEPT_INDEXES);
        plan
    }
}

/// 前の計画と、いま作っている計画の、線の控え。
#[derive(Debug, Default)]
pub(super) struct KeptLanes {
    pub(super) before: BTreeMap<ClipId, KeptLane>,
    pub(super) now: BTreeMap<ClipId, KeptLane>,
    /// 曲の時間の線。
    pub(super) song_before: BTreeMap<Host<TrackId>, KeptLane>,
    pub(super) song_now: BTreeMap<Host<TrackId>, KeptLane>,
}

/// クリップ 1 つか、トラック 1 つの曲の線と、それを作ったもの。点の並びは `Arc` で握っているので、同じ `Arc` なら同じ点 ([`Kept::content`] と同じ)。
#[derive(Debug)]
pub(super) struct KeptLane {
    pub(super) envelopes: Vec<Envelope>,
    /// マクロの線があれば、そのマクロの先と範囲。替われば、線も作り直す。
    pub(super) turned: Vec<(MacroId, Vec<MacroTarget>)>,
    /// クリップの長さ。曲の線では、0 のまま。
    pub(super) length_bits: u64,
    pub(super) lanes: Arc<Lanes>,
}

impl KeptLane {
    /// `lines` の線を作る。`before` が同じものから作ってあれば、それを使い回す。
    fn of(
        before: Option<Self>,
        (lines, racks): (&[Envelope], &[Rack]),
        length_bits: u64,
        build: impl FnOnce() -> Lanes,
    ) -> Self {
        let turned = turned_by_lines(lines, racks);
        let same = |kept: &Self| {
            let mut pairs = kept.envelopes.iter().zip(lines);
            kept.envelopes.len() == lines.len()
                && pairs.all(|(a, b)| a.target == b.target && Arc::ptr_eq(&a.points, &b.points))
                && kept.length_bits == length_bits
                && kept.turned == turned
        };
        if let Some(before) = before.filter(same) {
            return before;
        }
        Self {
            envelopes: lines.to_vec(),
            turned,
            length_bits,
            lanes: Arc::new(build()),
        }
    }
}

impl KeptLanes {
    fn of(&mut self, clip: &Clip, racks: &[Rack], rate: SampleRate) -> Arc<Lanes> {
        let (before, length) = (self.before.remove(&clip.id), clip.length_beats.to_bits());
        let build = || Lanes::new(clip, racks, rate);
        let kept = KeptLane::of(before, (&clip.envelopes, racks), length, build);
        let lanes = Arc::clone(&kept.lanes);
        self.now.insert(clip.id, kept);
        lanes
    }

    /// `host` の、曲の時間の線 `lines`。なければ `None`。
    fn along_the_song(
        &mut self,
        (host, own, racks): (Host<TrackId>, &[Envelope], &[Rack]),
        rate: SampleRate,
    ) -> Option<Arc<Lanes>> {
        if own.is_empty() {
            return None;
        }
        let before = self.song_before.remove(&host);
        let kept = KeptLane::of(before, (own, racks), 0, || {
            Lanes::along_the_song(own, racks, rate)
        });
        let lanes = Arc::clone(&kept.lanes);
        self.song_now.insert(host, kept);
        Some(lanes)
    }

    /// 計画を作り終えた。
    fn turn(&mut self) {
        self.before = std::mem::take(&mut self.now);
        self.song_before = std::mem::take(&mut self.song_now);
    }
}

/// 計画を続けて作る。ノートを書き換えていないクリップは、索引を作り直さずに使い回す:
/// 音量やフィルターを動かしても、ほかのクリップを編集しても、そのクリップのノートは 1 つも読まない。
/// 書き換えたかどうかは、同じクリップ (ID) の、ノートの並びの `Arc` とループの長さが同じかどうかで決める (中身は比べない)。
/// テンポを動かして短い・長いの分かれ方が変わったときは、分かれ方ごとに [`KEPT_INDEXES`] 個まで控える。
///
/// 制御側で使う (確保する)。使い回す索引は `Arc` で前の計画と分け合うが、音声スレッドは参照を増やしも減らしもしない
/// (計画を借りて読むだけ)。
#[derive(Debug)]
pub struct Planner {
    pub(super) rate: SampleRate,
    /// 最後に作った計画にあったクリップの、索引の控え。クリップの ID で引く: ノートの並びを分け合う別のクリップ (複製) には、
    /// 長さが同じでも使い回さない (索引は、クリップの ID を持つ)。
    pub(super) kept: BTreeMap<ClipId, Kept>,
    /// 前の計画のために作った、クリップのエンベロープの線。
    pub(super) lanes: KeptLanes,
    /// 前の計画での、分けた配置の名前。
    pub(super) names: Names,
    /// 長い履歴の置き場。続く計画の、同じデバイスは、同じ置き場を使う ([`crate::chain`])。
    pub(super) tanks: Tanks,
    /// ワープの写し。貸したものは、発音が持っているあいだ、ここにも残る ([`Lender`])。
    pub(super) lender: Lender,
    /// [`Self::with_tempo`]。
    pub(super) tempo: Option<Tempo>,
}

/// 長い履歴を持つデバイスが、まだ解放されていない計画のものと合わせて、多くなりすぎる: いま作れば、メモリに上限がなくなる。
/// 音声スレッドが前の計画を手放して、それを解放したあとなら作れる。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Crowded;

impl std::fmt::Display for Crowded {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "the plans still in use and the new one would hold more than {MAX_ALIVE} delays, reverbs and choruses: \
             release the old plans, then plan again"
        )
    }
}

impl std::error::Error for Crowded {}

/// クリップの索引を分ける tick 数。途中でテンポの変わる曲では、いちばん速いところの 1 フレームが受け持つ tick 数 (端数で増える 1 を入れて)
/// より長くする: どのフレームでも (変化を途中に持つフレームや、ループを折り返すフレームでも)、長いノートは必ず境をまたぐ。
/// 足す 2 のうち、端数の 1 より多いぶんは用心で、それが要る例は、まだ見つかっていない。
fn index_ticks(rate: SampleRate, tempo: &Tempo) -> u64 {
    let widest = whole_ticks_per_frame(rate, tempo.fastest());
    widest + if tempo.is_constant() { 0 } else { 2 }
}

impl Planner {
    /// `sample_rate` が対応する範囲の外なら、近いほうの端として扱う。
    #[must_use]
    pub fn new(sample_rate: u32) -> Self {
        Self {
            rate: SampleRate::clamped(sample_rate),
            kept: BTreeMap::new(),
            lanes: KeptLanes::default(),
            names: Names::default(),
            tanks: Tanks::default(),
            lender: Lender::default(),
            tempo: None,
        }
    }

    /// これから作る計画の曲を、途中で変わるテンポ `tempo` にする (`None` なら、プロジェクトのテンポ)。プロジェクトには、まだテンポの変化を
    /// 置けないので、使うのはテストだけ。置けるようになったら消す (#306)。
    #[doc(hidden)]
    pub fn with_tempo(&mut self, tempo: Option<Tempo>) {
        self.tempo = tempo;
    }

    /// 作った計画のうち、まだ解放されていないものが持つ、長い履歴 (ディレイ・リバーブ・コーラス) の大きさの合計 (バイト)。
    #[must_use]
    pub fn history_bytes(&self) -> usize {
        self.tanks.bytes()
    }

    #[must_use]
    pub const fn sample_rate(&self) -> SampleRate {
        self.rate
    }

    /// `project` を、`runtime` が鳴らしているもので鳴らす計画を作る。
    /// `runtime` が指すクリップが `project` になければ、そのトラックは鳴らない。
    ///
    /// サンプラーは鳴らない (音を渡していない)。鳴らすときは [`plan_with`](Self::plan_with)。
    ///
    /// # Errors
    ///
    /// まだ解放されていない計画の長い履歴と合わせて、多くなりすぎるとき ([`Crowded`])。何も確保していない。
    pub fn plan(
        &mut self,
        generation: Generation,
        project: &Project,
        runtime: &Runtime,
    ) -> Result<RenderPlan, Crowded> {
        self.plan_with(generation, project, runtime, &Samples::NONE)
    }

    /// [`plan`](Self::plan) と同じだが、サンプラーは `samples` にある音を鳴らす。そこにない音 (読み込みの途中、
    /// ファイルがない・壊れている) を選んだトラックは、鳴らない。
    ///
    /// # Errors
    ///
    /// [`plan`](Self::plan) と同じ。
    pub fn plan_with(
        &mut self,
        generation: Generation,
        project: &Project,
        runtime: &Runtime,
        samples: &Samples,
    ) -> Result<RenderPlan, Crowded> {
        self.plan_dubbed(generation, project, runtime, (samples, None))
    }

    /// [`plan_with`](Self::plan_with) に、まだ文書に置いていないノート `dub` を重ねる。
    ///
    /// # Errors
    ///
    /// [`plan`](Self::plan) と同じ。
    pub fn plan_dubbed(
        &mut self,
        generation: Generation,
        project: &Project,
        runtime: &Runtime,
        (samples, dub): (&Samples, Option<&Dub>),
    ) -> Result<RenderPlan, Crowded> {
        let layouts = Layouts::of(project);
        self.plan_laid_out(generation, project, (runtime, samples, dub), &layouts)
    }

    /// [`plan_dubbed`](Self::plan_dubbed) の、並列のところが `layouts` のもの。
    pub(crate) fn plan_laid_out(
        &mut self,
        generation: Generation,
        project: &Project,
        (runtime, samples, dub): (&Runtime, &Samples, Option<&Dub>),
        layouts: &Layouts,
    ) -> Result<RenderPlan, Crowded> {
        self.tanks.begin(generation);
        let devices = project.chains().flat_map(|(_, chain)| chain);
        let keeping = devices.filter(|device| device.kind().keeps_history());
        let keeping = keeping.map(|device| (device.id, runtime.arrived_at(device.id)));
        if !self.tanks.has_room(keeping) {
            return Err(Crowded);
        }
        Ok(self.compile(generation, project, (runtime, samples, dub), layouts))
    }

    /// 新しいエンジンのための、制御側と、最初の計画。まだ 1 つも計画がないので、断ることはない。1 つの制御側の計画は、1 つの
    /// エンジンでだけ鳴る ([`crate::Engine::render`]) ので、エンジンを作るたびにこれを呼ぶ。
    #[must_use]
    pub fn starting(
        sample_rate: u32,
        generation: Generation,
        project: &Project,
        runtime: &Runtime,
        (samples, dub): (&Samples, Option<&Dub>),
    ) -> (Self, RenderPlan) {
        Self::new(sample_rate).begin(generation, project, (runtime, samples, dub))
    }

    /// `project` の曲の時間 ([`Self::with_tempo`])。
    fn time_of(&self, project: &Project) -> SongTime {
        let time = SongTime::of(project);
        match &self.tempo {
            Some(tempo) => time.with_tempo(tempo.clone()),
            None => time,
        }
    }

    /// まっさらな自分で、はじめの計画を作る。
    pub(super) fn begin(
        mut self,
        generation: Generation,
        project: &Project,
        heard: (&Runtime, &Samples, Option<&Dub>),
    ) -> (Self, RenderPlan) {
        self.tanks.begin(generation);
        let plan = self.compile(generation, project, heard, &Layouts::of(project));
        (self, plan)
    }

    pub(super) fn compile(
        &mut self,
        generation: Generation,
        project: &Project,
        (runtime, samples, dub): (&Runtime, &Samples, Option<&Dub>),
        layouts: &Layouts,
    ) -> RenderPlan {
        self.lender.sweep();
        let time = self.time_of(project);
        let meter = time.shared_meter();
        let beat = frames_per_beat(self.rate, time.tempo().at(Beats::ZERO));
        let frame_ticks = index_ticks(self.rate, time.tempo());
        let mut kept = BTreeMap::new();
        let dubbed = Dubbed::new(dub, project);
        let names = self.names.next(project, |id| {
            self.lanes
                .before
                .get(&id)
                .map(|own| own.envelopes.as_slice())
        });
        let sample_of = |clip: &Clip| sound_of(clip, project, samples);
        let rate = self.rate;
        let heard = project.heard();
        let compiled = route::compile(project, &heard, layouts, self.rate);
        let (keyed, latency, mixed) = (compiled.keyed, compiled.latency, compiled.mixed);
        let (own, known) = (&project.master, (runtime, keyed.as_slice(), beat));
        let master = effects((&own.devices, &own.racks), compiled.master, known);
        let order = compiled.order.iter().zip(compiled.edges);
        let order = order.zip(compiled.delays).zip(compiled.arrivals);
        let tracks: Vec<TrackPlan> = order
            .filter_map(|(((at, edges), delays), arrived)| {
                let chain = (delays, layouts.track(*at));
                let edges = (edges, arrived);
                Some((project.tracks.get(*at)?, heard.get(*at)?, edges, chain))
            })
            .take(MAX_TRACKS)
            .map(|own| (NoteChain::of(own.0.part(ChainPart::Notes)), own))
            .map(|(notes, own)| {
                let source = Source::of(project, own.0, samples, rate);
                (Ear::of(&notes, &source), source, notes, own)
            })
            .map(
                |(ear, mut source, notes, (track, heard, (edges, arrived), (delays, layout)))| {
                    source.prepare(&mut self.lender);
                    let own = (Host::Track(track.id), &track.lines[..], &track.racks[..]);
                    let song = self.lanes.along_the_song(own, self.rate);
                    let lanes = TrackLanes::of(track, &names, runtime.hands(), song, |clip| {
                        self.lanes.of(clip, &track.racks, self.rate)
                    });
                    let mods = TrackMods::of(&track.lfos, self.rate);
                    TrackPlan {
                        dials: Dials::of(track, &source, (&lanes, &mods), self.rate),
                        edges,
                        arrived,
                        id: track.id,
                        notes,
                        source,
                        armed: track.plays_notes(),
                        monitor: if track.strip.monitor.listens(track.strip.armed) {
                            track.strip.monitor
                        } else {
                            Monitor::Off
                        },
                        disarmed: runtime.disarmed_at(track.id),
                        effects: effects((&track.devices, &track.racks), delays, known),
                        layout: layout.clone(),
                        strip: StripPlan {
                            volume_db: track.strip.volume_db,
                            pan: track.strip.pan,
                            audible: heard.output,
                        },
                        off: heard.off,
                        standing: runtime.launch_of(track.id),
                        launches: launches_of(track, runtime, |clip| {
                            self.index(
                                dubbed.of(clip),
                                sample_of(clip),
                                (frame_ticks, &ear),
                                &mut kept,
                            )
                        }),
                        has_clips: track.role.has_clips(),
                        cells: if runtime.row_follows()
                            || runtime.requests_of(track.id).iter().any(|own| own.follows)
                        {
                            Cells::of(track, runtime, &meter, |clip| {
                                self.index(
                                    dubbed.of(clip),
                                    sample_of(clip),
                                    (frame_ticks, &ear),
                                    &mut kept,
                                )
                            })
                        } else {
                            Cells::default()
                        },
                        song: Row::of(track, &names, |own| {
                            let clip = &own.clip;
                            let label = name(own);
                            let index = (frame_ticks, &ear);
                            self.index(
                                (clip, label, &dubbed.none),
                                sample_of(clip),
                                index,
                                &mut kept,
                            )
                        }),
                        lanes,
                        mods,
                    }
                },
            )
            .collect();
        let master_song = &project.master;
        let own = (Host::Master, &master_song.lines[..], &master_song.racks[..]);
        let song = self.lanes.along_the_song(own, self.rate);
        let master_lanes = TrackLanes::of_master(&project.master, runtime.hands(), song);
        let master_mods = TrackMods::of(&project.master.lfos, self.rate);
        self.kept = kept;
        self.names = names;
        self.lanes.turn();
        RenderPlan {
            stamp: Stamp::next(),
            generation,
            rate: self.rate,
            transport: transport_of(project, runtime),
            racks: racks(
                &tracks,
                (&master, &layouts.master),
                (&master_lanes, &master_mods, mixed),
                &mut self.tanks,
                self.rate,
            ),
            master_db: project.master.volume_db,
            master_lanes,
            master_mods,
            mixed,
            launches: runtime.launches(),
            rows: Rows::of(project, runtime, &meter),
            time,
            follow_seed: runtime.follow_seed(),
            index: Index::of(&tracks, &master),
            master,
            master_layout: layouts.master.clone(),
            tracks,
            latency,
            lender: None,
        }
    }

    /// `clip` の、`frame_ticks` の時計で引ける索引。控えは、いま作っている計画でもう使っていれば (同じクリップを指すものが
    /// 2 つ以上ある) `used` から、そうでなければ前の計画のものから取り、`used` に移す。なければ作る。
    fn index(
        &mut self,
        (clip, named, passed): (&Clip, ClipId, &Passed),
        sound: Option<Sound>,
        (frame_ticks, ear): (u64, &Ear),
        used: &mut BTreeMap<ClipId, Kept>,
    ) -> Arc<ClipPlan> {
        let found = used
            .remove(&clip.id)
            .or_else(|| self.kept.remove(&clip.id))
            .filter(|kept| kept.is_of(clip, sound.as_ref()));
        let mut kept = found.unwrap_or_else(|| Kept {
            content: clip.content.clone(),
            sound,
            length_bits: clip.length_beats.to_bits(),
            indexes: Vec::new(),
        });
        let index = kept.index(
            (clip, named, passed),
            (frame_ticks, ear),
            (self.rate, &mut self.lender),
        );
        used.insert(clip.id, kept);
        index
    }
}

/// チェーン 1 本 (デバイスとラック) の音の加工の計画。`delays` は、音の加工ごとの遅れ。`keyed` は、鍵の置き場の順。
fn effects(
    (devices, racks): (&[Device], &[Rack]),
    delays: Vec<u32>,
    (runtime, keyed, beat): (&Runtime, &[DeviceId], f64),
) -> Vec<DevicePlan> {
    let own = effects_of(devices).zip(delays).map(|(device, delay)| {
        let cue = keyed.iter().position(|id| *id == device.id);
        let arrived = runtime.arrived_at(device.id);
        DevicePlan::of((device, racks), arrived, beat, delay, cue)
    });
    own.collect()
}

/// 計画の時計: 鳴っているか、どこからか、ループ、メトロノーム。
fn transport_of(project: &Project, runtime: &Runtime) -> TransportPlan {
    let settings = &project.transport;
    let state = runtime.transport();
    TransportPlan {
        playing: state.playing(),
        origin: state.position(),
        starts: state.starts(),
        seeks: state.seeks(),
        stops: state.stops(),
        counted_in: state.counted_in(),
        align: state.align().grid(),
        loop_range: settings.loop_range.active(),
        click: settings.metronome.enabled,
        click_gain: 10f64.powf(settings.metronome.level_db / 20.0),
        count_in: settings.metronome.count_in_bars,
    }
}

/// `track` に頼まれている起動。`index` は、クリップの索引を作る。
fn launches_of(
    track: &Track,
    runtime: &Runtime,
    mut index: impl FnMut(&Clip) -> Arc<ClipPlan>,
) -> Vec<PlannedLaunch> {
    runtime
        .requests_of(track.id)
        .iter()
        .map(|request| {
            let clip = match request.action {
                LaunchAction::Start { clip } => {
                    track.clips.iter().flatten().find(|own| own.id == clip)
                }
                _ => None,
            };
            let index = clip.map(&mut index);
            PlannedLaunch {
                launch: request.launch,
                deed: crate::launch::deed(request.action, index),
                quantize: request.quantize,
                seeks: request.seeks,
                pressed: request.pressed,
                moved: request.moved,
            }
        })
        .collect()
}
