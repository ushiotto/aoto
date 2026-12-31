//! 音の行き先: トラックの役割 ([`TrackRole`])、出力 (マスターかグループ)、センド ([`TrackSend`])。
//!
//! # 役割
//!
//! リターンもグループも、トラックと同じ型 ([`crate::Track`]) で、同じストリップとデバイスチェーンを持つ。違うのは役割だけ:
//!
//! | 役割 | クリップと音源 | 音の入口 | 出力 |
//! | --- | --- | --- | --- |
//! | `track` | ある (ノートのクリップだけ) | 音源 | マスターかグループ |
//! | `audio` | クリップだけ (オーディオのクリップだけ) | クリップの音 | マスターかグループ |
//! | `group` | ない | メンバーの出力の和 | マスターか、別のグループ |
//! | `return` | ない | センドの和 | いつもマスター |
//!
//! 役割は作るときに決まり、変わらない。番号 (1 始まり) と上限 ([`crate::MAX_TRACKS`]) は、4 つの役割を通して 1 つ。
//!
//! ノートのクリップとオーディオのクリップは、1 本のトラックに混ぜない: `track` に置ければ、オーディオのクリップが鳴っているあいだ、
//! チェーンの先頭の音源は、画面に見えているのに何もしていないことになる。ノートは音源のあるトラックに、音は音源のないトラックに置く
//! ([`TrackRole::holds`])。
//!
//! # 輪はできない
//!
//! 音がほかのトラックへ進む道は 3 つ: 出力 (グループへ)、センド (リターンへ)、鍵 (コンプレッサーが大きさを測るトラックから、
//! そのコンプレッサーのあるトラックへ)。どれも 1 つのグラフ ([`Graph`]) の辺で、自分に戻る道ができるなら断る
//! ([`RoutingError::Loop`])。鍵は、どのトラックからどのトラックへも引けるので、輪は 3 つの道をまたぎうる。
//! 変更を適用するたびに確かめる ([`Project::check_routing`]): コマンドも、バッチも、Undo も、ファイルも、同じところを通る。
//! 画面に出す「選べない理由」も、同じグラフから作る。出力の先のグループは、[`MAX_GROUP_DEPTH`] 段まで。
//!
//! # ソロ
//!
//! ソロがあるあいだ聞こえるのは、ソロのものを通る道だけ ([`Project::heard`])。

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::command::CommandError;
use crate::devices::{Device, DeviceKind};
use crate::dynamics::MAX_KEYED_DEVICES;
use crate::ids::{DeviceId, Host, TrackId};
use crate::mixer::{MixError, MixParam, Monitor};
use crate::project::{check_track_count, ClipContent, Project, SameBits, Track};
use crate::racks::{rack_with, Rack, RackError};

/// グループの入れ子の深さの上限 (いちばん外のグループが 1 段め)。
pub const MAX_GROUP_DEPTH: usize = 8;

/// リターンの数の上限。
pub const MAX_RETURNS: usize = 12;

/// トラックの役割。作るときに決まり、変わらない。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum TrackRole {
    /// ノートのクリップを、音源で鳴らすトラック。
    #[default]
    Track,
    /// オーディオのクリップを鳴らすトラック。音源はない。
    Audio,
    /// センドを受け取る。
    Return,
    /// メンバーの出力を集める。
    Group,
}

impl TrackRole {
    /// クリップを持つか。
    #[must_use]
    pub const fn has_clips(self) -> bool {
        matches!(self, Self::Track | Self::Audio)
    }

    /// チェーンに音源があるか。ノートのデバイスを置ける・弾いた音が鳴る (アームできる) のも、音源のあるトラックだけ。
    #[must_use]
    pub const fn has_instrument(self) -> bool {
        matches!(self, Self::Track)
    }

    /// `content` のクリップを置けるか。
    #[must_use]
    pub const fn holds(self, content: &ClipContent) -> bool {
        match content {
            ClipContent::Notes(_) => matches!(self, Self::Track),
            ClipContent::Audio(_) => matches!(self, Self::Audio),
        }
    }
}

impl std::fmt::Display for TrackRole {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Track => "track",
            Self::Audio => "audio track",
            Self::Return => "return",
            Self::Group => "group",
        })
    }
}

