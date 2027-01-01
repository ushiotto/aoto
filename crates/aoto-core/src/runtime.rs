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
//! # フォローアクションには、あとからついていく
//!
//! 起動したクリップが、自分で次のクリップへ移る ([`crate::follow`])。いつ、どこへ移るかを決めるのはエンジンで、起動の世代は変わらない:
//! 依頼 1 つが「その起動から始まった演奏」を表す。エンジンが先に進み、制御側は、報告を受け取ったところで依頼に書き写す
//! ([`LaunchRequest::moved`])。報告が遅れても、音は変わらない。
//!
//! 逆向きに、エンジンが先に進んでいても伝わるように、2 つのことを、制御側が消えない形で持つ:
//!
//! - **移りうる起動か** ([`LaunchRequest::follows`])。1 度でも、そのトラックにフォローアクションがあれば真のまま。計画は、真のトラックの
//!   クリップをすべて持つ: 設定を消した計画が、もう移っていたクリップを知らずに消音することはない。
//! - **消えて戻ったクリップ** ([`Runtime::returned_at`])。消して戻すあいだに 1 つも計画が届かなくても、そのとき鳴っていたなら止まる。
//! - **録音の対象から外したトラック** ([`Runtime::disarmed_at`])。外して入れ直すあいだに 1 つも計画が届かなくても、弾いていた音は離れる。
//!
//! # 行のフォローアクション
//!
//! 起動した行 ([`crate::SceneFollow`]) の時計も、エンジンが 1 つ持つ。行の起動は、トラックごとの依頼のほかに、行の依頼
//! ([`RowRequest`]) も 1 つ作る。行が移ると、エンジンは、何も頼まれていないトラックでもクリップを始め、頼まれていたトラックも止める。
//! 制御側は、報告を受け取ったところで、トラックごとの依頼を、エンジンのしたことに合わせる ([`Runtime::settled`])。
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
//! aoto_core::Runtime::default().reconcile(&project, &project);
//! ```

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::command::{CommandError, RuntimeCommand};
use crate::ids::{ClipId, ClipRef, DeviceId, Host, Revision, SceneId, SceneRef, TrackId, TrackRef};
use crate::launch::{ClipOrigin, EmptySlots, LaunchMode, LaunchQuantize};
use crate::overrides::{self, Hand, Override, ResumeScope, Sounding};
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
    /// 曲に戻す: 曲の配置を、いまの位置から鳴らす。もう曲を鳴らしていれば、鳴っているものは続き、手の上書きだけが終わる。
    Return,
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
    /// この起動は、フォローアクションで別のクリップへ移りうるか。1 度でも真になれば、そのまま。
    pub follows: bool,
    /// フォローアクションが移した先のクリップ (最後に受け取った報告のもの)。まだ移っていなければ `null`。
    pub moved: Option<ClipId>,
    /// パッドで押したなら、押した時刻 (ホストの時計、ナノ秒)。境界を少し過ぎて押したものも、その境界に数えるためのもの
    /// (`aoto_engine::launch`)。画面と CLI の依頼では `None`。起きるときにだけ要るので、見せない。
    #[serde(skip)]
    pub pressed: Option<u64>,
}

/// 行の起動の依頼 1 つ。エンジンが当てるまで残る。並びは、待たないもの、待つもの、終わりの印 (`ends`) が、多くて 1 つずつ:
/// あとの依頼は、前の待つ依頼を置き換え、待たない依頼は、すべてを置き換える。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RowRequest {
    /// 起動の世代。同じ起動の、トラックごとの依頼と同じ。
    pub launch: u64,
    /// 起動したシーン。なくなったら `None`: 消さずに印にするのは、[`LaunchAction::Cancelled`] と同じわけ。
    pub scene: Option<SceneId>,
    /// 行の起動ではなく、「ここで、起動したものが 1 つも鳴らなくなった」という印: 進んでいた行は、ここで終わる。エンジンは自分でも
    /// 気づくが、すぐあとに別のクリップを起動すると、止めたところの計画は届かないことがある。
    pub ends: bool,
    /// 行の時計の頭になる境界 (曲の設定。クリップごとの境界は見ない)。
    pub quantize: LaunchQuantize,
    /// 依頼したときの、頭出しの世代。
    pub seeks: u64,
    /// パッドで押した時刻 ([`LaunchRequest::pressed`])。
    pub pressed: Option<u64>,
}

/// 進んでいる行。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ActiveRow {
    pub launch: u64,
    /// いまのシーン (フォローアクションで移っていれば、移った先)。
    pub scene: SceneId,
    /// 行の頭。
    pub origin: ClipOrigin,
    /// 次のフォローアクションが起きる、頭からの長さ。
    pub next: Option<Beats>,
    /// フォローアクションが、もう 1 度でも起きているか。
    pub stepped: bool,
}

/// エンジンが見ている、起動した行。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct RowReport {
    pub active: Option<ActiveRow>,
    /// 待っている行の依頼の世代と、起きる拍。
    pub queued: Option<(u64, Beats)>,
}

/// 進んでいる行か、待っている行。
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct RowState {
    pub scene: SceneId,
    /// `queued` か `playing`。
    pub phase: SlotPhase,
    /// 行の頭がある拍 (曲の上)。まだ始まっていなければ `null`。
    pub origin: Option<f64>,
    /// 待っている行が始まる拍か、進んでいる行の次のフォローアクションの拍。なければ `null`。
    pub target: Option<f64>,
}

/// フォローアクションの種の、はじめの値。
pub const DEFAULT_FOLLOW_SEED: u32 = 0;

/// 鳴っている起動。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ActiveReport {
    /// 起動の世代。
    pub launch: u64,
    /// 鳴っているクリップの頭。
    pub origin: ClipOrigin,
    /// 小節を数える拍子のある、曲の拍 (始まったところ。折り返しても動かない)。
    pub counted: Beats,
    /// フォローアクションが移した先のクリップ。移っていなければ、依頼のクリップが鳴っている。
    pub moved: Option<ClipId>,
}

/// エンジンが見ている、トラック 1 つの起動の状態。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LaneReport {
    pub track: TrackId,
    /// 鳴っている起動。
    pub active: Option<ActiveReport>,
    /// 曲を鳴らしているなら、その世代: 曲に戻した依頼のもの。開いてから 1 度も離れていなければ 0。`active` があれば `None` で、
    /// どちらも `None` なら、止めてある。
    pub song: Option<u64>,
    /// 待っている依頼の世代と、起きる拍。
    pub queued: Option<(u64, Beats)>,
}

