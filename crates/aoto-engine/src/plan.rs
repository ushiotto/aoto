//! 音声スレッドに渡す、準備済みの演奏の計画 ([`RenderPlan`])。
//!
//! 制御側 (コマンドを実行するスレッド) が、変更が通るたびに `Project` と `Runtime` から 1 つ作り、
//! [`crate::exchange`] で音声スレッドに渡す。作ったあとは変わらない。
//!
//! # 入っているもの
//!
//! - **世代・テンポ・サンプルレート。** どれも、同じ時点の 1 組 (別々の文書のものが混ざらない)。
//! - **トラックごとの音源と、エフェクトの並び ([`crate::chain`])。** エフェクトは、デバイスの ID・バイパス・設定値
//!   (エンジンが向かう目標値) で、係数にはしていない: 係数は、エンジンが「いまの値」から作る (値は、目標値へなめらかに向かう)。
//!   トラックの並びは `Project` と同じで、[`aoto_core::MAX_TRACKS`] まで。
//! - **エフェクトの状態の置き場 ([`crate::chain`] の「置き場は、制御側が、要るぶんだけ確保する」)。** 計画のデバイスと
//!   ちょうど同じだけのまっさらな置き場で、鳴らすエンジンが 1 度だけ受け取る。
//! - **サンプラーの音 ([`aoto_pcm::Sample`])。** 計画が持つのは手がかりで、写しても音は動かない。発音は、手がかりを写して読む:
//!   計画を捨てても、鳴っている音は残る。解放は、置き場のある制御側だけでする ([`aoto_pcm`])。
//! - **トラックのストリップと、マスターの音量 ([`crate::strip`])。** ミュートとソロは、聞こえるかどうかの 1 つに決めてある。
//! - **起動と停止の依頼 ([`crate::launch`]) と、それが鳴らすクリップ ([`ClipPlan`])。**ノートの位置は tick にして並べてあり、
//!   索引がついている。ID を引くのも、浮動小数の拍を tick にするのも、作るときに済んでいる。
//! - **フォローアクションで移りうるトラックの、クリップすべて ([`Cell`])。** どれを、いつ鳴らすかは、エンジンがその中で決める
//!   (制御側の答えを待たない)。フォローアクションのないトラックでは、空。
//!
//! [`crate::Engine::render`] は、これだけを読む (`Project` も `Runtime` も見ない)。
//!
//! # 索引
//!
//! ノートを、長さで 2 つに分ける。境は、1 フレームに必ず入る tick 数 ([`Timeline::whole_ticks_per_frame`])。途中でテンポの変わる曲では、
//! いちばん速いところのもので分け、遅いところの短いノートは [`crate::scheduler`] が見分ける。
//!
//! - **長いノート** (境より長い) は、必ずフレームの境をまたぐので、発音も消音も必ず音になる。
//!   発音の tick で並べた列と、消音の tick で並べた列を持ち、範囲に入るものを二分探索で取り出す。
//! - **短いノート** (境以下) は、フレームの境をまたいだときだけ音になり、またぐ境は 1 つまで。
//!   範囲の中のフレームの境ごとに「その tick をまたいでいるノート」を区間の木で引く。
//!   またがないノート (1 フレームも鳴らない) は、見ない。
//!
//! 索引からイベントを取り出すのは [`crate::scheduler`] (並べ替えも、置き場への書き込みもしない)。
//! ノートの位置を読む道は 1 つだけで、読むたびに数える (`table` モジュール。数えずには読めない)。
//!
//! 鳴っている発音が「自分のノートが、まだ計画にあるか」を確かめるために、ノートを ID で引く列も持つ
//! ([`ClipPlan::find`])。
//!
//! # 同じ計画かどうか
//!
//! 計画は、作るたびに違う印 ([`RenderPlan::stamp`]) を持つ。エンジンは、前のブロックと同じ印の計画なら、
//! トラックの置き場・エフェクトの並び・鳴っている発音を、合わせ直さない (中身は変わらないと分かっている)。
//! 印が違えば、中身を比べて合わせる: 中身が同じ別の計画に取り替えても、出力は 1 ビットも変わらない。
//!
//! # 確保
//!
//! 確保するのは、計画を作るとき ([`Planner::plan`]、[`RenderPlan::new`]) だけ。
//! 計画の解放は、作った側 (制御側) でする ([`crate::exchange`])。