/// トラックからリターンへのセンド 1 つ。宛先 1 つにつき 1 つまでで、宛先の ID の小さい順に並ぶ。
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct TrackSend {
    /// 宛先のリターン。
    pub to: TrackId,
    /// 送る量 (dB)。範囲は、ストリップの音量 ([`MixParam::VolumeDb`]) と同じ。
    pub level_db: f32,
    /// ストリップ (音量・パン・ミュート) の前から送るか。
    pub pre: bool,
}

impl PartialEq for TrackSend {
    /// 小数をビットまで見る (`SameBits`)。
    fn eq(&self, other: &Self) -> bool {
        let Self { to, level_db, pre } = self;
        *to == other.to && level_db.same_bits(&other.level_db) && *pre == other.pre
    }
}

/// 音の行き先の決まりに反する操作。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, thiserror::Error)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(tag = "name", content = "of", rename_all = "snake_case")]
pub enum RoutingError {
    #[error("{0} is not a group: the output of a track goes to the master or to a group (make one with group-add)")]
    NotAGroup(TrackId),
    #[error("{0} is not a return: a send goes to a return (make one with return-add)")]
    NotAReturn(TrackId),
    #[error("a return always plays into the master: it cannot go into a group")]
    ReturnIntoGroup,
    #[error("{0} would feed itself: outputs, sends and compressor keys cannot form a loop")]
    Loop(TrackId),
    #[error("groups nest at most {MAX_GROUP_DEPTH} deep")]
    TooDeep,
    #[error("a project holds at most {MAX_RETURNS} returns")]
    TooManyReturns,
    #[error("the sends of {0} are not in order: one per return, by the id of the return")]
    Unordered(TrackId),
    #[error("{from} has no send to {to}: make one with send-set")]
    NoSuchSend { from: TrackId, to: TrackId },
    #[error("a {0} has no key: only a compressor listens to another track")]
    NoKey(DeviceKind),
    #[error("the key of a compressor is {0}, which does not exist")]
    NoSuchKey(TrackId),
    #[error(
        "a project holds at most {MAX_KEYED_DEVICES} compressors with a key from another track: \
         give one its own input again (device-set-key <track> <device>)"
    )]
    TooManyKeys,
    #[error("send level: {0}")]
    Level(#[from] MixError),
    #[error(transparent)]
    Rack(#[from] RackError),
}

/// 同じ理由で断られる行き先。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct RefusedTargets {
    /// 選んだときに、コマンドが断る理由 ([`RoutingError`])。
    pub why: CommandError,
    pub to: Vec<TrackId>,
}

/// トラック 1 本の、つなげない行き先 ([`Project::refused_routes`])。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct RefusedRoutes {
    pub track: TrackId,
    /// 出力を入れられないグループ。
    pub outputs: Vec<RefusedTargets>,
    /// 送れないリターン。
    pub sends: Vec<RefusedTargets>,
}

/// コンプレッサー 1 つの、鍵にできないトラック ([`Project::refused_keys`])。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct RefusedKeys {
    pub device: DeviceId,
    pub sources: Vec<RefusedTargets>,
}

/// いまは足せない役割 ([`Project::refused_adds`])。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct RefusedAdd {
    pub role: TrackRole,
    /// 足したときに、コマンドが断る理由。
    pub why: CommandError,
}

/// `targets` を 1 つずつ `check` し、断られるものを、理由ごとにまとめる。
fn refused(
    targets: &[TrackId],
    check: impl Fn(TrackId) -> Result<(), RoutingError>,
) -> Vec<RefusedTargets> {
    let mut all: Vec<RefusedTargets> = Vec::new();
    for to in targets.iter().copied() {
        let Err(error) = check(to) else { continue };
        let why = CommandError::from(error);
        match all.iter_mut().find(|one| one.why == why) {
            Some(same) => same.to.push(to),
            None => all.push(RefusedTargets { why, to: vec![to] }),
        }
    }
    all
}

/// トラック 1 本の音の道が開いているか ([`Project::heard`])。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Heard {
    /// オフか (自分か、入っているグループが)。オフなら、どの道にも、鍵にも、何も出ない: `output` と `sends` は、オフでないとしたときのもの。
    pub off: bool,
    /// ミュートとソロから決まる、出力 (マスターかグループへ)。
    pub output: bool,
    /// ミュートとソロから決まる、センドごと ([`Track::sends`] の順)。
    pub sends: Vec<bool>,
}

