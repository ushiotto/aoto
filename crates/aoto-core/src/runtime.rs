//! 再生の状態。プロジェクト (文書) の外にあり、ファイルにも Undo の履歴にも入らない。
//!
//! 起動と停止の依頼 ([`LaunchRequest`]) と、トランスポートの状態 (再生しているか、命じた位置、
//! 開始・頭出し・起動の世代。[`crate::TransportState`]) を持つ。実際の再生位置と、いま何が鳴っているかは、音声エンジンが持つ。
//!
//! # 依頼は、受け取ったと分かるまで消さない
//!
//! 音声エンジンに届くのは、2 回のコールバックのあいだに通った状態のうち、最後の 1 つだけ。だから依頼は、
//! 「いま鳴っているもの」に上書きせず、トラックごとに順に並べて持つ。エンジンは、最後の 1 つを見るだけで、
//! まだ当てていない依頼 (世代が、当てた世代より大きいもの) を順に当てられる。
//! エンジンが何を当てたかは [`LaunchReport`] で返ってきて、用の済んだ依頼を [`crate::Session::settle_launches`] が消す。
//! 並びは、トラックごとに [`MAX_PENDING_LAUNCHES`] まで。超える依頼は断る。待たない依頼は、前の依頼をすべて置き換えるので、
//! 断られることはない。
//!
//! 変える手段は、プロジェクトと同じく [`crate::Session::dispatch`] だけ
//! ([`crate::CommandClass::Runtime`] のコマンド)。外からは読めるだけ。
//!
//! ```compile_fail,E0599
//! let mut session = aoto_core::Session::demo();
//! session.runtime_mut();
//! ```
//!
//! ```compile_fail,E0624
//! let project = aoto_core::Project::demo();
//! aoto_core::Runtime::default().reconcile(&project);
//! ```

use serde::{Deserialize, Serialize};

use crate::command::{CommandError, RuntimeCommand};
use crate::ids::{ClipId, ClipRef, Revision, SceneRef, TrackId, TrackRef};
use crate::launch::{EmptySlots, LaunchMode, LaunchQuantize};
use crate::project::{Clip, Project, Track};
use crate::time::Beats;
use crate::transport::TransportState;

/// エンジンがまだ受け取っていない起動・停止の、トラックごとの上限。
pub const MAX_PENDING_LAUNCHES: usize = 32;

/// 起動を求められているトラック 1 つと、そのクリップ ([`Runtime::playing`])。
///
/// シーンの番号ではなく ID で持つので、並びが変わっても同じクリップを指し続ける。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Playing {
    pub track: TrackId,
    pub clip: ClipId,
    /// 起動の世代 ([`LaunchRequest::launch`])。
    pub launch: u64,
}

/// 依頼 1 つの中身。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum LaunchAction {
    /// クリップを頭から鳴らす。
    Start { clip: ClipId },
    /// 止める。
    Stop,
    /// 鳴らすはずだったクリップが、プロジェクトからなくなった。待っていれば取り消し、鳴っていれば止まる。
    /// 消さずに印にする: 消すと、この依頼が置き換えた前の依頼が、生き返る。
    Cancelled,
    /// トラックそのものがなくなった。Undo で戻っても、前の音 (余韻も) は残らない。
    Cut,
}

/// 起動か停止の依頼 1 つ。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct LaunchRequest {
    pub track: TrackId,
    /// 起動の世代: 依頼のたびに大きくなる数 (シーンの起動では、行のすべてで同じ)。同じクリップを起動し直しても変わる。
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub launch: u64,
    pub action: LaunchAction,
    /// 待つ境界。`none` なら待たない (止まっているときの起動と停止も `none`)。
    pub quantize: LaunchQuantize,
    /// 依頼したときの、頭出しの世代 ([`TransportState::seeks`])。依頼と頭出しの、どちらが先だったかを見分ける。
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub seeks: u64,
}

/// エンジンが見ている、トラック 1 つの起動の状態。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LaneReport {
    pub track: TrackId,
    /// 鳴っている起動の世代と、クリップの頭がある拍。
    pub active: Option<(u64, Beats)>,
    /// 待っている依頼の世代と、起きる拍。
    pub queued: Option<(u64, Beats)>,
}

/// エンジンが、起動の依頼をどこまで当てたか。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct LaunchReport {
    /// 当てた依頼の世代の、いちばん大きいもの。
    pub applied: u64,
    pub lanes: Vec<LaneReport>,
}