use std::ops::Range;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use aoto_core::{
    Beats, Clip, ClipId, ClipOrigin, DeviceId, EmptySlots, FollowAction, Generation, Host,
    LaunchQuantize, Monitor, Project, Runtime, SampleRate, SceneFollow, SceneId, Track, TrackId,
};
use aoto_pcm::Samples;

use crate::chain::{Chain, DevicePlan, LayoutPlan, Racks, Tanks};
use crate::envelope::{Score, TrackLanes};
use crate::lfo::{SongClock, TrackMods};
use crate::notes::NoteChain;
use crate::route::{Cue, EdgePlan, Port};
use crate::song::Row;
use crate::stream::Flow;
use crate::strip::StripPlan;
use aoto_core::{Meter, SongTime, Tempo};

#[cfg(doc)]
use crate::timeline::Timeline;
use crate::transport::TransportPlan;
use crate::voices::{Dials, Lender, Source};

mod clip;
mod dub;
mod planner;
mod stab;

pub(crate) use clip::{between, Id, Order, Span, Table};
pub use clip::{ClipPlan, PlannedNote};
pub use dub::Dub;
pub use planner::{Crowded, Planner};

/// トラック 1 つのチェーンの 3 つの部分 (ノートの加工、音源、音の加工) と、起動の依頼。
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct TrackPlan {
    pub(crate) id: TrackId,
    /// 音源の前: ノートの加工 ([`crate::notes`])。
    pub(crate) notes: NoteChain,
    /// 音源。
    pub(crate) source: Source,
    /// 音源の値のうち、鳴っているノートの音も変えるもの。
    pub(crate) dials: Dials,
    /// 録音の対象か。弾いた音 ([`crate::live`]) が鳴る。
    pub(crate) armed: bool,
    /// 入力の音を、いつ聞くか。アームも見てある: `Auto` なら、クリップが鳴っていないあいだ。
    pub(crate) monitor: Monitor,
    /// 最後に録音の対象から外れたときの世代 (`aoto_core::Runtime::disarmed_at`)。当てた世代がこれより小さければ、弾いた音を離す。
    pub(crate) disarmed: u64,
    /// 音源の後ろ: 音の加工 (チェーンの順。[`crate::chain::MAX_EFFECTS`] 個まで)。
    pub(crate) effects: Vec<DevicePlan>,
    /// `effects` の、並列のところ。
    pub(crate) layout: LayoutPlan,
    pub(crate) strip: StripPlan,
    /// オフか (入っているグループがオフでも)。出口が閉じきったら、何も計算しない。
    pub(crate) off: bool,
    /// 音の行き先 (センド、最後に出力)。先は、いつもこのトラックより後ろ ([`crate::route`])。
    pub(crate) edges: Vec<EdgePlan>,
    /// チェーンに入るまでの、音の遅れ。
    pub(crate) arrived: u32,
    /// 鳴らすことになっている起動の世代 (`aoto_core::Runtime::launch_of`)。書き出しは、これを鳴らす。
    pub(crate) standing: Option<u64>,
    /// 起動と停止の依頼 (世代の順)。いま鳴っているものの依頼も入っている ([`crate::launch`])。
    pub(crate) launches: Vec<PlannedLaunch>,
    /// クリップを置けるか (リターンとグループは、置けない)。置けないトラックは、行が移っても、何も変わらない。
    pub(crate) has_clips: bool,
    /// フォローアクションで移りうるクリップ。移りえないトラックでは空。
    pub(crate) cells: Cells,
    /// 曲の配置。鳴らすかどうかは、エンジンが、トラックの出所 ([`crate::launch::Source`]) で決める。
    pub(crate) song: Row,
    /// クリップのエンベロープ。
    pub(crate) lanes: TrackLanes,
    /// LFO。
    pub(crate) mods: TrackMods,
}

/// トラックのクリップ 1 つと、そのフォローアクション。
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Cell {
    /// シーンの位置 (0 始まり)。
    pub(crate) scene: usize,
    pub(crate) clip: Arc<ClipPlan>,
    pub(crate) follow: Option<PlannedFollow>,
    /// 空きスロットをはさまずに続いているクリップの組 ([`Cells`] の中の範囲)。自分も入っている。
    pub(crate) group: Range<usize>,
    /// 1 度消えて戻ったときの世代 (なければ 0。`aoto_core::Runtime::returned_at`)。当てた世代がこれより小さければ、
    /// いまここへ移って鳴っているのは、消える前のもの。
    pub(crate) returned: u64,
}