impl Heard {
    /// 出力に音が出るか。
    #[must_use]
    pub const fn speaks(&self) -> bool {
        self.output && !self.off
    }
}

impl Track {
    /// 弾いた音 (MIDI の入力、画面の鍵盤) が、このトラックで鳴るか。
    ///
    /// 録音待ち (`strip.armed`) だけでは決めない: 音源のあるトラックでは弾いた音の行き先、オーディオトラックでは入力の録音の
    /// 行き先。どちらかは役割で決まるので、オーディオトラックに弾いた音が届くことはない。
    #[must_use]
    pub const fn plays_notes(&self) -> bool {
        self.strip.armed && self.role.has_instrument()
    }

    /// 役割にないものを持っていないか: スロットの数と録音待ち (チェーンは [`crate::devices::check_chain`])。
    /// トラックを戻す変更も、切り替えの変更も、ファイルの検査も、ここを通る。
    pub(crate) fn check_role(&self, scenes: usize) -> Result<(), String> {
        if self.strip.armed && !self.role.has_clips() {
            return Err(format!("a {} cannot be armed", self.role));
        }
        if self.strip.monitor != Monitor::Off && self.role != TrackRole::Audio {
            return Err(format!("a {} cannot monitor an input", self.role));
        }
        if self.clips.len() != self.slots(scenes) {
            return Err(format!(
                "a track needs one clip slot per scene (a return or a group: none), but it has {} slots for {scenes} scenes",
                self.clips.len()
            ));
        }
        let mut slots = (1..).zip(&self.clips);
        let misplaced = slots.find(|(_, clip)| {
            clip.as_ref()
                .is_some_and(|clip| !self.role.holds(&clip.content))
        });
        if let Some((scene, _)) = misplaced {
            return Err(format!(
                "scene {scene}: this kind of clip cannot be on a {}",
                self.role
            ));
        }
        Ok(())
    }

    /// `to` へのセンド。
    #[must_use]
    pub fn send_to(&self, to: TrackId) -> Option<&TrackSend> {
        self.sends.iter().find(|send| send.to == to)
    }
}

/// 音がトラックからトラックへ進む道 (出力・センド・鍵) のすべて。位置は、プロジェクトの中のトラックの並び。
/// 作る仕事も、たどる仕事も、道の数に比例する。
struct Graph {
    ids: Vec<TrackId>,
    /// トラックごとの、音が次に入るもの。
    next: Vec<Vec<usize>>,
    /// トラックごとの、音が来るもと。
    before: Vec<Vec<usize>>,
}

impl Graph {
    /// 宛先のない道は、入れない。
    fn of(project: &Project) -> Self {
        let ids: Vec<TrackId> = project.tracks.iter().map(|track| track.id).collect();
        let places: BTreeMap<TrackId, usize> = ids.iter().copied().zip(0..).collect();
        let mut graph = Self {
            next: vec![Vec::new(); ids.len()],
            before: vec![Vec::new(); ids.len()],
            ids,
        };
        for (at, track) in project.tracks.iter().enumerate() {
            let keys = track.devices.iter().filter_map(|own| own.settings.key());
            let onward = targets(track).map(|to| (Some(at), places.get(&to).copied()));
            let keyed = keys.map(|from| (places.get(&from).copied(), Some(at)));
            for (from, to) in onward.chain(keyed) {
                let (Some(from), Some(to)) = (from, to) else {
                    continue;
                };
                if let Some(next) = graph.next.get_mut(from) {
                    next.push(to);
                }
                if let Some(before) = graph.before.get_mut(to) {
                    before.push(from);
                }
            }
        }
        graph
    }

    /// `from` と、そこから `ways` を 1 つ以上たどって着くもの。
    fn reached(ways: &[Vec<usize>], from: usize) -> Vec<bool> {
        let mut seen = vec![false; ways.len()];
        let mut left = vec![from];
        while let Some(at) = left.pop() {
            if let Some(seen) = seen.get_mut(at).filter(|seen| !**seen) {
                *seen = true;
                left.extend(ways.get(at).into_iter().flatten());
            }
        }
        seen
    }