/// スロットの状態。止まっているスロットは、並びに出ない。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum SlotPhase {
    /// 境界を待っている (まだ鳴っていない)。
    Queued,
    /// 鳴っている。
    Playing,
    /// 鳴っていて、次の境界で止まる。
    Stopping,
}

/// 止まっていないスロット 1 つ。鳴っているクリップを起動し直すと、`playing` と `queued` の 2 つが並ぶ。
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct SlotState {
    pub track: TrackId,
    pub clip: ClipId,
    pub phase: SlotPhase,
    /// クリップの頭がある拍 (曲の上)。まだ鳴っていないか、エンジンがまだ決めていなければ `null`。
    pub origin: Option<f64>,
    /// 始まるか止まる拍 (曲の上)。待っているものがないか、エンジンがまだ決めていなければ `null`。
    pub target: Option<f64>,
    /// クリップの中での再生位置 (拍)。鳴っていなければ `null`。
    pub position: Option<f64>,
}

/// 「これを鳴らす」という指定。セッションを変えずに、鳴らしたときの状態を作る ([`Runtime::launching`])。
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Launch {
    /// シーンの行をまるごと (`scene-launch` と同じ)。
    Scene(SceneRef),
    /// クリップ 1 つ (`clip-launch` と同じ)。
    Clip { track: TrackRef, scene: ClipRef },
}

/// 再生の状態。[`crate::Session`] がプロジェクトの隣に 1 つ持つ。
///
/// # プロジェクトとの関係
///
/// [`LaunchAction::Start`] が指すトラックとクリップは、必ずいまのプロジェクトにある (クリップはそのトラックのもの)。
/// プロジェクトが変わる (編集・Undo・Redo) たびに、いなくなったものを指す依頼は、取り消しの印に替わる。
/// プロジェクトが変わったことで、新しく鳴り出すことはない。
///
/// # revision
///
/// 成功した再生のコマンド (起動・停止) 1 つごとに 1 増える。プロジェクトの revision
/// ([`crate::Session::revision`]) とは別の数で、保存されない。開く・新規のたびに 0 に戻る。
///
/// 2 つに分けてあるのは、再生がプロジェクトを変えないことを、数でも言えるようにするため:
/// 起動しても、`--expected-revision` で編集しようとしていた人の前提は崩れないし、ファイルに書く数も変わらない。
/// 1 つの文書を見ているあいだ、どちらの数も減らない。2 つの表示のどちらが新しいかは、
/// 「プロジェクトの revision が大きいほう、同じなら再生の revision が大きいほう」で決まる。
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Runtime {
    revision: Revision,
    /// 起動と停止の依頼。トラックの ID の小さい順で、同じトラックでは古い順。
    requests: Vec<LaunchRequest>,
    /// 再生しているか、命じた位置、開始・頭出しの世代。
    transport: TransportState,
    /// これまでに配った起動の世代の、いちばん大きいもの。
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    launches: u64,
}

impl Runtime {
    /// 再生の revision。成功した起動・停止 1 つごとに 1 増える。
    #[must_use]
    pub fn revision(&self) -> Revision {
        self.revision
    }

    /// 起動と停止の依頼 (トラックの ID の小さい順。同じトラックでは古い順)。
    #[must_use]
    pub fn requests(&self) -> &[LaunchRequest] {
        &self.requests
    }

    /// `track` への依頼 (古い順)。
    #[must_use]
    pub fn requests_of(&self, track: TrackId) -> &[LaunchRequest] {
        let first = self.requests.partition_point(|entry| entry.track < track);
        let last = self.requests.partition_point(|entry| entry.track <= track);
        self.requests.get(first..last).unwrap_or_default()
    }

    /// これまでに配った起動の世代の、いちばん大きいもの。
    #[must_use]
    pub fn launches(&self) -> u64 {
        self.launches
    }

    /// 最後の依頼が起動であるトラックと、そのクリップ (トラックの ID の小さい順)。
    ///
    /// 「鳴らすことになっているもの」で、「いま鳴っているもの」ではない (境界を待っているかもしれない)。
    /// いま鳴っているものは、エンジンの報告と合わせた [`slots`](Self::slots)。
    #[must_use]
    pub fn playing(&self) -> Vec<Playing> {
        let last_of_each = self.requests.chunk_by(|a, b| a.track == b.track);
        last_of_each
            .filter_map(|requests| playing_of(requests.last()?))
            .collect()
    }