/// フォローアクションと、その間隔を決めるもの。
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct PlannedFollow {
    /// クリップの (実際に回す) 長さ。
    length: Beats,
    meter: Arc<Meter>,
    pub(crate) action: FollowAction,
}

impl PlannedFollow {
    /// 曲の拍 `counted` で始まったクリップの、間隔。小節は、そこの拍子で数える。鳴っているあいだは、変わらない。
    pub(crate) fn every(&self, counted: Beats) -> Beats {
        self.action.every(self.length, self.meter.at(counted))
    }
}

/// フォローアクションで `origin` に始まったクリップか行の、小節を数えるところ。`position` は、そのフレームの頭の拍: 曲を
/// 折り返したフレームでは、頭が折り返した先より少し前になることがあるので、折り返した先で数える。
pub(crate) fn counted_from(origin: ClipOrigin, position: Beats) -> Beats {
    let head = u64::try_from(origin.after(Beats::ZERO)).unwrap_or(0);
    Beats::from_ticks(head).max(position)
}

/// 曲が `start` へ折り返して、頭が `origin` に動いたクリップか行の、小節を数えるところ。ループの終わりちょうどで始まったものは、
/// まだ 1 フレームも鳴っていない: 聞こえるのは折り返した先からなので、そこで数える。もう鳴っていたものは、変わらないので `None`。
pub(crate) fn counted_after_turn(origin: ClipOrigin, start: Beats) -> Option<Beats> {
    (origin >= ClipOrigin::at(start)).then(|| counted_from(origin, start))
}

/// トラックのクリップ (シーンの順。空きスロットは入らない)。
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct Cells {
    all: Vec<Cell>,
    /// ID の順に、`all` の中の位置。
    by_id: Vec<(ClipId, usize)>,
}

impl Cells {
    /// `track` のクリップすべて。`index` は、クリップの索引を作るか、控えから出す。
    fn of(
        track: &Track,
        runtime: &Runtime,
        meter: &Arc<Meter>,
        mut index: impl FnMut(&Clip) -> Arc<ClipPlan>,
    ) -> Self {
        let mut all = Vec::new();
        let slots: Vec<(usize, &Option<Clip>)> = track.clips.iter().enumerate().collect();
        for group in slots.split(|(_, slot)| slot.is_none()) {
            let range = all.len()..all.len() + group.len();
            let clips = group
                .iter()
                .filter_map(|(at, slot)| Some((*at, slot.as_ref()?)));
            all.extend(clips.map(|(scene, clip)| {
                let plan = index(clip);
                let follow = clip.launch.follow.map(|action| PlannedFollow {
                    length: plan.loop_length(),
                    meter: Arc::clone(meter),
                    action,
                });
                Cell {
                    scene,
                    clip: plan,
                    follow,
                    group: range.clone(),
                    returned: runtime.returned_at(clip.id),
                }
            }));
        }
        let ids = all.iter().map(|cell| cell.clip.id());
        let mut by_id: Vec<(ClipId, usize)> = ids.zip(0..).collect();
        by_id.sort_unstable();
        Self { all, by_id }
    }

    pub(crate) fn get(&self, place: usize) -> Option<&Cell> {
        self.all.get(place)
    }

    /// シーンの位置 `scene` にあるクリップ。
    pub(crate) fn at_scene(&self, scene: usize) -> Option<&Cell> {
        let found = self.all.binary_search_by_key(&scene, |cell| cell.scene);
        self.get(found.ok()?)
    }

    /// クリップ `clip` の位置。
    pub(crate) fn place(&self, clip: ClipId) -> Option<usize> {
        let found = self.by_id.binary_search_by_key(&clip, |(id, _)| *id);
        Some(self.by_id.get(found.ok()?)?.1)
    }

    pub(crate) fn find(&self, clip: ClipId) -> Option<&Cell> {
        self.get(self.place(clip)?)
    }
}

/// 計画の中の、行の起動の依頼 1 つ (`aoto_core::RowRequest`)。
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct PlannedRow {
    pub(crate) launch: u64,
    pub(crate) scene: Option<SceneId>,
    pub(crate) ends: bool,
    pub(crate) quantize: LaunchQuantize,
    pub(crate) seeks: u64,
    pub(crate) pressed: Option<u64>,
}