    /// 自分と、`track` の音が着くもの (`onward`) か、`track` に音が着くもの。
    fn around(&self, track: TrackId, onward: bool) -> Vec<TrackId> {
        let ways = if onward { &self.next } else { &self.before };
        let from = self.ids.iter().position(|id| *id == track);
        let seen = Self::reached(ways, from.unwrap_or(usize::MAX));
        let ids = self.ids.iter().zip(seen);
        ids.filter_map(|(id, seen)| seen.then_some(*id)).collect()
    }

    /// `host` のデバイスの鍵にすると、輪になるもの: 自分と、その音が着くもの。マスターの音は、どのトラックにも着かない。
    fn past(&self, host: Host<TrackId>) -> Vec<TrackId> {
        let track = host.track();
        track.map_or_else(Vec::new, |track| self.around(track, true))
    }

    /// 輪の上のトラックの 1 つ。
    fn looping(&self) -> Option<usize> {
        let mut waiting: Vec<usize> = self.before.iter().map(Vec::len).collect();
        let mut ready: Vec<usize> = (0..waiting.len())
            .filter(|at| waiting.get(*at) == Some(&0))
            .collect();
        while let Some(at) = ready.pop() {
            for next in self.next.get(at).into_iter().flatten() {
                if let Some(count) = waiting.get_mut(*next) {
                    *count -= 1;
                    if *count == 0 {
                        ready.push(*next);
                    }
                }
            }
        }
        // 残ったものは、輪の上か、輪の先にある。
        let left = (0..waiting.len()).filter(|at| waiting.get(*at) != Some(&0));
        left.into_iter().find(|at| {
            let next = self.next.get(*at).into_iter().flatten();
            next.into_iter()
                .any(|next| Self::reached(&self.next, *next).get(*at) == Some(&true))
        })
    }
}

impl Project {
    pub(crate) fn track_of(&self, id: TrackId) -> Option<&Track> {
        self.tracks.iter().find(|track| track.id == id)
    }

    /// `track` の出力を `group` に入れてよいか。
    pub(crate) fn check_output(
        &self,
        track: &Track,
        group: Option<TrackId>,
    ) -> Result<(), RoutingError> {
        let before = Graph::of(self).around(track.id, false);
        self.check_nesting(track, self.height(track, MAX_GROUP_DEPTH), &before, group)
    }

    /// [`Project::check_output`] の中身。`height` は、`track` から中の段の数、`before` は、`track` と、そこに音が着くもの:
    /// どちらも、行き先を変えても同じなので、1 度だけ求める。
    fn check_nesting(
        &self,
        track: &Track,
        height: usize,
        before: &[TrackId],
        group: Option<TrackId>,
    ) -> Result<(), RoutingError> {
        let Some(group) = group else {
            return Ok(());
        };
        if track.role == TrackRole::Return {
            return Err(RoutingError::ReturnIntoGroup);
        }
        let (mut depth, mut next) = (0, Some(group));
        while let Some(id) = next {
            let outer = self.track_of(id);
            let outer = outer.filter(|outer| outer.role == TrackRole::Group);
            let outer = outer.ok_or(RoutingError::NotAGroup(id))?;
            if before.contains(&group) {
                return Err(RoutingError::Loop(track.id));
            }
            depth += 1;
            // 自分の外の段と、自分から中の段。
            if depth + height > MAX_GROUP_DEPTH {
                return Err(RoutingError::TooDeep);
            }
            next = outer.output;
        }
        Ok(())
    }

    /// `track` から始まる、グループの段の数 (グループでなければ 0)。`limit` 段より先は数えない。
    fn height(&self, track: &Track, limit: usize) -> usize {
        if track.role != TrackRole::Group || limit == 0 {
            return 0;
        }
        let members = self.tracks.iter().filter(|t| t.output == Some(track.id));
        let tallest = members.map(|member| self.height(member, limit - 1)).max();
        1 + tallest.unwrap_or(0)
    }

    /// `track` から `to` へ送ってよいか。
    pub(crate) fn check_send(&self, track: &Track, to: TrackId) -> Result<(), RoutingError> {
        self.check_send_past(track, &Graph::of(self).around(track.id, false), to)
    }

