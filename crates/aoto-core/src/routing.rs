//! 音の行き先: トラックの役割 ([`TrackRole`])、出力 (マスターかグループ)、センド ([`TrackSend`])。
//!
//! # 役割
//!
//! リターンもグループも、トラックと同じ型 ([`crate::Track`]) で、同じストリップとデバイスチェーンを持つ。違うのは役割だけ:
//!
//! | 役割 | クリップと音源 | 音の入口 | 出力 |
//! | --- | --- | --- | --- |
//! | `track` | ある | 音源 | マスターかグループ |
//! | `group` | ない | メンバーの出力の和 | マスターか、別のグループ |
//! | `return` | ない | センドの和 | いつもマスター |
//!
//! 役割は作るときに決まり、変わらない。番号 (1 始まり) と上限 ([`crate::MAX_TRACKS`]) は、3 つの役割を通して 1 つ。
//!
//! # 輪はできない
//!
//! 出力の先はグループだけで、グループは [`MAX_GROUP_DEPTH`] 段まで。センドの先はリターンだけで、リターンからリターンへは、
//! 輪にならないかぎり送れる。リターンの出力はグループに入らないので、輪は「グループどうし」か「リターンどうし」にしかできない。
//! その 2 つを、変更を適用するたびに確かめる ([`Project::check_routing`]): コマンドも、バッチも、Undo も、ファイルも、同じところを通る。
//!
//! # ソロ
//!
//! ソロがあるあいだ聞こえるのは、ソロのものを通る道だけ ([`Project::heard`])。

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::command::CommandError;
use crate::ids::TrackId;
use crate::mixer::{MixError, MixParam};
use crate::project::{check_track_count, Project, SameBits, Track};

/// グループの入れ子の深さの上限 (いちばん外のグループが 1 段め)。
pub const MAX_GROUP_DEPTH: usize = 8;

/// リターンの数の上限。
pub const MAX_RETURNS: usize = 12;

/// トラックの役割。作るときに決まり、変わらない。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum TrackRole {
    /// クリップを鳴らすトラック。
    #[default]
    Track,
    /// センドを受け取る。
    Return,
    /// メンバーの出力を集める。
    Group,
}

impl TrackRole {
    /// クリップと音源を持つか。
    #[must_use]
    pub const fn has_clips(self) -> bool {
        matches!(self, Self::Track)
    }
}

impl std::fmt::Display for TrackRole {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Track => "track",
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
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum RoutingError {
    #[error("{0} is not a group: the output of a track goes to the master or to a group (make one with group-add)")]
    NotAGroup(TrackId),
    #[error("{0} is not a return: a send goes to a return (make one with return-add)")]
    NotAReturn(TrackId),
    #[error("a return always plays into the master: it cannot go into a group")]
    ReturnIntoGroup,
    #[error("{0} would feed itself: groups and returns cannot form a loop")]
    Loop(TrackId),
    #[error("groups nest at most {MAX_GROUP_DEPTH} deep")]
    TooDeep,
    #[error("a project holds at most {MAX_RETURNS} returns")]
    TooManyReturns,
    #[error("the sends of {0} are not in order: one per return, by the id of the return")]
    Unordered(TrackId),
    #[error("{from} has no send to {to}: make one with send-set")]
    NoSuchSend { from: TrackId, to: TrackId },
    #[error("send level: {0}")]
    Level(#[from] MixError),
}

/// 同じ理由で断られる行き先。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct RefusedTargets {
    /// 選んだときに、コマンドが断る文 ([`RoutingError`])。
    pub reason: String,
    pub to: Vec<TrackId>,
}

/// トラック 1 本の、つなげない行き先 ([`Project::refused_routes`])。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct RefusedRoutes {
    pub track: TrackId,
    /// 出力を入れられないグループ。
    pub outputs: Vec<RefusedTargets>,
    /// 送れないリターン。
    pub sends: Vec<RefusedTargets>,
}

/// いまは足せない役割 ([`Project::refused_adds`])。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct RefusedAdd {
    pub role: TrackRole,
    /// 足したときに、コマンドが断る文。
    pub reason: String,
}

/// `targets` を 1 つずつ `check` し、断られるものを、理由ごとにまとめる。
fn refused(
    targets: &[TrackId],
    check: impl Fn(TrackId) -> Result<(), RoutingError>,
) -> Vec<RefusedTargets> {
    let mut all: Vec<RefusedTargets> = Vec::new();
    for to in targets.iter().copied() {
        let Err(error) = check(to) else { continue };
        let reason = error.to_string();
        match all.iter_mut().find(|one| one.reason == reason) {
            Some(same) => same.to.push(to),
            None => all.push(RefusedTargets {
                reason,
                to: vec![to],
            }),
        }
    }
    all
}

/// ミュートとソロから決まる、トラック 1 本の音の道が開いているか ([`Project::heard`])。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Heard {
    /// 出力 (マスターかグループへ)。
    pub output: bool,
    /// センドごと ([`Track::sends`] の順)。
    pub sends: Vec<bool>,
}

