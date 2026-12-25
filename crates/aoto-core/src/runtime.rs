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
//! aoto_core::Runtime::default().reconcile(&[], &project);
//! ```

use serde::{Deserialize, Serialize};

use crate::command::{CommandError, RuntimeCommand};
use crate::ids::{ClipId, ClipRef, Revision, SceneRef, TrackId, TrackRef};
use crate::launch::{ClipOrigin, EmptySlots, LaunchMode, LaunchQuantize};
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
    /// 世代 `launch` の起動を取り下げる (toggle のクリップを、もう一度押した)。まだ待っていれば、待つのをやめるだけで、
    /// 鳴っているものは続く。もう鳴っていれば、止める。どちらになるかは、当てるエンジンが決める。
    Withdraw {
        #[cfg_attr(feature = "ts", ts(type = "number"))]
        launch: u64,
    },
    /// 鳴らすはずだったクリップが、プロジェクトからなくなった。待っていれば取り消し、鳴っていれば止まる。
    /// 消さずに印にする: 消すと、この依頼が置き換えた前の依頼が、生き返る。
    Cancelled,
    /// トラックそのもの (リターンとグループも) がなくなった。Undo で戻っても、前の音 (余韻も) は残らない。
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
    /// 鳴っている起動の世代と、クリップの頭。
    pub active: Option<(u64, ClipOrigin)>,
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
    /// 境界を待っているか、音声スレッドがまだ受け取っていない (まだ鳴っていない)。
    Queued,
    /// 鳴っている (音声スレッドが、そう報告している)。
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
    /// クリップの頭がある拍 (曲の上。ループを折り返したあとは、負にもなる)。まだ鳴っていなければ `null`。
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

    /// 鳴らすことになっている起動があるトラックと、そのクリップ (トラックの ID の小さい順)。
    ///
    /// 「鳴らすことになっているもの」で、「いま鳴っているもの」ではない (境界を待っているかもしれない)。
    /// いま鳴っているものは、エンジンの報告と合わせた [`slots`](Self::slots)。
    #[must_use]
    pub fn playing(&self) -> Vec<Playing> {
        let last_of_each = self.requests.chunk_by(|a, b| a.track == b.track);
        last_of_each
            .filter_map(|requests| playing_of(standing(requests)?))
            .collect()
    }

    /// トランスポートの状態 (再生しているか、命じた位置、世代)。
    #[must_use]
    pub fn transport(&self) -> &TransportState {
        &self.transport
    }

    /// `track` が鳴らすことになっている起動の世代。なければ `None`。取り消した依頼と、取り下げた起動は飛ばす:
    /// その前に鳴っていたものは、まだ鳴っている。
    #[must_use]
    pub fn launch_of(&self, track: TrackId) -> Option<u64> {
        Some(playing_of(standing(self.requests_of(track))?)?.launch)
    }

    /// `track` が鳴らすことになっているクリップの ID。なければ `None`。
    #[must_use]
    pub fn clip_of(&self, track: TrackId) -> Option<ClipId> {
        Some(playing_of(standing(self.requests_of(track))?)?.clip)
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
    /// クリップの起動の動き (toggle) は見ない: 指したものは、いつも鳴る。
    ///
    /// # Errors
    ///
    /// 指したトラック・シーン・クリップが `project` にないとき、スロットが空のとき。
    pub fn launching(project: &Project, launches: &[Launch]) -> Result<Self, CommandError> {
        let mut runtime = Self::default();
        for launch in launches {
            match *launch {
                Launch::Scene(scene) => {
                    runtime.apply(project, RuntimeCommand::SceneLaunch { scene })?;
                }
                Launch::Clip { track, scene } => {
                    let (track, clip) = project.clip(track, scene)?;
                    let revision = runtime.revision.next()?;
                    runtime.start(project, track, clip)?;
                    runtime.revision = revision;
                }
            }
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
                let id = project.clip_track(track)?.id;
                self.request(&[(id, LaunchAction::Stop, global)])?;
            }
            RuntimeCommand::TrackStopNow { track } => {
                let id = project.clip_track(track)?.id;
                self.request(&[(id, LaunchAction::Stop, LaunchQuantize::None)])?;
            }
            RuntimeCommand::SceneLaunch { scene } => {
                let index = project.scene_index(scene)?;
                let tracks = project.tracks.iter().filter(|track| track.role.has_clips());
                let row = tracks.filter_map(|track| {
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
                // クリップごとの境界が違えば、いちばん粗いものへ戻る。
                let coarsest = row.iter().map(|(_, _, quantize)| *quantize).max();
                self.transport.roll(coarsest.unwrap_or(global));
            }
            RuntimeCommand::ClipLaunch { track, scene } => {
                let (track, clip) = project.clip(track, scene)?;
                let on = self.launch_of(track.id);
                let on = on.filter(|_| self.clip_of(track.id) == Some(clip.id));
                match on {
                    // 曲が止まっていれば、鳴っているものはない: 押したクリップが始まる。
                    Some(launch)
                        if clip.launch.mode == LaunchMode::Toggle && self.transport.playing() =>
                    {
                        self.request(&[(
                            track.id,
                            LaunchAction::Withdraw { launch },
                            clip.launch.quantize.unwrap_or(global),
                        )])?;
                    }
                    _ => self.start(project, track, clip)?,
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

    /// `clip` を頭から鳴らす。曲が止まっていれば、動かす。
    fn start(&mut self, project: &Project, track: &Track, clip: &Clip) -> Result<(), CommandError> {
        let quantize = clip.launch.quantize.unwrap_or(project.launch.quantize);
        self.request(&[(track.id, LaunchAction::Start { clip: clip.id }, quantize)])?;
        self.transport.roll(quantize);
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
        // 待たない起動と停止は、それまでの依頼をすべて置き換える。取り下げは、ほかの依頼を残す。
        let replaces = |action, quantize| {
            when(quantize) == LaunchQuantize::None
                && !matches!(action, LaunchAction::Withdraw { .. })
        };
        let full = row.iter().find(|(track, action, quantize)| {
            !replaces(*action, *quantize) && self.requests_of(*track).len() >= MAX_PENDING_LAUNCHES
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
            let replaces = replaces(*action, *quantize);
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
            if replaces {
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

    /// プロジェクトが変わったあとに呼ぶ。`before` は、変わる前にあったトラック。もうないクリップを鳴らす依頼を取り消し、
    /// 消えたトラックの依頼を [`LaunchAction::Cut`] 1 つに替える。起動の依頼を足すことはないので、これで鳴り出すものはない。
    ///
    /// 消えたことは、1 度も起動していなくても記録する: リターンとグループは起動しないが、音 (余韻、遅れの線、メーター) は持つ。
    /// 前に消したときの記録が残っていても、新しい世代で書き直す: そのあいだに戻って、また鳴っていたかもしれない。
    pub(crate) fn reconcile(&mut self, before: &[TrackId], project: &Project) {
        let track_of = |id| project.tracks.iter().find(|track| track.id == id);
        let gone = before.iter().filter(|id| track_of(**id).is_none());
        let cut: Vec<TrackId> = gone.copied().collect();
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
                    && [
                        lane.active.map(|(launch, _)| launch),
                        lane.queued.map(|(launch, _)| launch),
                    ]
                    .contains(&Some(entry.launch))
            })
        };
        self.requests.retain(|entry| {
            if entry.launch <= report.applied {
                return held(entry) || is_last(entry) && here(entry.track);
            }
            // 受け取るものがなければ、消えたトラックの音も、どこにもない。
            if idle && entry.action == LaunchAction::Cut && !here(entry.track) {
                return false;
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
            let find = |launch: u64| {
                let entry = requests.iter().find(|entry| entry.launch == launch)?;
                (entry.action != LaunchAction::Cancelled).then_some(entry)
            };
            let active = lane.and_then(|lane| lane.active);
            let mut active = active.and_then(|(launch, origin)| Some((find(launch)?, origin)));
            let queued = lane.and_then(|lane| lane.queued);
            let mut queued =
                queued.and_then(|(launch, target)| Some((find(launch)?, Some(target))));
            for entry in requests
                .iter()
                .filter(|entry| entry.launch > report.applied)
            {
                match entry.action {
                    // 待たない依頼も、エンジンが受け取るまでは鳴っていない。
                    LaunchAction::Start { .. } | LaunchAction::Stop => queued = Some((entry, None)),
                    LaunchAction::Withdraw { launch } => {
                        if queued.is_some_and(|(waiting, _)| waiting.launch == launch) {
                            queued = None;
                        } else if active.is_some_and(|(playing, _)| playing.launch == launch) {
                            queued = Some((entry, None));
                        }
                    }
                    LaunchAction::Cancelled => queued = None,
                    LaunchAction::Cut => (active, queued) = (None, None),
                }
            }
            let clip_of = |entry: &LaunchRequest| match entry.action {
                LaunchAction::Start { clip } => track.clips.iter().flatten().find(|c| c.id == clip),
                LaunchAction::Stop
                | LaunchAction::Withdraw { .. }
                | LaunchAction::Cancelled
                | LaunchAction::Cut => None,
            };
            if let Some((entry, origin)) = active {
                let stop = queued.filter(|(entry, _)| {
                    matches!(
                        entry.action,
                        LaunchAction::Stop | LaunchAction::Withdraw { .. }
                    )
                });
                slots.extend(clip_of(entry).map(|clip| SlotState {
                    track: track.id,
                    clip: clip.id,
                    phase: if stop.is_some() {
                        SlotPhase::Stopping
                    } else {
                        SlotPhase::Playing
                    },
                    origin: Some(origin.to_f64()),
                    target: stop.and_then(|(_, target)| target).map(Beats::to_f64),
                    position: Some((song.to_f64() - origin.to_f64()).rem_euclid(clip.length_beats)),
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

/// 同じトラックの依頼 `requests` (古い順) のうち、最後に効くもの。取り消した依頼と、取り下げと、取り下げた起動は飛ばす:
/// その前に鳴っていたものは、まだ鳴っている。(取り下げた起動がもう鳴っていたなら、エンジンが当てたあとは、その前の依頼は
/// 残っていないので、何もないことになる。)
fn standing(requests: &[LaunchRequest]) -> Option<&LaunchRequest> {
    let withdrawn = |launch: u64| {
        let mut actions = requests.iter().map(|entry| entry.action);
        actions.any(|action| action == LaunchAction::Withdraw { launch })
    };
    requests.iter().rev().find(|entry| match entry.action {
        LaunchAction::Start { .. } => !withdrawn(entry.launch),
        LaunchAction::Stop | LaunchAction::Cut => true,
        LaunchAction::Withdraw { .. } | LaunchAction::Cancelled => false,
    })
}

/// 依頼が起動なら、それが鳴らすもの。
fn playing_of(request: &LaunchRequest) -> Option<Playing> {
    match request.action {
        LaunchAction::Start { clip } => Some(Playing {
            track: request.track,
            clip,
            launch: request.launch,
        }),
        LaunchAction::Stop
        | LaunchAction::Withdraw { .. }
        | LaunchAction::Cancelled
        | LaunchAction::Cut => None,
    }
}