    /// [`Project::check_send`] の中身。`before` は、`track` と、そこに音が着くもの。
    fn check_send_past(
        &self,
        track: &Track,
        before: &[TrackId],
        to: TrackId,
    ) -> Result<(), RoutingError> {
        let target = self.track_of(to);
        if target.is_none_or(|target| target.role != TrackRole::Return) {
            return Err(RoutingError::NotAReturn(to));
        }
        if before.contains(&to) {
            return Err(RoutingError::Loop(track.id));
        }
        Ok(())
    }

    /// `host` のチェーンにいる `device` の鍵を、`source` にしてよいか。
    pub(crate) fn check_key(
        &self,
        host: Host<TrackId>,
        device: &Device,
        source: Option<TrackId>,
    ) -> Result<(), RoutingError> {
        if device.kind() != DeviceKind::Compressor {
            return Err(RoutingError::NoKey(device.kind()));
        }
        let after = Graph::of(self).past(host);
        let racks = match host {
            Host::Master => Some(&self.master.racks),
            Host::Track(id) => {
                let mut tracks = self.tracks.iter();
                tracks.find(|own| own.id == id).map(|own| &own.racks)
            }
        };
        let racks = racks.map_or(&[][..], Vec::as_slice);
        self.check_key_past((host, racks), device, &after, source)
    }

    /// [`Project::check_key`] の中身。`racks` は `host` のもの、`after` は、`host` と、その音が着くもの ([`Graph::past`])。
    fn check_key_past(
        &self,
        (host, racks): (Host<TrackId>, &[Rack]),
        device: &Device,
        after: &[TrackId],
        source: Option<TrackId>,
    ) -> Result<(), RoutingError> {
        let Some(source) = source else {
            return Ok(());
        };
        if let Some((rack, _)) = rack_with(racks, device.id) {
            return Err(RackError::Keyed {
                rack: rack.id,
                device: device.id,
            }
            .into());
        }
        if let Some(track) = host.track().filter(|_| after.contains(&source)) {
            return Err(RoutingError::Loop(track));
        }
        if device.settings.key().is_none() && self.keyed().count() >= MAX_KEYED_DEVICES {
            return Err(RoutingError::TooManyKeys);
        }
        Ok(())
    }