/// エンジンが、起動の依頼をどこまで当てたか。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct LaunchReport {
    /// 当てた依頼の世代の、いちばん大きいもの。
    pub applied: u64,
    pub lanes: Vec<LaneReport>,
    pub row: RowReport,
}

impl LaunchReport {
    /// `track` が曲を鳴らしているなら、その世代 ([`LaneReport::song`])。報告にないトラックは、曲を離れたことがない。
    #[must_use]
    pub fn song_on(&self, track: TrackId) -> Option<u64> {
        let lane = self.lanes.iter().find(|lane| lane.track == track);
        lane.map_or(Some(0), |lane| lane.song)
    }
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

/// トラックの音の出所の種類。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum SourceKind {
    /// 曲の配置。
    Song,
    /// 起動したクリップ。
    Session,
    /// 止めてある。
    Stopped,
}

/// トラック 1 つの、音の出所と、待っているもの。
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct TrackSource {
    pub track: TrackId,
    pub source: SourceKind,
    /// 待っている依頼が起きたあとの出所。何も待っていなければ `null`。
    pub next: Option<SourceKind>,
    /// それが起きる拍 (曲の上)。エンジンがまだ決めていなければ `null`。
    pub target: Option<f64>,
}

/// トラック 1 つの、エンジンの報告に、まだ当たっていない依頼を重ねたもの ([`Runtime::course`])。
struct Course<'a> {
    /// 鳴っている起動の、クリップと報告。
    active: Option<(ClipId, ActiveReport)>,
    /// 起動が鳴っていないとき、曲を鳴らしているか (でなければ、止めてある)。
    in_song: bool,
    /// 待っている依頼と、起きる拍。
    queued: Option<(&'a LaunchRequest, Option<Beats>)>,
}

/// 「これを鳴らす」という指定。セッションを変えずに、鳴らしたときの状態を作る ([`Runtime::launching`])。
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Launch {
    /// シーンの行をまるごと (`scene-launch` と同じ)。
    Scene(SceneRef),
    /// クリップ 1 つ (`clip-launch` と同じ)。
    Clip { track: TrackRef, scene: ClipRef },
}

/// プロジェクトを変える前にあったもの ([`Before::of`])。
pub(crate) struct Before {
    /// すべてのトラック。
    tracks: Vec<TrackId>,
    /// 録音の対象のトラック。
    armed: Vec<TrackId>,
    /// すべてのクリップ。
    clips: BTreeSet<(TrackId, ClipId)>,
    /// すべてのデバイス。
    devices: BTreeSet<DeviceId>,
    /// すべてのシーン。
    scenes: BTreeSet<SceneId>,
    /// 次に配る ID。これより小さい ID が現れたら、前にもあったもの。
    next_id: u64,
}

impl Before {
    /// プロジェクトを変える前に控えて、[`Runtime::reconcile`] に渡すもの。
    pub(crate) fn of(project: &Project, next_id: u64) -> Self {
        Self {
            next_id,
            tracks: project.tracks.iter().map(|track| track.id).collect(),
            armed: armed_of(project).collect(),
            clips: clips_of(project).collect(),
            devices: devices_of(project).collect(),
            scenes: project.scenes.iter().map(|scene| scene.id).collect(),
        }
    }
}

/// 弾いた音の行き先のトラック。
fn armed_of(project: &Project) -> impl Iterator<Item = TrackId> + '_ {
    let armed = project.tracks.iter().filter(|track| track.plays_notes());
    armed.map(|track| track.id)
}