    /// トランスポートの状態 (再生しているか、命じた位置、世代)。
    #[must_use]
    pub fn transport(&self) -> &TransportState {
        &self.transport
    }

    /// `track` を最後に起動した世代。最後の依頼が起動でなければ `None`。
    #[must_use]
    pub fn launch_of(&self, track: TrackId) -> Option<u64> {
        Some(playing_of(self.requests_of(track).last()?)?.launch)
    }

    /// `track` が鳴らすことになっているクリップの ID。最後の依頼が起動でなければ `None`。
    #[must_use]
    pub fn clip_of(&self, track: TrackId) -> Option<ClipId> {
        Some(playing_of(self.requests_of(track).last()?)?.clip)
    }

    /// `track` が鳴らすことになっているクリップ。なければ `None`。
    #[must_use]
    pub fn playing_clip<'a>(&self, track: &'a Track) -> Option<&'a Clip> {
        let id = self.clip_of(track.id)?;
        track.clips.iter().flatten().find(|clip| clip.id == id)
    }

    /// `project` で、何も鳴っていない状態から `launches` を順に起動したときの再生の状態。
    ///
    /// 書き出し (`aoto render --scene 3`) のように、「これを鳴らしたらどう聞こえるか」を、
    /// セッションの再生を変えずに作るためのもの。セッションの再生を変えるのは [`crate::Session::dispatch`] だけ。
    ///
    /// # Errors
    ///
    /// 指したトラック・シーン・クリップが `project` にないとき、スロットが空のとき。
    pub fn launching(project: &Project, launches: &[Launch]) -> Result<Self, CommandError> {
        let mut runtime = Self::default();
        for launch in launches {
            let command = match *launch {
                Launch::Scene(scene) => RuntimeCommand::SceneLaunch { scene },
                Launch::Clip { track, scene } => RuntimeCommand::ClipLaunch { track, scene },
            };
            runtime.apply(project, command)?;
        }
        Ok(runtime)
    }

    /// 再生のコマンドを適用する。失敗したら何も変えない。
    pub(crate) fn apply(
        &mut self,
        project: &Project,
        command: RuntimeCommand,
    ) -> Result<(), CommandError> {
        let revision = self.revision.next()?;
        let global = project.launch.quantize;
        match command {
            RuntimeCommand::TrackStop { track } => {
                let id = project.track(track)?.id;
                self.request(&[(id, LaunchAction::Stop, global)])?;
            }
            RuntimeCommand::TrackStopNow { track } => {
                let id = project.track(track)?.id;
                self.request(&[(id, LaunchAction::Stop, LaunchQuantize::None)])?;
            }
            RuntimeCommand::SceneLaunch { scene } => {
                let index = project.scene_index(scene)?;
                let row = project.tracks.iter().filter_map(|track| {
                    let clip = track.clips.get(index).and_then(Option::as_ref);
                    match (clip, project.launch.empty_slots) {
                        (Some(clip), _) => Some((
                            track.id,
                            LaunchAction::Start { clip: clip.id },
                            clip.launch.quantize.unwrap_or(global),
                        )),
                        (None, EmptySlots::Stop) => Some((track.id, LaunchAction::Stop, global)),
                        (None, EmptySlots::Leave) => None,
                    }
                });
                let row: Vec<_> = row.collect();
                self.request(&row)?;
                self.transport.roll();
            }
            RuntimeCommand::ClipLaunch { track, scene } => {
                let (track, clip) = project.clip(track, scene)?;
                let start = LaunchAction::Start { clip: clip.id };
                // 取り消された依頼は飛ばす: その前に鳴っていたものは、まだ鳴っている。
                let last = self.requests_of(track.id).iter().rev();
                let mut last = last.filter(|entry| entry.action != LaunchAction::Cancelled);
                let on = last.next().is_some_and(|entry| entry.action == start);
                if on && clip.launch.mode == LaunchMode::Toggle {
                    self.request(&[(
                        track.id,
                        LaunchAction::Stop,
                        clip.launch.quantize.unwrap_or(global),
                    )])?;
                } else {
                    let quantize = clip.launch.quantize.unwrap_or(global);
                    self.request(&[(track.id, start, quantize)])?;
                    self.transport.roll();
                }
            }
            RuntimeCommand::TransportToggle if self.transport.playing() => self.transport.stop(),
            RuntimeCommand::TransportStart | RuntimeCommand::TransportToggle => {
                self.transport
                    .start(project.transport.metronome.count_in_bars > 0);
            }
            RuntimeCommand::TransportStop => self.transport.stop(),
            RuntimeCommand::TransportSeek { position } => {
                let position = position.resolve(project.transport.time_signature)?;
                self.transport.seek(position);
            }
        }
        self.revision = revision;
        Ok(())
    }

    /// 依頼を並びに足す。どれも同じ世代。1 つでも断るなら、何も足さない。
    /// 曲が止まっていれば、境界は来ないので、待たない依頼になる。
    fn request(
        &mut self,
        row: &[(TrackId, LaunchAction, LaunchQuantize)],
    ) -> Result<(), CommandError> {
        let rolling = self.transport.playing();
        let when = |quantize| {
            if rolling {
                quantize
            } else {
                LaunchQuantize::None
            }
        };
        let full = row.iter().find(|(track, _, quantize)| {
            when(*quantize) != LaunchQuantize::None
                && self.requests_of(*track).len() >= MAX_PENDING_LAUNCHES
        });
        if let Some((track, _, _)) = full {
            return Err(CommandError::TooManyLaunches {
                track: *track,
                limit: MAX_PENDING_LAUNCHES,
            });
        }
        let launch = self.launches.saturating_add(1);
        self.launches = launch;
        for (track, action, quantize) in row {
            let quantize = when(*quantize);
            let last = self.requests_of(*track).last();
            // 止まっているか、同じ止まり方を待っているトラックを、もう一度止めない。
            let idle = last.is_none_or(|last| {
                last.action == LaunchAction::Cut
                    || last.action == LaunchAction::Stop
                        && [LaunchQuantize::None, quantize].contains(&last.quantize)
            });
            if *action == LaunchAction::Stop && idle {
                continue;
            }
            if quantize == LaunchQuantize::None {
                self.requests
                    .retain(|entry| entry.track != *track || entry.action == LaunchAction::Cut);
            }
            self.insert(LaunchRequest {
                track: *track,
                launch,
                action: *action,
                quantize,
                seeks: self.transport.seeks(),
            });
        }
        Ok(())
    }

    /// `request` を、そのトラックの並びの最後に入れる。
    fn insert(&mut self, request: LaunchRequest) {
        let end = self
            .requests
            .partition_point(|entry| entry.track <= request.track);
        self.requests.insert(end, request);
    }

    /// プロジェクトが変わったあとに呼ぶ。もうないクリップを鳴らす依頼を取り消し、もうないトラックの依頼を [`LaunchAction::Cut`]
    /// 1 つに替える。起動の依頼を足すことはないので、これで鳴り出すものはない。
    pub(crate) fn reconcile(&mut self, project: &Project) {
        let track_of = |id| project.tracks.iter().find(|track| track.id == id);
        let gone = |entry: &LaunchRequest| track_of(entry.track).is_none();
        let mut cut: Vec<TrackId> = self
            .requests
            .chunk_by(|a, b| a.track == b.track)
            .filter_map(|requests| requests.last())
            .filter(|last| gone(last) && last.action != LaunchAction::Cut)
            .map(|last| last.track)
            .collect();
        cut.dedup();
        self.requests.retain(|entry| !cut.contains(&entry.track));
        if !cut.is_empty() {
            self.launches = self.launches.saturating_add(1);
        }
        for track in cut {
            self.insert(LaunchRequest {
                track,
                launch: self.launches,
                action: LaunchAction::Cut,
                quantize: LaunchQuantize::None,
                seeks: self.transport.seeks(),
            });
        }
        for entry in &mut self.requests {
            let LaunchAction::Start { clip } = entry.action else {
                continue;
            };
            let here = track_of(entry.track);
            if !here.is_some_and(|track| track.clips.iter().flatten().any(|c| c.id == clip)) {
                entry.action = LaunchAction::Cancelled;
            }
        }
    }

    /// エンジンの報告にしたがって、用の済んだ依頼を消す。当て終わっていて、鳴っても待ってもいないものだけを消すので、
    /// 何を鳴らすかは変わらない (だから revision も変わらない)。
    ///
    /// いまあるトラックの最後の依頼は、用が済んでも残す: 1 度でも鳴らしたトラックだと分かるように
    /// (余韻が鳴っているうちにトラックが消えたら、[`LaunchAction::Cut`] に替える)。
    ///
    /// `idle` は、受け取るエンジンがいまは無い (音声の流れが開いていない) とき。途中の依頼を受け取るものがないので、
    /// 置き換えられた依頼も消せる。
    pub(crate) fn settle(&mut self, project: &Project, report: &LaunchReport, idle: bool) {
        let here = |id| project.tracks.iter().any(|track| track.id == id);
        let last: Vec<(TrackId, u64)> = self
            .requests
            .chunk_by(|a, b| a.track == b.track)
            .filter_map(|requests| requests.last().map(|last| (last.track, last.launch)))
            .collect();
        let is_last = |entry: &LaunchRequest| last.contains(&(entry.track, entry.launch));
        let held = |entry: &LaunchRequest| {
            report.lanes.iter().any(|lane| {
                lane.track == entry.track
                    && [lane.active, lane.queued]
                        .into_iter()
                        .flatten()
                        .any(|(launch, _)| launch == entry.launch)
            })
        };
        self.requests.retain(|entry| {
            if entry.launch <= report.applied {
                return held(entry) || is_last(entry) && here(entry.track);
            }
            // 受け取るものがなければ、待っている依頼は、同じトラックのあとの依頼に置き換えられる。
            !idle || entry.quantize == LaunchQuantize::None || is_last(entry)
        });
    }

    /// 止まっていないスロット。エンジンの報告 (何が鳴り、何が待っているか) に、まだ当たっていない依頼を順に重ねたもの。
    /// `song` は、いまの再生位置。
    #[must_use]
    pub fn slots(&self, project: &Project, report: &LaunchReport, song: Beats) -> Vec<SlotState> {
        let mut slots = Vec::new();
        for track in &project.tracks {
            let requests = self.requests_of(track.id);
            let lane = report.lanes.iter().find(|lane| lane.track == track.id);
            let find = |held: (u64, Beats)| {
                let entry = requests.iter().find(|entry| entry.launch == held.0)?;
                (entry.action != LaunchAction::Cancelled).then_some((entry, Some(held.1)))
            };
            let mut active = lane.and_then(|lane| lane.active).and_then(find);
            let mut queued = lane.and_then(|lane| lane.queued).and_then(find);
            for entry in requests
                .iter()
                .filter(|entry| entry.launch > report.applied)
            {
                if entry.quantize == LaunchQuantize::None {
                    (active, queued) = (Some((entry, None)), None);
                } else {
                    queued = Some((entry, None));
                }
            }
            let clip_of = |entry: &LaunchRequest| match entry.action {
                LaunchAction::Start { clip } => track.clips.iter().flatten().find(|c| c.id == clip),
                LaunchAction::Stop | LaunchAction::Cancelled | LaunchAction::Cut => None,
            };
            if let Some((entry, origin)) = active {
                let stop = queued.filter(|(entry, _)| entry.action == LaunchAction::Stop);
                slots.extend(clip_of(entry).map(|clip| SlotState {
                    track: track.id,
                    clip: clip.id,
                    phase: if stop.is_some() {
                        SlotPhase::Stopping
                    } else {
                        SlotPhase::Playing
                    },
                    origin: origin.map(Beats::to_f64),
                    target: stop.and_then(|(_, target)| target).map(Beats::to_f64),
                    position: origin.map(|origin| {
                        (song.to_f64() - origin.to_f64()).rem_euclid(clip.length_beats)
                    }),
                }));
            }
            if let Some((entry, target)) = queued {
                slots.extend(clip_of(entry).map(|clip| SlotState {
                    track: track.id,
                    clip: clip.id,
                    phase: SlotPhase::Queued,
                    origin: None,
                    target: target.map(Beats::to_f64),
                    position: None,
                }));
            }
        }
        slots
    }
}

/// 依頼が起動なら、それが鳴らすもの。
fn playing_of(request: &LaunchRequest) -> Option<Playing> {
    match request.action {
        LaunchAction::Start { clip } => Some(Playing {
            track: request.track,
            clip,
            launch: request.launch,
        }),
        LaunchAction::Stop | LaunchAction::Cancelled | LaunchAction::Cut => None,
    }
}