    /// ほかのトラックを鍵にしているデバイスごとの、いるチェーンの持ち主 (番号は 1 始まり) と、鍵のトラック。
    fn keyed(&self) -> impl Iterator<Item = (Host<usize>, TrackId)> + '_ {
        self.chains().flat_map(|(host, chain)| {
            let keys = chain.iter().filter_map(|own| own.settings.key());
            keys.map(move |key| (host, key))
        })
    }

    /// コンプレッサーごとの、鍵にできないトラックと、その理由 (`device-set-key` が通る検査そのもの)。
    #[must_use]
    pub fn refused_keys(&self) -> Vec<RefusedKeys> {
        let graph = Graph::of(self);
        let tracks = self.tracks.iter();
        let hosts = tracks.map(|track| (Host::Track(track.id), &track.devices, &track.racks));
        let master = &self.master;
        let hosts = hosts.chain([(Host::Master, &master.devices, &master.racks)]);
        let mut all = Vec::new();
        for (host, chain, racks) in hosts {
            let compressor = |own: &&Device| own.kind() == DeviceKind::Compressor;
            let mut devices = chain.iter().filter(compressor).peekable();
            if devices.peek().is_none() {
                continue;
            }
            let after = graph.past(host);
            all.extend(devices.map(|device| RefusedKeys {
                device: device.id,
                sources: refused(&graph.ids, |from| {
                    self.check_key_past((host, racks), device, &after, Some(from))
                }),
            }));
        }
        all
    }

    /// トラックごとの、つなげないグループとリターン、その理由。つなげないものがないトラックは、載らない。
    ///
    /// 答えるのは、`track-set-output` と `send-set` が通る検査そのもの。画面は、選べない行き先とその理由を、ここからだけ知る
    /// (決まりを書き写さない)。
    #[must_use]
    pub fn refused_routes(&self) -> Vec<RefusedRoutes> {
        let of = |role| {
            let tracks = self.tracks.iter().filter(move |track| track.role == role);
            tracks.map(|track| track.id).collect::<Vec<_>>()
        };
        let (groups, returns) = (of(TrackRole::Group), of(TrackRole::Return));
        let graph = Graph::of(self);
        let routes = self.tracks.iter().map(|track| {
            let before = graph.around(track.id, false);
            let height = self.height(track, MAX_GROUP_DEPTH);
            RefusedRoutes {
                track: track.id,
                outputs: refused(&groups, |to| {
                    self.check_nesting(track, height, &before, Some(to))
                }),
                sends: refused(&returns, |to| self.check_send_past(track, &before, to)),
            }
        });
        routes
            .filter(|routes| !routes.outputs.is_empty() || !routes.sends.is_empty())
            .collect()
    }

    /// 役割が `role` のものを、もう 1 本足せるか (全体の数と、リターンの数の上限)。
    pub(crate) fn check_room(&self, role: TrackRole) -> Result<(), CommandError> {
        let returns = self.tracks.iter().filter(|t| t.role == TrackRole::Return);
        if role == TrackRole::Return && returns.count() >= MAX_RETURNS {
            return Err(RoutingError::TooManyReturns.into());
        }
        check_track_count(self.tracks.len() + 1)
    }

    /// いまは足せない役割と、その理由。答えるのは、`track-add`・`audio-track-add`・`return-add`・`group-add` が通る検査そのもの。
    #[must_use]
    pub fn refused_adds(&self) -> Vec<RefusedAdd> {
        let roles = [
            TrackRole::Track,
            TrackRole::Audio,
            TrackRole::Return,
            TrackRole::Group,
        ];
        let refused = roles.into_iter().filter_map(|role| {
            let why = self.check_room(role).err()?;
            Some(RefusedAdd { role, why })
        });
        refused.collect()
    }

    /// すべての出力・センド・鍵が決まりどおりか (宛先がある、輪がない、深すぎない、値が範囲の中)。
    ///
    /// ファイルから来たものは、いくらでも大きいことがある。だから、1 度ずつ見るだけで分かること (数、重なり、宛先の種類、値) を
    /// 先に見る。輪は、そのあとでグラフ全体を 1 度なぞって見つける。グループの段は、輪がないと分かってから数える。
    ///
    /// # Errors
    ///
    /// 決まりに反する最初の 1 つと、それのあるトラックの番号 (1 始まり) か、マスター。
    pub(crate) fn check_routing(&self) -> Result<(), (Host<usize>, RoutingError)> {
        let returns = self.tracks.iter().enumerate();
        let mut returns = returns.filter(|(_, track)| track.role == TrackRole::Return);
        if let Some((index, _)) = returns.nth(MAX_RETURNS) {
            return Err((Host::Track(index + 1), RoutingError::TooManyReturns));
        }
        if let Some((host, _)) = self.keyed().nth(MAX_KEYED_DEVICES) {
            return Err((host, RoutingError::TooManyKeys));
        }
        let roles: BTreeMap<TrackId, TrackRole> = self
            .tracks
            .iter()
            .map(|track| (track.id, track.role))
            .collect();
        let numbered = || (1..).zip(&self.tracks);
        for (number, track) in numbered() {
            Self::check_targets(track, &roles).map_err(|error| (Host::Track(number), error))?;
        }
        if let Some((host, key)) = self.keyed().find(|(_, key)| !roles.contains_key(key)) {
            return Err((host, RoutingError::NoSuchKey(key)));
        }
        let looping = Graph::of(self).looping();
        if let Some(track) = looping.and_then(|at| self.tracks.get(at)) {
            let number = looping.unwrap_or(0) + 1;
            return Err((Host::Track(number), RoutingError::Loop(track.id)));
        }
        for (number, track) in numbered() {
            let height = self.height(track, MAX_GROUP_DEPTH);
            self.check_nesting(track, height, &[], track.output)
                .map_err(|error| (Host::Track(number), error))?;
        }
        Ok(())
    }

    /// `track` の出力とセンドの、1 度ずつ見るだけで分かること。
    fn check_targets(
        track: &Track,
        roles: &BTreeMap<TrackId, TrackRole>,
    ) -> Result<(), RoutingError> {
        let is = |id: &TrackId, role| roles.get(id) == Some(&role);
        if let Some(group) = &track.output {
            if track.role == TrackRole::Return {
                return Err(RoutingError::ReturnIntoGroup);
            }
            if !is(group, TrackRole::Group) {
                return Err(RoutingError::NotAGroup(*group));
            }
        }
        if !track.sends.is_sorted_by(|a, b| a.to < b.to) {
            return Err(RoutingError::Unordered(track.id));
        }
        for send in &track.sends {
            if !is(&send.to, TrackRole::Return) {
                return Err(RoutingError::NotAReturn(send.to));
            }
            MixParam::VolumeDb.check(send.level_db)?;
        }
        Ok(())
    }

    /// ID が `id` のグループの中身 (入れ子の中も) と、そのグループ。中のものが先に並ぶ。グループでなければ、それだけ。
    pub(crate) fn with_members(&self, id: TrackId) -> Vec<TrackId> {
        let mut all = vec![id];
        let mut at = 0;
        while let Some(group) = all.get(at).copied() {
            let members = self.tracks.iter().filter(|t| t.output == Some(group));
            all.extend(members.map(|member| member.id));
            at += 1;
        }
        all.reverse();
        all
    }

    /// どの音の道が開いているか (トラックの並び順)。
    ///
    /// ソロが 1 本でもあれば (ミュートしていても数える)、開くのは **ソロのものを通る道だけ**: 音が、ソロのものから来ているか、
    /// ソロのものへ向かっているか。だから:
    ///
    /// - トラックのソロ: そのトラックと、通っていくグループと、送り先のリターンが聞こえる。ほかのトラックは、センドも黙る。
    /// - グループのソロ: 中身がすべてソロなのと同じ。
    /// - リターンのソロ: ほかのものは直接には聞こえず、そのリターンへ送る音だけが通る。
    /// - リターンは、トラックやグループのソロでは黙らない (solo-safe)。黙るのは、別のリターンがソロのときだけ。
    ///
    /// ミュートは、出力と、ストリップのあとから送るセンドを閉じる。前から送るセンド (`pre`) は、ミュートしても送り続ける。
    ///
    /// オフは、どちらとも別に決まる: 自分か、入っているグループのどれかがオフなら、オフ。オフのトラックのソロも、ソロとして数える。
    #[must_use]
    pub fn heard(&self) -> Vec<Heard> {
        let solo = self.any_solo();
        let mut soloed: Vec<TrackId> = Vec::new();
        for track in self.tracks.iter().filter(|track| track.strip.soloed) {
            soloed.extend(self.with_members(track.id));
        }
        let return_solo = self
            .tracks
            .iter()
            .any(|track| track.role == TrackRole::Return && track.strip.soloed);
        // ソロのものから来る音が通るところ (下流) と、ソロのものへ向かう音が通るところ (上流)。
        let (mut from, mut toward) = (soloed.clone(), soloed);
        let mut at = 0;
        while let Some(id) = from.get(at).copied() {
            for next in self.track_of(id).into_iter().flat_map(targets) {
                if !from.contains(&next) {
                    from.push(next);
                }
            }
            at += 1;
        }
        let mut at = 0;
        while let Some(id) = toward.get(at).copied() {
            for track in &self.tracks {
                if !toward.contains(&track.id) && targets(track).any(|target| target == id) {
                    toward.push(track.id);
                }
            }
            at += 1;
        }
        let mut off: Vec<TrackId> = Vec::new();
        for track in self.tracks.iter().filter(|track| track.strip.off) {
            off.extend(self.with_members(track.id));
        }
        let of = |track: &Track| {
            let safe = track.role == TrackRole::Return && !return_solo;
            let carries = !solo || safe || from.contains(&track.id);
            let open = |to: Option<TrackId>| carries || to.is_some_and(|to| toward.contains(&to));
            let live = !track.strip.muted;
            let sends = track.sends.iter();
            Heard {
                off: off.contains(&track.id),
                output: live && open(track.output),
                sends: sends
                    .map(|send| (live || send.pre) && open(Some(send.to)))
                    .collect(),
            }
        };
        self.tracks.iter().map(of).collect()
    }
}

/// `track` と、`track` に音が着くもの (中身・送り元・鍵。そのまた先も)。
pub(crate) fn feeding(project: &Project, track: TrackId) -> Vec<TrackId> {
    Graph::of(project).around(track, false)
}

/// `track` の音が次に入るもの (マスターを除く)。
fn targets(track: &Track) -> impl Iterator<Item = TrackId> + '_ {
    track
        .output
        .into_iter()
        .chain(track.sends.iter().map(|send| send.to))
}