impl Track {
    /// 役割にないものを持っていないか: スロットの数と録音待ち (チェーンは [`crate::devices::check_chain`])。
    /// トラックを戻す変更も、切り替えの変更も、ファイルの検査も、ここを通る。
    pub(crate) fn check_role(&self, scenes: usize) -> Result<(), String> {
        if self.strip.armed && !self.role.has_clips() {
            return Err(format!("a {} cannot be armed", self.role));
        }
        if self.clips.len() != self.slots(scenes) {
            return Err(format!(
                "a track needs one clip slot per scene (a return or a group: none), but it has {} slots for {scenes} scenes",
                self.clips.len()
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
        self.check_nesting(track, self.height(track, MAX_GROUP_DEPTH), group)
    }

    /// [`Project::check_output`] の中身。`height` は、`track` から中の段の数: 行き先を変えても同じなので、1 度だけ数える。
    fn check_nesting(
        &self,
        track: &Track,
        height: usize,
        group: Option<TrackId>,
    ) -> Result<(), RoutingError> {
        let Some(group) = group else {
            return Ok(());
        };
        if track.role == TrackRole::Return {
            return Err(RoutingError::ReturnIntoGroup);
        }
        // 外へたどる。通ったところに戻れば輪 (ファイルから来たものでは、自分を通らない輪もある)。
        let mut path = vec![track.id];
        let mut next = Some(group);
        while let Some(id) = next {
            let outer = self.track_of(id);
            let outer = outer.filter(|outer| outer.role == TrackRole::Group);
            let outer = outer.ok_or(RoutingError::NotAGroup(id))?;
            if path.contains(&id) {
                return Err(RoutingError::Loop(id));
            }
            path.push(id);
            next = outer.output;
        }
        // 自分の外の段と、自分から中の段。
        if path.len() - 1 + height > MAX_GROUP_DEPTH {
            return Err(RoutingError::TooDeep);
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
        let target = self.track_of(to);
        if target.is_none_or(|target| target.role != TrackRole::Return) {
            return Err(RoutingError::NotAReturn(to));
        }
        if track.role != TrackRole::Return {
            // センドが戻ってくることはない。
            return Ok(());
        }
        // センドの先はリターンだけなので、`to` から先へたどって自分に戻れば輪。
        let mut seen = vec![to];
        let mut at = 0;
        while let Some(id) = seen.get(at).copied() {
            if id == track.id {
                return Err(RoutingError::Loop(id));
            }
            let sends = self.track_of(id).into_iter().flat_map(|t| &t.sends);
            for send in sends {
                if !seen.contains(&send.to) {
                    seen.push(send.to);
                }
            }
            at += 1;
        }
        Ok(())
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
        let routes = self.tracks.iter().map(|track| {
            let height = self.height(track, MAX_GROUP_DEPTH);
            RefusedRoutes {
                track: track.id,
                outputs: refused(&groups, |to| self.check_nesting(track, height, Some(to))),
                sends: refused(&returns, |to| self.check_send(track, to)),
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

    /// いまは足せない役割と、その理由。答えるのは、`track-add`・`return-add`・`group-add` が通る検査そのもの。
    #[must_use]
    pub fn refused_adds(&self) -> Vec<RefusedAdd> {
        let roles = [TrackRole::Track, TrackRole::Return, TrackRole::Group];
        let refused = roles.into_iter().filter_map(|role| {
            let reason = self.check_room(role).err()?.to_string();
            Some(RefusedAdd { role, reason })
        });
        refused.collect()
    }

    /// すべての出力とセンドが決まりどおりか (宛先がある、輪がない、深すぎない、値が範囲の中)。
    ///
    /// ファイルから来たものは、いくらでも大きいことがある。だから、1 度ずつ見るだけで分かること (数、重なり、宛先の種類、値) を
    /// 先に見る。輪と深さをたどるのは、そのあと: センドがどれもリターンへの 1 つずつなら、たどる道は [`MAX_RETURNS`] で抑えられる。
    ///
    /// # Errors
    ///
    /// 決まりに反する最初の 1 つと、そのトラックの番号 (1 始まり)。
    pub(crate) fn check_routing(&self) -> Result<(), (usize, RoutingError)> {
        let returns = self.tracks.iter().enumerate();
        let mut returns = returns.filter(|(_, track)| track.role == TrackRole::Return);
        if let Some((index, _)) = returns.nth(MAX_RETURNS) {
            return Err((index + 1, RoutingError::TooManyReturns));
        }
        let roles: BTreeMap<TrackId, TrackRole> = self
            .tracks
            .iter()
            .map(|track| (track.id, track.role))
            .collect();
        let numbered = || (1..).zip(&self.tracks);
        for (number, track) in numbered() {
            Self::check_targets(track, &roles).map_err(|error| (number, error))?;
        }
        for (number, track) in numbered() {
            let here = |error| (number, error);
            self.check_output(track, track.output).map_err(here)?;
            for send in &track.sends {
                self.check_send(track, send.to).map_err(here)?;
            }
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

    /// ミュートとソロから決まる、どの音の道が開いているか (トラックの並び順)。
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
        let of = |track: &Track| {
            let safe = track.role == TrackRole::Return && !return_solo;
            let carries = !solo || safe || from.contains(&track.id);
            let open = |to: Option<TrackId>| carries || to.is_some_and(|to| toward.contains(&to));
            let live = !track.strip.muted;
            let sends = track.sends.iter();
            Heard {
                output: live && open(track.output),
                sends: sends
                    .map(|send| (live || send.pre) && open(Some(send.to)))
                    .collect(),
            }
        };
        self.tracks.iter().map(of).collect()
    }
}

/// `track` の音が次に入るもの (マスターを除く)。
fn targets(track: &Track) -> impl Iterator<Item = TrackId> + '_ {
    track
        .output
        .into_iter()
        .chain(track.sends.iter().map(|send| send.to))
}