/// シーン 1 つと、行のフォローアクション。
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct PlannedScene {
    pub(crate) id: SceneId,
    pub(crate) follow: Option<PlannedRowFollow>,
    /// クリップが 1 つでもある行の、途切れない並び (シーンの位置)。自分も入っている。空の行は、自分だけ。
    pub(crate) group: Range<usize>,
    /// 1 度消えて戻ったときの世代 ([`Cell::returned`] と同じ)。
    pub(crate) returned: u64,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct PlannedRowFollow {
    meter: Arc<Meter>,
    pub(crate) action: SceneFollow,
}

impl PlannedRowFollow {
    /// 曲の拍 `counted` で始まった行の、間隔 ([`PlannedFollow::every`] と同じ)。
    pub(crate) fn every(&self, counted: Beats) -> Beats {
        self.action.every(self.meter.at(counted))
    }
}

/// 起動した行のためのもの ([`crate::row`])。行が進んでも待ってもいなければ、空: シーンを並べ替えても、計画は変わらない。
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct Rows {
    pub(crate) requests: Vec<PlannedRow>,
    pub(crate) scenes: Vec<PlannedScene>,
    /// ID の順に、`scenes` の中の位置。
    by_id: Vec<(SceneId, usize)>,
    /// 行が移った先の空のスロットで、トラックを止めるか。
    pub(crate) stops: bool,
}

impl Rows {
    fn of(project: &Project, runtime: &Runtime, meter: &Arc<Meter>) -> Self {
        if !runtime.has_row() {
            return Self::default();
        }
        let requests = runtime.rows().iter().map(|own| PlannedRow {
            launch: own.launch,
            scene: own.scene,
            ends: own.ends,
            quantize: own.quantize,
            seeks: own.seeks,
            pressed: own.pressed,
        });
        let filled = |at: usize| {
            let mut tracks = project.tracks.iter();
            tracks.any(|own| own.clips.get(at).is_some_and(Option::is_some))
        };
        let filled: Vec<bool> = (0..project.scenes.len()).map(filled).collect();
        let mut groups = Vec::with_capacity(filled.len());
        for run in filled.chunk_by(|a, b| *a && *b) {
            let range = groups.len()..groups.len() + run.len();
            groups.extend(run.iter().map(|_| range.clone()));
        }
        let scenes = project.scenes.iter().zip(groups);
        let ids = project.scenes.iter().map(|own| own.id);
        let mut by_id: Vec<(SceneId, usize)> = ids.zip(0..).collect();
        by_id.sort_unstable();
        Self {
            requests: requests.collect(),
            scenes: scenes
                .map(|(own, group)| PlannedScene {
                    id: own.id,
                    follow: own.follow.map(|action| PlannedRowFollow {
                        meter: Arc::clone(meter),
                        action,
                    }),
                    group,
                    returned: runtime.scene_returned_at(own.id),
                })
                .collect(),
            by_id,
            stops: project.launch.empty_slots == EmptySlots::Stop,
        }
    }

    /// `scene` の位置と、その中身。
    pub(crate) fn find(&self, scene: SceneId) -> Option<(usize, &PlannedScene)> {
        let found = self.by_id.binary_search_by_key(&scene, |(id, _)| *id);
        let place = self.by_id.get(found.ok()?)?.1;
        Some((place, self.scenes.get(place)?))
    }
}

impl TrackPlan {
    /// 出力の先に入るときの、音の遅れ。
    pub(crate) fn out_late(&self) -> u32 {
        let mut outs = self.edges.iter().filter(|edge| edge.port == Port::Out);
        outs.next().map_or(0, |edge| edge.late)
    }

    /// 音源から、どこかの値が時計を読む、いちばん遅いところまでの遅れ: チェーンの出口か、道の先。
    pub(crate) fn latest(&self) -> u32 {
        let delays: Vec<u32> = self.effects.iter().map(|device| device.delay).collect();
        let chain = self.arrived + self.layout.leaves(&delays);
        let ends = self.edges.iter().map(|edge| edge.late);
        ends.fold(chain, u32::max)
    }

    /// 世代が `launch` の依頼。
    pub(crate) fn find(&self, launch: u64) -> Option<&PlannedLaunch> {
        self.launches.iter().find(|entry| entry.launch == launch)
    }
}

/// 計画の中の、起動か停止の依頼 1 つ (`aoto_core::LaunchRequest`)。
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct PlannedLaunch {
    pub(crate) launch: u64,
    pub(crate) deed: Deed,
    pub(crate) quantize: LaunchQuantize,
    /// 依頼したときの、頭出しの世代。
    pub(crate) seeks: u64,
    /// パッドで押した時刻 (ホストの時計、ナノ秒)。
    pub(crate) pressed: Option<u64>,
    /// フォローアクションが移した先 (制御側が知っているもの)。書き出しだけが使う。
    moved: Option<ClipId>,
}

/// 依頼の中身 (`aoto_core::LaunchAction`)。
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Deed {
    Start(Arc<ClipPlan>),
    Stop,
    /// 曲に戻す。
    Return,
    /// この世代の起動を取り下げる。
    Withdraw(u64),
    Cancelled,
    Cut,
}

/// 音声スレッドに渡す、ある時点の演奏の計画。中身はモジュール先頭のコメント。
///
/// 作るのは [`Planner::plan`] (続けて作るとき。変わっていないクリップの索引を使い回す) か、[`RenderPlan::new`]。
#[derive(Debug)]
pub struct RenderPlan {
    stamp: Stamp,
    generation: Generation,
    rate: SampleRate,
    time: SongTime,
    transport: TransportPlan,
    /// マスターの音量 (dB)。
    master_db: f32,
    /// マスターの、曲の線。
    master_lanes: TrackLanes,
    /// マスターの LFO が揺らすもの。
    master_mods: TrackMods,
    /// 音がマスターの音量に着くまでの遅れ (どのトラックも同じ)。
    mixed: u32,
    /// マスターの、音量のあとのエフェクト。
    master: Vec<DevicePlan>,
    /// `master` の、並列のところ。
    master_layout: LayoutPlan,
    /// 入っている依頼の世代の、いちばん大きいもの (`aoto_core::Runtime::launches`)。
    launches: u64,
    /// 起動した行のためのもの。
    rows: Rows,
    /// フォローアクションの選び方の種。
    follow_seed: u32,
    /// 処理の順 ([`crate::route`])。リターンもグループもなければ、ID の順。
    tracks: Vec<TrackPlan>,
    /// 音がマスターのチェーンを出るまでの遅れ (どのトラックも同じ)。
    latency: u32,
    /// 計画を受け取るエンジンが、前の計画と突き合わせるための索引。
    index: Index,
    /// エフェクトの置き場。鳴らすエンジンが、1 度だけ受け取る ([`crate::chain`])。
    racks: Racks,
    /// 1 度だけの計画 ([`RenderPlan::with_samples`]) が貸した写し。続けて作る計画では [`Planner`] が持つ。最後に手放すよう、最後に置く。
    /// 写し ([`Clone`]) とは分け合う: どちらを先に捨てても、残ったほうが最後に手放す。
    lender: Option<Arc<Lender>>,
}

/// ID の順に並べた、トラックの位置と、鍵のあるデバイスの置き場の番号。計画を受け取るときに、音声スレッドが全部を見て回らない。
#[derive(Debug, Clone)]
pub(crate) struct Index {
    tracks: Vec<(TrackId, usize)>,
    cues: Vec<(DeviceId, usize)>,
}

impl Index {
    fn of(tracks: &[TrackPlan], master: &[DevicePlan]) -> Self {
        let ids = tracks.iter().map(|track| track.id);
        let mut places: Vec<_> = ids.zip(0..).collect();
        places.sort_unstable();
        let devices = tracks.iter().flat_map(|track| &track.effects);
        let devices = devices.chain(master);
        let mut cues: Vec<_> = devices
            .filter_map(|device| Some((device.id, device.cue?)))
            .collect();
        cues.sort_unstable();
        Self {
            tracks: places,
            cues,
        }
    }

    /// トラックの、処理の順の中の位置。
    pub(crate) fn place(&self, track: TrackId) -> Option<usize> {
        let found = self.tracks.binary_search_by_key(&track, |(id, _)| *id);
        Some(self.tracks.get(found.ok()?)?.1)
    }

    /// デバイスの鍵の置き場の番号。鍵がないか、デバイスがなければ `None`。
    pub(crate) fn cue(&self, device: DeviceId) -> Option<usize> {
        let found = self.cues.binary_search_by_key(&device, |(id, _)| *id);
        Some(self.cues.get(found.ok()?)?.1)
    }
}

/// トラックごとの、まっさらな置き場。最後が、マスターのもの。
fn racks(
    tracks: &[TrackPlan],
    (master, layout): (&[DevicePlan], &LayoutPlan),
    (lanes, mods, mixed): (&TrackLanes, &TrackMods, u32),
    tanks: &mut Tanks,
    rate: SampleRate,
) -> Racks {
    let devices = tracks.iter().flat_map(|track| &track.effects);
    let devices = devices.chain(master);
    let keyed = devices.filter_map(|device| device.cue).max();
    let cues = keyed.map_or(0, |last| last + 1);
    let chains = tracks.iter().map(|track| {
        let sound = (&*track.effects, &track.layout, &*track.edges);
        let lanes = track.lanes.targets().iter().copied();
        let driven: Vec<aoto_core::Automated> = lanes.chain(track.mods.targets()).collect();
        (Host::Track(track.id), sound, driven, track.arrived)
    });
    let chains = chains.chain([(
        Host::Master,
        (master, layout, &[][..]),
        lanes
            .targets()
            .iter()
            .copied()
            .chain(mods.targets())
            .collect(),
        mixed,
    )]);
    let chains = chains.map(|(host, (effects, layout, edges), driven, arrived)| {
        Chain::new(host, (effects, layout), edges, &driven, tanks, rate).fed_after(arrived)
    });
    let latest: Vec<u32> = tracks.iter().map(TrackPlan::latest).collect();
    let scores = tracks.iter().zip(&latest);
    let scores = scores.map(|(track, late)| Score::new(&track.lanes, *late));
    let delays: Vec<u32> = master.iter().map(|device| device.delay).collect();
    let last = mixed + layout.leaves(&delays);
    let scores = scores.chain([Score::of_master(lanes, last)]);
    let housing = (
        chains.collect(),
        (0..cues).map(|_| Cue::new()).collect(),
        tracks.iter().map(|track| Flow::new(&track.notes)).collect(),
        scores.collect(),
        // マスターは、すべての遅れのあとで読む。
        SongClock::new(latest.iter().copied().fold(last, u32::max)),
    );
    Racks::new(tanks.home(), housing)
}

#[cfg(test)]
mod again;
#[cfg(test)]
mod exit;
#[cfg(test)]
mod loops;

#[cfg(test)]
impl RenderPlan {
    /// [`new`](Self::new) と同じだが、並列のところは `layouts`。
    pub(crate) fn laid_out(
        project: &Project,
        runtime: &Runtime,
        layouts: &crate::chain::Layouts,
        sample_rate: u32,
    ) -> Self {
        let mut planner = Planner::new(sample_rate);
        let playing = (runtime, &Samples::NONE, None);
        planner.tanks.begin(Generation::FIRST);
        planner.compile(Generation::FIRST, project, playing, layouts)
    }
}

/// 中身も印も同じ計画に、まだ誰も受け取っていない置き場をつける: 1 つの計画を 2 つのエンジンで鳴らすときは、写しを渡す。
impl Clone for RenderPlan {
    fn clone(&self) -> Self {
        Self {
            stamp: self.stamp,
            generation: self.generation,
            rate: self.rate,
            time: self.time.clone(),
            transport: self.transport,
            master_db: self.master_db,
            master_lanes: self.master_lanes.clone(),
            master_mods: self.master_mods.clone(),
            mixed: self.mixed,
            master: self.master.clone(),
            master_layout: self.master_layout.clone(),
            launches: self.launches,
            rows: self.rows.clone(),
            follow_seed: self.follow_seed,
            tracks: self.tracks.clone(),
            index: self.index.clone(),
            latency: self.latency,
            // 長い履歴も、別に確保する: 2 つのエンジンが、同じ置き場に書かない。
            racks: racks(
                &self.tracks,
                (&self.master, &self.master_layout),
                (&self.master_lanes, &self.master_mods, self.mixed),
                &mut Tanks::default(),
                self.rate,
            ),
            lender: self.lender.clone(),
        }
    }
}

/// 計画の印。作るたびに違う値になる (写し [`Clone`] は、中身が同じなので同じ印)。
///
/// 同じ印の計画は、中身が同じ。印が違っても中身が同じことはある (エンジンは、そのとき中身を比べる)。
///
/// あとから作った計画の印ほど大きい (制御側は、送った計画かそれより新しいものが当たったことを、大小で確かめる)。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Stamp(u64);

/// 次の印。数えるだけで、待たない (ロックではない)。計画を作るのは制御側。
/// 0 は、どの計画のものでもない: まだ計画を読んでいないところの印 ([`crate::envelope::Cursor`])。
static NEXT_STAMP: AtomicU64 = AtomicU64::new(1);

impl Stamp {
    fn next() -> Self {
        Self(NEXT_STAMP.fetch_add(1, Ordering::Relaxed))
    }

    /// 数として (音声スレッドが、原子変数で書くため)。[`from_raw`](Self::from_raw) で戻る。
    #[must_use]
    pub const fn to_raw(self) -> u64 {
        self.0
    }

    #[must_use]
    pub const fn from_raw(raw: u64) -> Self {
        Self(raw)
    }
}

/// 中身を比べる (印は比べない: 同じ入力から 2 度作った計画は、等しい)。
impl PartialEq for RenderPlan {
    fn eq(&self, other: &Self) -> bool {
        let Self {
            stamp: _,
            generation,
            rate,
            time,
            transport,
            master_db,
            master_lanes,
            master_mods,
            mixed,
            master,
            master_layout,
            launches,
            rows,
            follow_seed,
            tracks,
            latency,
            // `tracks` と `master` から決まる。
            index: _,
            racks: _,
            lender: _,
        } = self;
        (
            generation,
            rate,
            time,
            transport,
            (master, master_layout, master_lanes, master_mods, mixed),
            (launches, rows, follow_seed),
            tracks,
            latency,
        ) == (
            &other.generation,
            &other.rate,
            &other.time,
            &other.transport,
            (
                &other.master,
                &other.master_layout,
                &other.master_lanes,
                &other.master_mods,
                &other.mixed,
            ),
            (&other.launches, &other.rows, &other.follow_seed),
            &other.tracks,
            &other.latency,
        ) && master_db.to_bits() == other.master_db.to_bits()
    }
}

impl RenderPlan {
    /// `project` を、`runtime` が鳴らしているもので鳴らす計画。`generation` は、`project` がどの文書のものか。
    ///
    /// `sample_rate` が対応する範囲の外なら、近いほうの端として扱う ([`crate::Engine::new`] と同じ)。
    #[must_use]
    pub fn new(
        generation: Generation,
        project: &Project,
        runtime: &Runtime,
        sample_rate: u32,
    ) -> Self {
        Self::with_samples(generation, project, runtime, &Samples::NONE, sample_rate)
    }

    /// [`new`](Self::new) と同じだが、サンプラーが `samples` の音を鳴らす。
    ///
    /// ワープの写しは、この計画が持つ。鳴らしたエンジンを先に捨てれば、すべて解放される (計画を先に捨てると、鳴っている写しは
    /// 置いていかれる: 音声スレッドに解放させない)。
    #[must_use]
    pub fn with_samples(
        generation: Generation,
        project: &Project,
        runtime: &Runtime,
        samples: &Samples,
        sample_rate: u32,
    ) -> Self {
        Self::alone(
            Planner::new(sample_rate),
            generation,
            project,
            (runtime, samples),
        )
    }

    /// [`with_samples`](Self::with_samples) を、途中で変わるテンポ `tempo` で ([`Planner::with_tempo`]。使うのはテストだけ)。
    #[doc(hidden)]
    #[must_use]
    pub fn with_tempo(
        tempo: Tempo,
        generation: Generation,
        project: &Project,
        (runtime, samples): (&Runtime, &Samples),
        sample_rate: u32,
    ) -> Self {
        let mut planner = Planner::new(sample_rate);
        planner.with_tempo(Some(tempo));
        Self::alone(planner, generation, project, (runtime, samples))
    }

    /// `planner` に 1 つだけ作らせて、写しごと持つ。
    fn alone(
        planner: Planner,
        generation: Generation,
        project: &Project,
        (runtime, samples): (&Runtime, &Samples),
    ) -> Self {
        let (planner, plan) = planner.begin(generation, project, (runtime, samples, None));
        Self {
            lender: Some(Arc::new(planner.lender)),
            ..plan
        }
    }

    /// この計画の印。前のブロックと同じ印なら、同じ計画。
    #[must_use]
    pub const fn stamp(&self) -> Stamp {
        self.stamp
    }

    /// どの文書の計画か。
    #[must_use]
    pub const fn generation(&self) -> Generation {
        self.generation
    }

    /// 何 Hz のエンジンのための計画か。違うレートのエンジンは、この計画を鳴らさない。
    #[must_use]
    pub const fn sample_rate(&self) -> SampleRate {
        self.rate
    }

    /// 曲のテンポと拍子。
    #[must_use]
    pub const fn time(&self) -> &SongTime {
        &self.time
    }

    /// トランスポートのぶん (再生しているか、世代、ループ、メトロノーム)。
    #[must_use]
    pub const fn transport(&self) -> &TransportPlan {
        &self.transport
    }

    /// 保存されたループを使わない計画にする (曲の書き出し)。
    pub(crate) fn without_loop(mut self) -> Self {
        self.transport.loop_range = None;
        self
    }

    /// 書き出し用の計画 (印は新しくなる): 曲の頭 (拍 0) から再生する。再生の状態のうち、停止・頭出し・カウントインは
    /// 捨てる (起動中のアプリの再生位置は、書き出しに影響しない)。メトロノームは、`click` のときだけ
    /// 入れる (プロジェクトの設定で切ってあっても、入れる)。
    #[must_use]
    pub fn for_export(mut self, click: bool) -> Self {
        self.stamp = Stamp::next();
        self.transport = TransportPlan {
            loop_range: self.transport.loop_range,
            click,
            click_gain: self.transport.click_gain,
            ..TransportPlan::PLAYING
        };
        // 行も、最後に起動したものを、はじめから。
        self.rows.requests = self.rows.requests.pop().into_iter().collect();
        for entry in &mut self.rows.requests {
            entry.quantize = LaunchQuantize::None;
            entry.seeks = 0;
        }
        // 鳴らすことになっているものだけを、はじめから鳴っていたものとして鳴らす (境界を待っていても、待たない)。
        for track in &mut self.tracks {
            let standing = track.standing;
            track
                .launches
                .retain(|entry| Some(entry.launch) == standing);
            for entry in &mut track.launches {
                entry.quantize = LaunchQuantize::None;
                entry.seeks = 0;
                // 起動したクリップが消えていて、移った先だけが鳴っているなら、移った先から始める。
                let moved = entry.moved.and_then(|clip| track.cells.find(clip));
                if let (Deed::Cancelled, Some(cell)) = (&entry.deed, moved) {
                    entry.deed = Deed::Start(Arc::clone(&cell.clip));
                }
            }
        }
        self
    }

    /// 続きの計画 (印は新しくなる): すべてのトラックを、当てたフレームで止める (`track-stop-now` と同じ)。曲の時計は進み続け、
    /// メトロノームの次の拍は鳴らない。ほかは何も変わらない。
    pub(crate) fn stopping(&self) -> Self {
        let mut own = self.clone();
        own.stamp = Stamp::next();
        own.transport.click = false;
        own.launches = self.launches.saturating_add(1);
        for track in &mut own.tracks {
            track.launches.push(PlannedLaunch {
                launch: own.launches,
                deed: Deed::Stop,
                quantize: LaunchQuantize::None,
                seeks: own.transport.seeks,
                pressed: None,
                moved: None,
            });
        }
        own
    }

    pub(crate) const fn rows(&self) -> &Rows {
        &self.rows
    }

    pub(crate) const fn master_db(&self) -> f32 {
        self.master_db
    }

    pub(crate) const fn master_lanes(&self) -> &TrackLanes {
        &self.master_lanes
    }

    /// マスターの LFO。
    pub(crate) const fn master_mods(&self) -> &TrackMods {
        &self.master_mods
    }

    /// 音量のほかに、マスターの値を動かすものがあるか。
    pub(crate) const fn master_moves(&self) -> bool {
        !(self.master_lanes.is_empty() && self.master_mods.is_empty())
    }

    /// 音がマスターの音量に着くまでの遅れ。
    pub(crate) const fn mixed_after(&self) -> u32 {
        self.mixed
    }

    /// 起動の依頼が指すクリップ (トラックの並び順、依頼の順)。
    pub fn clips(&self) -> impl Iterator<Item = &ClipPlan> {
        let launches = self.tracks.iter().flat_map(|track| &track.launches);
        launches.filter_map(|entry| match &entry.deed {
            Deed::Start(clip) => Some(&**clip),
            Deed::Stop | Deed::Return | Deed::Withdraw(_) | Deed::Cancelled | Deed::Cut => None,
        })
    }

    pub(crate) const fn launches(&self) -> u64 {
        self.launches
    }

    pub(crate) const fn follow_seed(&self) -> u32 {
        self.follow_seed
    }

    /// 音がマスターのチェーンを出るまでの遅れ (フレーム)。どのトラックの音も、起きるフレームから、これだけ遅れて出る。
    #[must_use]
    pub const fn latency_frames(&self) -> u32 {
        self.latency
    }

    pub(crate) const fn index(&self) -> &Index {
        &self.index
    }

    pub(crate) const fn racks(&self) -> &Racks {
        &self.racks
    }

    pub(crate) fn tracks(&self) -> &[TrackPlan] {
        &self.tracks
    }
}