fn devices_of(project: &Project) -> impl Iterator<Item = DeviceId> + '_ {
    let devices = project.chains().flat_map(|(_, chain)| chain);
    devices.map(|device| device.id)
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
    /// フォローアクションの選び方の種 ([`crate::follow::draw`])。
    follow_seed: u32,
    /// 手で上書きしたエンベロープ ([`crate::Override`])。画面と CLI には、鳴っているスロットと一緒に、再生位置の知らせで見せる
    /// ([`overrides_as_of`](Self::overrides_as_of))。
    #[serde(skip)]
    overrides: Vec<Override>,
    /// つまみの動きを、鳴っているクリップのエンベロープに書くか。別の文書では、また書かない。
    #[serde(skip)]
    writing: bool,
    /// 終わった起動の上書き。先ごとに、最後の 1 つ。その起動の音が、まだトラックの中を通っているかもしれない ([`hands`](Self::hands))。
    #[serde(skip)]
    faded: Vec<Override>,
    /// トラックごとに、いま鳴っているもの (最後の報告から)。手が触った値を、どの起動が動かしていたかを決める。
    #[serde(skip)]
    sounding: Vec<Sounding>,
    /// 最後の報告にあるトラックが、曲を鳴らしているなら、その世代 ([`LaneReport::song`])。ここにないトラックは、曲を離れたことがない。
    #[serde(skip)]
    songs: BTreeMap<TrackId, Option<u64>>,
    /// 1 度消えて、いまは戻っているクリップと、戻ったときの世代 (起動の依頼と同じ並びの数)。移りうる起動
    /// ([`LaunchRequest::follows`]) があるトラックの、いまあるクリップだけを、エンジンがその世代に届くまで持つ:
    /// 何度消しても、いまのクリップの数より多くならない。画面にも CLI にも見せない。
    #[serde(skip)]
    returned: BTreeMap<ClipId, u64>,
    /// 行の起動の依頼 ([`RowRequest`])。
    #[serde(skip)]
    rows: Vec<RowRequest>,
    /// 最後の報告の、進んでいる行。
    #[serde(skip)]
    row: Option<ActiveRow>,
    /// 行が移りうるか。1 度でもシーンにフォローアクションがあれば、行が終わるまで真のまま。
    #[serde(skip)]
    row_follows: bool,
    /// 行が進んでいるあいだに、1 度消えて戻ったシーンと、戻ったときの世代 (`returned` と同じ)。
    #[serde(skip)]
    returned_scenes: BTreeMap<SceneId, u64>,
    /// 録音の対象から外れたトラックと、最後に外れたときの世代 (起動の依頼と同じ並びの数)。いまは入れ直してあっても覚えていて、
    /// `returned` と同じく、いまあるトラックだけを、エンジンがその世代に届くまで持つ。
    #[serde(skip)]
    disarmed: BTreeMap<TrackId, u64>,
    /// 1 度消えて、Undo や Redo で戻ったデバイスと、何番めに戻ったか。いまあるデバイスだけを持つ。
    /// 同じ ID でも、消えて戻ったものは別のもの: エンジンは、消えたことを知らなくても、前の音を引き継がない。
    /// 画面にも CLI にも見せない。
    #[serde(skip)]
    arrived: BTreeMap<DeviceId, u64>,
    /// `arrived` に付けた番号の、いちばん大きいもの。
    #[serde(skip)]
    arrivals: u64,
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

    /// フォローアクションの選び方の種。
    #[must_use]
    pub fn follow_seed(&self) -> u32 {
        self.follow_seed
    }

    /// 手で上書きしたエンベロープ。終わった起動のものが、次に何かを頼まれるまで残っていることがある (世代で見分ける)。
    #[must_use]
    pub fn overrides(&self) -> &[Override] {
        &self.overrides
    }

    /// エンジンに渡す上書き。終わった起動のものも、先ごとに最後の 1 つを入れる: 値は、音と同じだけ遅れて読むので、終わったあとも、
    /// その起動のところがまだ読まれる。
    pub fn hands(&self) -> impl Iterator<Item = &Override> {
        self.overrides.iter().chain(&self.faded)
    }

    /// エンジンが報告 `report` のところまで進んだとき、まだ続いている上書き。
    #[must_use]
    pub fn overrides_as_of(&self, report: &LaunchReport) -> Vec<Override> {
        let mut overrides = self.overrides.clone();
        overrides::settle(&mut overrides, report);
        overrides
    }

    /// つまみの動きを、鳴っているクリップのエンベロープに書くか ([`crate::Command::EnvelopeArm`])。
    #[must_use]
    pub fn is_writing(&self) -> bool {
        self.writing
    }

    /// `track` でいま鳴っているもの (最後に受け取った報告から。曲が止まっていても残る)。
    #[must_use]
    pub fn sounding_on(&self, track: TrackId) -> Option<Sounding> {
        let mut sounding = self.sounding.iter();
        sounding.find(|own| own.track == track).copied()
    }

    /// 手が `hands` を動かした ([`crate::overrides`])。曲が止まっていれば、動かしているのは、曲の線だけ。
    pub(crate) fn take_over(&mut self, project: &Project, hands: &[Hand]) {
        let song = |track| self.songs.get(&track).copied().unwrap_or(Some(0));
        let (sounding, rolling) = (&self.sounding, self.transport.playing());
        overrides::take_over(&mut self.overrides, sounding, song, project, hands, rolling);
    }

    /// `clip` が 1 度消えて戻ったときの世代 (戻っていないか、エンジンがもう知っていれば 0)。当てた世代がこれより小さい
    /// エンジンで `clip` が鳴っているなら、それは消える前に移った先で、もう鳴ってはいけない。
    #[must_use]
    pub fn returned_at(&self, clip: ClipId) -> u64 {
        self.returned.get(&clip).copied().unwrap_or(0)
    }

    /// 行の起動の依頼 (古い順)。
    #[must_use]
    pub fn rows(&self) -> &[RowRequest] {
        &self.rows
    }

    /// 起動した行が、進んでいるか、待っているか。
    #[must_use]
    pub fn has_row(&self) -> bool {
        self.row.is_some() || !self.rows.is_empty()
    }

    /// 行がフォローアクションで移りうるか。真なら、どのトラックのクリップへも移りうる。
    #[must_use]
    pub fn row_follows(&self) -> bool {
        self.row_follows
    }

    /// `scene` が 1 度消えて戻ったときの世代 ([`returned_at`](Self::returned_at) と同じ)。
    #[must_use]
    pub fn scene_returned_at(&self, scene: SceneId) -> u64 {
        self.returned_scenes.get(&scene).copied().unwrap_or(0)
    }

    /// 進んでいる行と、待っている行。まだ当たっていない依頼も重ねる。曲が止まっていても残る。
    #[must_use]
    pub fn row_states(&self, project: &Project, report: &LaunchReport) -> Vec<RowState> {
        let here = |id| project.scenes.iter().any(|scene| scene.id == id);
        let after = |origin: ClipOrigin, by: Beats| origin.to_f64() + by.to_f64();
        let active = report.row.active.filter(|own| here(own.scene));
        let active = active.map(|own| RowState {
            scene: own.scene,
            phase: SlotPhase::Playing,
            origin: Some(own.origin.to_f64()),
            target: own.next.map(|next| after(own.origin, next)),
        });
        let queued = report.row.queued;
        let waits = |own: &&RowRequest| {
            own.launch > report.applied || queued.is_some_and(|(launch, _)| launch == own.launch)
        };
        let waiting = self.rows.iter().rfind(|own| waits(own) && !own.ends);
        let waiting = waiting.and_then(|own| {
            let beat = queued.filter(|(launch, _)| *launch == own.launch);
            Some(RowState {
                scene: own.scene?,
                phase: SlotPhase::Queued,
                origin: None,
                target: beat.map(|(_, beat)| beat.to_f64()),
            })
        });
        active.into_iter().chain(waiting).collect()
    }

    /// `track` が最後に録音の対象から外れたときの世代 (外れていないか、エンジンがもう知っていれば 0)。当てた世代がこれより小さい
    /// エンジンは、いまの計画で録音の対象であっても、弾いて鳴っている音を離す。
    #[must_use]
    pub fn disarmed_at(&self, track: TrackId) -> u64 {
        self.disarmed.get(&track).copied().unwrap_or(0)
    }

    /// `device` が戻った番号 (1 度も消えていなければ 0)。消えて戻ると、必ず違う数になる。戻らないかぎり、変わらない。
    #[must_use]
    pub fn arrived_at(&self, device: DeviceId) -> u64 {
        self.arrived.get(&device).copied().unwrap_or(0)
    }

    /// 種を `seed` にしたもの (書き出しが使う。セッションの種を変えるのは [`crate::Command::FollowSetSeed`])。
    #[must_use]
    pub fn with_follow_seed(mut self, seed: u32) -> Self {
        self.follow_seed = seed;
        self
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
                    runtime.apply(project, RuntimeCommand::SceneLaunch { scene }, None)?;
                }
                Launch::Clip { track, scene } => {
                    let (track, clip) = project.slot_clip(track, scene)?;
                    let revision = runtime.revision.next()?;
                    runtime.start(project, track, clip, None)?;
                    runtime.mark_followers(project);
                    runtime.revision = revision;
                }
            }
        }
        Ok(runtime)
    }

    /// 再生のコマンドを適用する。失敗したら何も変えない。`pressed` は、パッドで押した時刻 ([`LaunchRequest::pressed`])。
    pub(crate) fn apply(
        &mut self,
        project: &Project,
        command: RuntimeCommand,
        pressed: Option<u64>,
    ) -> Result<(), CommandError> {
        let revision = self.revision.next()?;
        let global = project.launch.quantize;
        match command {
            RuntimeCommand::TrackStop { track } => {
                let id = project.clip_track(track)?.id;
                self.request(&[(id, LaunchAction::Stop, global)], pressed)?;
            }
            RuntimeCommand::TrackStopNow { track } => {
                let id = project.clip_track(track)?.id;
                self.request(&[(id, LaunchAction::Stop, LaunchQuantize::None)], pressed)?;
            }
            RuntimeCommand::ArrangeReturn { track, now } => {
                let tracks = if let Some(track) = track {
                    vec![project.clip_track(track)?.id]
                } else {
                    let all = project.tracks.iter().filter(|own| own.role.has_clips());
                    all.map(|own| own.id).collect()
                };
                let quantize = if now { LaunchQuantize::None } else { global };
                let row = tracks
                    .iter()
                    .map(|id| (*id, LaunchAction::Return, quantize));
                self.request(&row.collect::<Vec<_>>(), pressed)?;
                if track.is_none() {
                    // 曲から離れないトラックには、頼むことがない: 手だけを放す。
                    let stays = |own: &&Track| !own.role.has_clips();
                    let stay = project.tracks.iter().filter(stays);
                    let stay: Vec<TrackId> = stay.map(|own| own.id).collect();
                    self.give_back(|own| {
                        own.track.track().is_none_or(|track| stay.contains(&track))
                    });
                }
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
                self.request(&row, pressed)?;
                let own = project.scenes.get(index).map(|own| own.id);
                self.ask_row(own, global, pressed);
                // クリップごとの境界が違えば、いちばん粗いものへ戻る。
                let coarsest = row.iter().map(|(_, _, quantize)| *quantize).max();
                self.transport.roll(coarsest.unwrap_or(global));
            }
            RuntimeCommand::ClipLaunch { track, scene } => {
                let (track, clip) = project.slot_clip(track, scene)?;
                match self.on_top(track.id, clip.id) {
                    // 曲が止まっていれば、鳴っているものはない: 押したクリップが始まる。
                    Some(launch)
                        if clip.launch.mode == LaunchMode::Toggle && self.transport.playing() =>
                    {
                        let quantize = clip.launch.quantize.unwrap_or(global);
                        let action = LaunchAction::Withdraw { launch };
                        self.request(&[(track.id, action, quantize)], pressed)?;
                    }
                    _ => self.start(project, track, clip, pressed)?,
                }
            }
            RuntimeCommand::TransportToggle if self.transport.playing() => self.transport.stop(),
            RuntimeCommand::TransportStart | RuntimeCommand::TransportToggle => {
                self.transport
                    .start(project.transport.metronome.count_in_bars > 0);
            }
            RuntimeCommand::TransportStop => self.transport.stop(),
            RuntimeCommand::TransportSeek { position } => {
                let position = position.resolve(&project.meter())?;
                self.transport.seek(position);
            }
            RuntimeCommand::FollowSetSeed { seed } => self.follow_seed = seed,
            RuntimeCommand::EnvelopeArm { armed } => self.writing = armed,
            RuntimeCommand::EnvelopeResume { scope } => match scope {
                ResumeScope::All => self.give_back(|_| true),
                ResumeScope::Track { track } => {
                    let of = project.chain(track)?.id;
                    self.give_back(|own| own.track == of);
                }
                ResumeScope::Value { track, target } => {
                    let host = project.chain(track)?.id;
                    let values = overrides::held_by(project, track, target)?;
                    self.give_back(|own| own.track == host && values.contains(&own.target));
                }
            },
        }
        self.end_silent_row();
        self.mark_followers(project);
        self.revision = revision;
        Ok(())
    }

    /// `which` の上書きを、エンベロープに戻す。
    fn give_back(&mut self, which: impl Fn(&Override) -> bool) {
        self.overrides.retain(|own| !which(own));
        self.faded.retain(|own| !which(own));
    }

    /// 行の起動の依頼を足す。世代は、いま足したトラックごとの依頼と同じ。
    fn ask_row(&mut self, scene: Option<SceneId>, quantize: LaunchQuantize, pressed: Option<u64>) {
        let quantize = if self.transport.playing() {
            quantize
        } else {
            LaunchQuantize::None
        };
        self.rows
            .retain(|own| quantize != LaunchQuantize::None && own.quantize == LaunchQuantize::None);
        self.rows.push(RowRequest {
            launch: self.launches,
            scene,
            ends: false,
            quantize,
            seeks: self.transport.seeks(),
            pressed,
        });
    }

    /// どのトラックも、起動したものを鳴らすことになっていなければ、行の終わりを印にする ([`RowRequest::ends`])。
    /// エンジンが行を移していて、まだその報告を受け取っていないトラックがあれば、エンジンは印に従わない。
    ///
    /// 何が鳴っているかは、最後に受け取った報告で決める。待っていた起動がもう鳴り始めていて、その報告が届く前に、待たない起動を重ねると、
    /// 続けてよかった行も終わる: 終わったはずの行が、あとですべてのトラックを移すよりよい。
    fn end_silent_row(&mut self) {
        let mut tracks = self.requests.chunk_by(|a, b| a.track == b.track);
        let sounds = tracks.any(|own| own.first().is_some_and(|own| self.keeps_row(own.track)));
        // 印のあとで何かを止めたのなら、付け直す: 前の印のとき、行はまだ鳴らしていて、終わらなかったかもしれない。
        let mark = self.rows.last().filter(|own| own.ends);
        let newest = self.requests.iter().map(|entry| entry.launch).max();
        let ended = mark.is_some_and(|own| newest.is_none_or(|launch| launch < own.launch));
        if !self.has_row() || sounds || ended {
            return;
        }
        self.launches = self.launches.saturating_add(1);
        self.rows.retain(|own| !own.ends);
        self.rows.push(RowRequest {
            launch: self.launches,
            scene: None,
            ends: true,
            quantize: LaunchQuantize::None,
            seeks: self.transport.seeks(),
            pressed: None,
        });
    }

    /// `track` で、起動したものが鳴っているか、行の起動の一部が待っている。境界を待っている、ほかの起動は、まだ鳴っていないので、
    /// 行を続けさせない (エンジンの `Lane::keeps_row` と同じ)。
    fn keeps_row(&self, track: TrackId) -> bool {
        let (playing, waiting) = self.fates(track);
        let of_row = |launch| {
            let mut rows = self.rows.iter().map(|own| own.launch);
            self.row.is_some_and(|own| own.launch == launch) || rows.any(|own| own == launch)
        };
        playing.is_some_and(|(_, clip)| clip.is_some())
            || waiting.is_some_and(|(launch, _)| of_row(launch))
    }

    /// フォローアクションのあるトラックの依頼に、移りうる印をつける。印は消さない。
    fn mark_followers(&mut self, project: &Project) {
        let rows = project.scenes.iter().any(|scene| scene.follow.is_some());
        self.row_follows = self.has_row() && (self.row_follows || rows);
        let follows = |clip: &Clip| clip.launch.follow.is_some();
        for track in &project.tracks {
            if track.clips.iter().flatten().any(follows) {
                let requests = self.requests.iter_mut();
                requests
                    .filter(|entry| entry.track == track.id)
                    .for_each(|entry| entry.follows = true);
            }
        }
    }

    /// `clip` を頭から鳴らす。曲が止まっていれば、動かす。
    fn start(
        &mut self,
        project: &Project,
        track: &Track,
        clip: &Clip,
        pressed: Option<u64>,
    ) -> Result<(), CommandError> {
        let quantize = clip.launch.quantize.unwrap_or(project.launch.quantize);
        self.request(
            &[(track.id, LaunchAction::Start { clip: clip.id }, quantize)],
            pressed,
        )?;
        self.transport.roll(quantize);
        Ok(())
    }

    /// 依頼を並びに足す。どれも同じ世代。1 つでも断るなら、何も足さない。
    /// 曲が止まっていれば、境界は来ないので、待たない依頼になる。
    fn request(
        &mut self,
        row: &[(TrackId, LaunchAction, LaunchQuantize)],
        pressed: Option<u64>,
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
            // 同じことを、もう待っているか、済ませているトラックに、もう一度頼まない。1 度も頼まれていないトラックと、消えて戻った
            // トラックは、曲を鳴らしているので、止めるのも依頼。
            let same = last.is_some_and(|last| {
                last.action == *action && [LaunchQuantize::None, quantize].contains(&last.quantize)
            });
            // 行が進んでいれば、止めたトラックも、報告が届く前に、また鳴っているかもしれない。
            let same = same && !self.row_follows;
            let idle = match action {
                LaunchAction::Stop => same,
                // 曲へ戻すのは、手の上書きを終えることでもある。
                LaunchAction::Return => same && !self.is_by_hand(*track),
                _ => false,
            };
            if idle {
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
                follows: false,
                moved: None,
                pressed,
            });
        }
        Ok(())
    }

    /// `track` に、手で上書きした値があるか。
    fn is_by_hand(&self, track: TrackId) -> bool {
        let mut overrides = self.overrides.iter();
        overrides.any(|own| own.track == Host::Track(track))
    }

    /// いま `clip` をもう一度押せば取り下げになる起動: `clip` が待っているか、何も待たずに `clip` が鳴っている。
    ///
    fn on_top(&self, track: TrackId, clip: ClipId) -> Option<u64> {
        let (launch, on) = self.outcome(track)?;
        (on == Some(clip)).then_some(launch)
    }

    /// いま鳴っているものと、待っているものだけにした再生の状態: このまま待てば、トラックごとに何が鳴るか。
    ///
    /// 書き出し (`aoto --live render`) が使う。依頼の並びだけを見る [`launch_of`](Self::launch_of) は、待っているうちに置き換えられた
    /// 起動を、鳴っていたものと取り違える: 報告を受け取った再生の状態 ([`crate::Session::runtime_as_of`]) から作ること。
    #[must_use]
    pub fn outcomes(&self) -> Self {
        let mut own = self.clone();
        own.requests.retain(|entry| {
            let outcome = self.outcome(entry.track);
            outcome.is_some_and(|(launch, clip)| launch == entry.launch && clip.is_some())
        });
        // 進んでいる行は、いまのシーンから。その行の起動で鳴っているトラックも、はじめのクリップではなく、いまのクリップから。
        if let Some(row) = self.row.filter(|row| row.stepped) {
            let going = own.requests.iter_mut();
            for entry in going.filter(|entry| entry.launch == row.launch) {
                if let Some(clip) = entry.moved.take() {
                    entry.action = LaunchAction::Start { clip };
                }
            }
        }
        // 待っている行があれば、それだけ。
        let waiting = self.rows.iter().rfind(|own| own.scene.is_some()).copied();
        let going = self.row.map(|own| RowRequest {
            launch: own.launch,
            scene: Some(own.scene),
            ends: false,
            quantize: LaunchQuantize::None,
            seeks: 0,
            pressed: None,
        });
        own.rows = waiting.or(going).into_iter().collect();
        own
    }

    /// `track` で、このまま待てば鳴るものの世代とクリップ (止まるか、曲に戻るなら、クリップは `None`)。何もなければ `None`。
    fn outcome(&self, track: TrackId) -> Option<Fate> {
        let (playing, waiting) = self.fates(track);
        waiting.or(playing)
    }

    /// `track` で、鳴っているものと、待っているもの。
    ///
    /// 依頼を、エンジンと同じに、古い順に当てて決める。待っていたものは、あとの依頼に置き換えられたら、そのあとの依頼が
    /// 取り下げられても戻らない。鳴っているものは、あとの依頼が起きるまで鳴っている。
    fn fates(&self, track: TrackId) -> (Option<Fate>, Option<Fate>) {
        let sounding = self.sounding_on(track);
        let mut playing = sounding.map(|own| (own.launch, Some(own.clip)));
        let mut waiting = None;
        for entry in self.requests_of(track) {
            let on = |own: Option<(u64, _)>, launch| own.is_some_and(|own| own.0 == launch);
            match entry.action {
                LaunchAction::Start { .. } | LaunchAction::Stop | LaunchAction::Return => {
                    if entry.quantize != LaunchQuantize::None && !on(playing, entry.launch) {
                        waiting = Some((entry.launch, clip_of(entry)));
                        continue;
                    }
                    let clip = entry.moved.or_else(|| clip_of(entry));
                    (playing, waiting) = (Some((entry.launch, clip)), None);
                }
                LaunchAction::Withdraw { launch } if on(waiting, launch) => waiting = None,
                LaunchAction::Withdraw { launch } if on(playing, launch) => {
                    let stop = Some((entry.launch, None));
                    if entry.quantize == LaunchQuantize::None {
                        (playing, waiting) = (stop, None);
                    } else {
                        waiting = stop;
                    }
                }
                LaunchAction::Withdraw { .. } => {}
                // 待たずに始まったものは、クリップが消えていても、その前に鳴っていたものを終わらせている。
                LaunchAction::Cancelled
                    if entry.quantize == LaunchQuantize::None || on(playing, entry.launch) =>
                {
                    playing = entry.moved.map(|clip| (entry.launch, Some(clip)));
                    waiting = None;
                }
                LaunchAction::Cancelled => waiting = None,
                LaunchAction::Cut => (playing, waiting) = (None, None),
            }
        }
        (playing, waiting)
    }

    /// `request` を、そのトラックの並びの最後に入れる。
    fn insert(&mut self, request: LaunchRequest) {
        let end = self
            .requests
            .partition_point(|entry| entry.track <= request.track);
        self.requests.insert(end, request);
    }

    /// プロジェクトが変わったあとに呼ぶ。`before` は、変わる前にあったもの ([`Before::of`])。もうないクリップを鳴らす
    /// 依頼を取り消し、消えたトラックの依頼を [`LaunchAction::Cut`] 1 つに替える。起動の依頼を足すことはないので、
    /// これで鳴り出すものはない。
    ///
    /// トラックが消えたことは、1 度も起動していなくても記録する: リターンとグループは起動しないが、音 (余韻、遅れの線、メーター)
    /// は持つ。前に消したときの記録が残っていても、新しい世代で書き直す: そのあいだに戻って、また鳴っていたかもしれない。
    /// 戻ってきたクリップは、消える前に、フォローアクションで移った先かもしれないので、これも記録してエンジンに伝える。
    pub(crate) fn reconcile(&mut self, before: &Before, project: &Project) {
        let track_of = |id| project.tracks.iter().find(|track| track.id == id);
        let gone = before.tracks.iter().filter(|id| track_of(**id).is_none());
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
                follows: false,
                moved: None,
                pressed: None,
            });
        }
        let has = |track: &Track, clip| track.clips.iter().flatten().any(|c| c.id == clip);
        let here = |track, clip| track_of(track).is_some_and(|track| has(track, clip));
        for entry in &mut self.requests {
            // 移った先が消えたら、この起動は終わり。依頼のクリップだけが消えたのなら、移った先は鳴り続ける。
            let ended = entry.moved.is_some_and(|clip| !here(entry.track, clip));
            if let LaunchAction::Start { clip } = entry.action {
                if ended || !here(entry.track, clip) {
                    entry.action = LaunchAction::Cancelled;
                }
            }
            if ended {
                entry.moved = None;
            }
        }
        self.reconcile_rows(before, project);
        // 消えたトラックは、上の依頼が弾いた音も止める。
        self.disarmed.retain(|track, _| track_of(*track).is_some());
        let armed: Vec<TrackId> = armed_of(project).collect();
        let off = before.armed.iter().filter(|track| !armed.contains(track));
        let off: Vec<TrackId> = off.copied().filter(|id| track_of(*id).is_some()).collect();
        if !off.is_empty() {
            self.launches = self.launches.saturating_add(1);
            let launch = self.launches;
            self.disarmed
                .extend(off.into_iter().map(|track| (track, launch)));
        }
        let devices: BTreeSet<DeviceId> = devices_of(project).collect();
        self.arrived.retain(|device, _| devices.contains(device));
        let new = devices.difference(&before.devices);
        let mut back = new.filter(|id| id.get() < before.next_id).peekable();
        if back.peek().is_some() {
            self.arrivals = self.arrivals.saturating_add(1);
            let now = self.arrivals;
            self.arrived.extend(back.map(|device| (*device, now)));
        }
        // いまないクリップは、計画にもないので、覚えなくてよい。戻ってきたものだけに、その世代を付ける。
        let now: BTreeSet<(TrackId, ClipId)> = clips_of(project).collect();
        let kept: BTreeSet<ClipId> = now.iter().map(|(_, clip)| *clip).collect();
        self.returned.retain(|clip, _| kept.contains(clip));
        let could_move = |track| {
            let mut requests = self.requests_of(track).iter();
            self.row_follows || requests.any(|entry| entry.follows)
        };
        let new = now.difference(&before.clips);
        let new: Vec<ClipId> = new
            .filter(|(track, _)| could_move(*track))
            .map(|(_, clip)| *clip)
            .collect();
        if !new.is_empty() {
            self.launches = self.launches.saturating_add(1);
            let launch = self.launches;
            self.returned
                .extend(new.into_iter().map(|clip| (clip, launch)));
        }
        self.end_silent_row();
        self.mark_followers(project);
        // 消えて戻ったトラックは、はじめから: 曲を鳴らす。
        self.songs.retain(|track, _| track_of(*track).is_some());
        overrides::reconcile(&mut self.overrides, project);
        overrides::reconcile(&mut self.faded, project);
    }

    /// 消えたシーンの行の依頼を取り消し、行が進んでいるあいだに戻ってきたシーンを記録する。
    fn reconcile_rows(&mut self, before: &Before, project: &Project) {
        let now: BTreeSet<SceneId> = project.scenes.iter().map(|scene| scene.id).collect();
        for own in &mut self.rows {
            own.scene = own.scene.filter(|scene| now.contains(scene));
        }
        self.returned_scenes.retain(|scene, _| now.contains(scene));
        let new = now.difference(&before.scenes);
        let mut back = new.filter(|id| id.get() < before.next_id).peekable();
        if self.has_row() && back.peek().is_some() {
            self.launches = self.launches.saturating_add(1);
            let launch = self.launches;
            self.returned_scenes
                .extend(back.map(|scene| (*scene, launch)));
        }
    }

    /// 報告 `report` のところまで進んだ、再生の状態。再生の状態を報告に合わせるのは、ここだけ: コマンドの前にセッションを
    /// 進めるのも ([`crate::Session::settle_launches`])、読むだけの答えを作るのも ([`crate::Session::runtime_as_of`])、これを使う。
    ///
    /// 用の済んだ依頼を消す。当て終わっていて、鳴っても待ってもいないものだけを消すので、何を鳴らすかは変わらない
    /// (だから revision も変わらない)。
    ///
    /// フォローアクションで進んだぶんは、ここで依頼に書き写す: 移った先 ([`LaunchRequest::moved`]) と、止まったこと
    /// (起動の依頼は停止に替え、依頼のクリップが消えていれば、移った先を忘れる)。報告より新しい編集で消えたクリップは、
    /// 戻っていても、書き写さない ([`Self::sounds_at`])。同じ報告を何度受け取っても、1 度と同じ。
    ///
    /// いまあるトラックの最後の依頼は、用が済んでも残す: 1 度でも鳴らしたトラックだと分かるように
    /// (余韻が鳴っているうちにトラックが消えたら、[`LaunchAction::Cut`] に替える)。
    ///
    /// `idle` は、受け取るエンジンがいまは無い (音声の流れが開いていない) とき。途中の依頼を受け取るものがないので、
    /// 置き換えられた依頼も消せる。
    pub(crate) fn settled(&self, project: &Project, report: &LaunchReport, idle: bool) -> Self {
        let mut next = self.clone();
        next.settle(project, report, idle);
        next
    }

    /// 報告 `report` で `track` が移った先の `clip` は、エンジンがいまの計画を受け取っても、鳴り続けるか:
    /// いまもあって、報告のあとで消えて戻ったものではない。
    fn sounds_at(
        &self,
        project: &Project,
        report: &LaunchReport,
        track: TrackId,
        clip: ClipId,
    ) -> bool {
        has_clip(project, track, clip) && self.returned_at(clip) <= report.applied
    }

    /// 行のフォローアクションがトラックでしたことを、依頼に書き写す。行は、頼まれていないトラックでもクリップを始める:
    /// その起動の依頼がなければ、ここで作る。当て終えて、もう鳴ってもいない依頼は、行が置き換えたもの。
    fn take_rows(&mut self, project: &Project, report: &LaunchReport) {
        for lane in &report.lanes {
            let Some((active, clip)) = lane.active.and_then(|own| Some((own, own.moved?))) else {
                continue;
            };
            let requests = self.requests_of(lane.track);
            // 待たない依頼は、鳴っている起動の依頼を消している。エンジンが受け取れば、いまの起動は終わる。
            let replaced = requests.iter().any(|entry| {
                entry.launch > report.applied
                    && entry.quantize == LaunchQuantize::None
                    && !matches!(entry.action, LaunchAction::Withdraw { .. })
            });
            let here = project.tracks.iter().any(|track| track.id == lane.track);
            let known = requests.iter().any(|entry| entry.launch == active.launch);
            if replaced || known || !here {
                continue;
            }
            let queued = lane.queued.map(|(launch, _)| launch);
            self.requests.retain(|entry| {
                entry.track != lane.track
                    || entry.launch > report.applied
                    || Some(entry.launch) == queued
            });
            let sounds = self.sounds_at(project, report, lane.track, clip);
            let first = self
                .requests
                .partition_point(|entry| entry.track < lane.track);
            self.requests.insert(
                first,
                LaunchRequest {
                    track: lane.track,
                    launch: active.launch,
                    action: if sounds {
                        LaunchAction::Start { clip }
                    } else {
                        LaunchAction::Cancelled
                    },
                    quantize: LaunchQuantize::None,
                    seeks: self.transport.seeks(),
                    follows: true,
                    moved: sounds.then_some(clip),
                    pressed: None,
                },
            );
        }
        self.row = report.row.active;
        let queued = report.row.queued.map(|(launch, _)| launch);
        self.rows
            .retain(|own| own.launch > report.applied || Some(own.launch) == queued);
        self.returned_scenes
            .retain(|_, launch| *launch > report.applied);
        self.row_follows &= self.has_row();
    }

    fn settle(&mut self, project: &Project, report: &LaunchReport, idle: bool) {
        self.take_rows(project, report);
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
                        lane.active.map(|active| active.launch),
                        lane.queued.map(|(launch, _)| launch),
                    ]
                    .contains(&Some(entry.launch))
            })
        };
        let moved = |entry: &LaunchRequest| {
            let mut lanes = report.lanes.iter().filter(|lane| lane.track == entry.track);
            let active = lanes.find_map(|lane| lane.active)?;
            let clip = active.moved.filter(|_| active.launch == entry.launch)?;
            Some((clip, self.sounds_at(project, report, entry.track, clip)))
        };
        let moved: Vec<Option<(ClipId, bool)>> = self.requests.iter().map(moved).collect();
        for (entry, moved) in self.requests.iter_mut().zip(moved) {
            match moved {
                // 行が移したものも、移りうる: 行が先に終わっても、移った先のクリップを、エンジンに渡し続ける。
                Some((clip, true)) => {
                    entry.moved = Some(clip);
                    entry.follows = true;
                }
                // 移った先が、報告のあとで消えている: エンジンが受け取れば止まる ([`reconcile`](Self::reconcile) と同じ)。
                Some((_, false)) => {
                    entry.moved = None;
                    if matches!(entry.action, LaunchAction::Start { .. }) {
                        entry.action = LaunchAction::Cancelled;
                    }
                }
                None => {}
            }
            // 当てた起動が、置き換えられてもいないのに鳴っていない: フォローアクションが止めた。
            if entry.launch <= report.applied && is_last(entry) && !held(entry) {
                entry.moved = None;
                let lane = report.lanes.iter().find(|lane| lane.track == entry.track);
                // 待っているうちに行が移って、取り消された: 前から鳴っているものは、まだ鳴っている。
                let other = lane.is_some_and(|own| own.active.is_some() || own.song.is_some());
                let stopped = lane.is_some() && !other;
                let restarted = lane.is_some_and(|own| own.active.is_some());
                match entry.action {
                    LaunchAction::Start { .. } if other => entry.action = LaunchAction::Cancelled,
                    // 止めた・曲に戻したあとで、行が、前と同じ起動のまま、また鳴らした。
                    LaunchAction::Stop | LaunchAction::Return if restarted => {
                        entry.action = LaunchAction::Cancelled;
                    }
                    LaunchAction::Start { .. } => {
                        entry.action = LaunchAction::Stop;
                        entry.quantize = LaunchQuantize::None;
                    }
                    // 曲に戻したあとで、行が止めた。
                    LaunchAction::Return if stopped => {
                        entry.action = LaunchAction::Stop;
                        entry.quantize = LaunchQuantize::None;
                    }
                    _ => {}
                }
            }
        }
        let sounding = report.lanes.iter().filter_map(|lane| {
            let active = lane.active?;
            let mut requests = self.requests.iter();
            let entry = requests.find(|own| own.track == lane.track && own.launch == active.launch);
            // 待たない依頼は、鳴っている起動の依頼を消す。エンジンが受け取るまでは、まだそれが鳴っている: 前に知ったことから。
            let known = || {
                let mut known = self.sounding.iter();
                known.find(|own| (own.track, own.launch) == (lane.track, active.launch))
            };
            let clip = active.moved.or_else(|| match entry {
                Some(entry) => clip_of(entry),
                None => known().map(|own| own.clip),
            });
            Some(Sounding {
                track: lane.track,
                launch: active.launch,
                origin: active.origin,
                clip: clip?,
            })
        });
        self.sounding = sounding.collect();
        self.songs = report
            .lanes
            .iter()
            .map(|own| (own.track, own.song))
            .collect();
        for ended in overrides::settle(&mut self.overrides, report) {
            let one = (ended.track, ended.target);
            self.faded.retain(|own| (own.track, own.target) != one);
            self.faded.push(ended);
        }
        self.returned.retain(|_, launch| *launch > report.applied);
        self.disarmed.retain(|_, launch| *launch > report.applied);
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

    /// `track` の、いまの出所と、待っているもの。エンジンの報告に、まだ当たっていない依頼を順に重ねる。
    fn course(&self, project: &Project, report: &LaunchReport, track: TrackId) -> Course<'_> {
        let requests = self.requests_of(track);
        let lane = report.lanes.iter().find(|lane| lane.track == track);
        let find = |launch: u64| {
            let entry = requests.iter().find(|entry| entry.launch == launch)?;
            (entry.action != LaunchAction::Cancelled).then_some(entry)
        };
        // 移った先が鳴っているなら、依頼のクリップが消えていても続く。移った先が消えたなら、エンジンが受け取れば止まる。
        let sounding = |active: ActiveReport| match active.moved {
            None => clip_of(find(active.launch)?),
            Some(clip) => self.sounds_at(project, report, track, clip).then_some(clip),
        };
        let active = lane.and_then(|lane| lane.active);
        let mut course = Course {
            active: active.and_then(|active| Some((sounding(active)?, active))),
            in_song: report.song_on(track).is_some(),
            queued: lane
                .and_then(|lane| lane.queued)
                .and_then(|(launch, target)| Some((find(launch)?, Some(target)))),
        };
        for entry in requests
            .iter()
            .filter(|entry| entry.launch > report.applied)
        {
            match entry.action {
                // 待たない依頼も、エンジンが受け取るまでは鳴っていない。
                LaunchAction::Start { .. } | LaunchAction::Stop | LaunchAction::Return => {
                    course.queued = Some((entry, None));
                }
                LaunchAction::Withdraw { launch } => {
                    if course.queued.is_some_and(|own| own.0.launch == launch) {
                        course.queued = None;
                    } else if course.active.is_some_and(|own| own.1.launch == launch) {
                        course.queued = Some((entry, None));
                    }
                }
                LaunchAction::Cancelled => course.queued = None,
                LaunchAction::Cut => {
                    course = Course {
                        active: None,
                        in_song: true,
                        queued: None,
                    };
                }
            }
        }
        course
    }

    /// `track` で鳴っているクリップと、その頭。なければ、曲を鳴らしているか。[`slots`](Self::slots) と [`sources`](Self::sources) が言うものと同じ。
    pub(crate) fn heard_on(
        &self,
        project: &Project,
        report: &LaunchReport,
        track: TrackId,
    ) -> Result<(ClipId, ClipOrigin), bool> {
        let course = self.course(project, report, track);
        let active = course.active.map(|(clip, own)| (clip, own.origin));
        active.ok_or(course.in_song)
    }

    /// トラックの音の出所。曲を鳴らしていて、何も待っていないトラックは入らない。
    #[must_use]
    pub fn sources(&self, project: &Project, report: &LaunchReport) -> Vec<TrackSource> {
        let tracks = project.tracks.iter().filter(|own| own.role.has_clips());
        let sources = tracks.map(|own| {
            let course = self.course(project, report, own.id);
            let source = match course.active {
                Some(_) => SourceKind::Session,
                None if course.in_song => SourceKind::Song,
                None => SourceKind::Stopped,
            };
            let next = course.queued.map(|(entry, target)| {
                let kind = match entry.action {
                    LaunchAction::Start { .. } => SourceKind::Session,
                    LaunchAction::Return => SourceKind::Song,
                    _ => SourceKind::Stopped,
                };
                (kind, target.map(Beats::to_f64))
            });
            // 曲から曲へ、止めてあるものを止める: 出所は変わらない。
            let next = next.filter(|(kind, _)| *kind != source || source == SourceKind::Session);
            TrackSource {
                track: own.id,
                source,
                next: next.map(|(kind, _)| kind),
                target: next.and_then(|(_, target)| target),
            }
        });
        sources
            .filter(|own| own.source != SourceKind::Song || own.next.is_some())
            .collect()
    }

    /// 止まっていないスロット。エンジンの報告 (何が鳴り、何が待っているか) に、まだ当たっていない依頼を順に重ねたもの。
    /// `song` は、いまの再生位置。
    #[must_use]
    pub fn slots(&self, project: &Project, report: &LaunchReport, song: Beats) -> Vec<SlotState> {
        let mut slots = Vec::new();
        for track in &project.tracks {
            let Course { active, queued, .. } = self.course(project, report, track.id);
            let shown = |id: ClipId| track.clips.iter().flatten().find(|clip| clip.id == id);
            if let Some((clip, ActiveReport { origin, .. })) = active {
                let stop = queued.filter(|(entry, _)| {
                    matches!(
                        entry.action,
                        LaunchAction::Stop | LaunchAction::Return | LaunchAction::Withdraw { .. }
                    )
                });
                slots.extend(shown(clip).map(|clip| SlotState {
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
                slots.extend(clip_of(entry).and_then(shown).map(|clip| SlotState {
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

/// `project` のすべてのクリップと、そのトラック。
fn clips_of(project: &Project) -> impl Iterator<Item = (TrackId, ClipId)> + '_ {
    project.tracks.iter().flat_map(|track| {
        let clips = track.clips.iter().flatten();
        clips.map(|clip| (track.id, clip.id))
    })
}

/// `project` の `track` に、クリップ `clip` があるか。
fn has_clip(project: &Project, track: TrackId, clip: ClipId) -> bool {
    let track = project.tracks.iter().find(|own| own.id == track);
    track.is_some_and(|track| track.clips.iter().flatten().any(|own| own.id == clip))
}

/// 依頼そのものが鳴らすクリップ (フォローアクションで移る前のもの)。
fn clip_of(request: &LaunchRequest) -> Option<ClipId> {
    match request.action {
        LaunchAction::Start { clip } => Some(clip),
        LaunchAction::Stop
        | LaunchAction::Return
        | LaunchAction::Withdraw { .. }
        | LaunchAction::Cancelled
        | LaunchAction::Cut => None,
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
        LaunchAction::Stop | LaunchAction::Return | LaunchAction::Cut => true,
        // 依頼のクリップが消えていても、フォローアクションで移った先は鳴っている。
        LaunchAction::Cancelled => entry.moved.is_some() && !withdrawn(entry.launch),
        LaunchAction::Withdraw { .. } => false,
    })
}

/// 起動の世代と、それで鳴るクリップ (止めるか、曲に戻すなら `None`)。
type Fate = (u64, Option<ClipId>);

/// 依頼が起動なら、それが鳴らしているもの (フォローアクションで移っていれば、移った先)。
fn playing_of(request: &LaunchRequest) -> Option<Playing> {
    Some(Playing {
        track: request.track,
        clip: request.moved.or_else(|| clip_of(request))?,
        launch: request.launch,
    })
}
