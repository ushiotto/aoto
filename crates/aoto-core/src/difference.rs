//! まとめて実行した段を、前の状態と後の状態の違いにする。
//!
//! 変更を並べたままにすると、途中だけにあったものが中身ごと残り、小さな曲でもファイルに入らなくなる (#260)。そこで、段が**同じものに 2 度
//! 触った**とき ([`tangled`]。丸ごと来たものの中を直すのも、2 度めと数える) だけ、前から後へ 1 度で行く変更の並びを作り直す ([`joined`])。
//! そうでない段は、並べたままでも、前と後にあるものの数と中身より大きくならない。
//!
//! # 道順
//!
//! [`Walk`] は、前の状態の写しを、変更を 1 つずつ当てながら後の状態へ進める。変更は当てるたびに検査されるので、順番には決まりがある:
//!
//! 1. **下り**: なくなるもの・置き直すものを、使う側から外す (名指し、クリップ、割り当て、線と LFO、行き先、デバイス、トラック、シーン、アセット)。
//! 2. **上り**: 現れるもの・変わるものを、使われる側から入れる (下りの逆)。
//!
//! 下りの途中は前の状態の一部、上りの途中は後の状態の一部なので、行き先の輪や数の上限に、途中だけで当たることはない。動かないクリップの中身は、
//! ノートと線を 1 つずつ直す。丸ごと入れ替えるほうが小さければ、外して置き直す。
//!
//! 着いた先が後の状態とビットまで同じで、逆にたどれば前の状態に戻るときだけ、その並びを使う。

use std::collections::{BTreeMap, BTreeSet, HashSet};

use crate::assets::AssetSlot;
use crate::change::{apply_all, broken, line_change, Change, Direction, Places};
use crate::command::CommandError;
use crate::devices::{Device, DeviceSettings};
use crate::envelope::{line_to, Envelope};
use crate::ids::{
    AssetId, ClipId, DeviceId, Host, LfoId, MacroId, MappingId, NoteId, PadId, SceneId, TrackId,
};
use crate::launch::ClipLaunchSettings;
use crate::lfo::Lfo;
use crate::macros;
use crate::mixer::{Master, MixParam, Strip, Switch};
use crate::pads::Pad;
use crate::project::{Clip, ClipContent, Note, Project, SameBits, Scene, Track};
use crate::racks::Rack;
use crate::song::{ClipAt, Moved, Placement, SongPlace};
use crate::target::LineTarget;

/// 変更が触るもの 1 つ。位置で指すものは、段の中で同じものを指し続ける: トラックは末尾にしか足されず、触ったスロットより前に
/// シーンの入る段と、シーンの消える段・動く段は、いつも作り直す ([`tangled`])。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Thing {
    Tempo,
    Tempos,
    Signatures,
    Transport,
    Launch,
    MasterVolume,
    Track(TrackId),
    Name(usize),
    Order(Host<usize>),
    Device(DeviceId),
    Bypass(DeviceId),
    Param(DeviceId, ParamName),
    Sample(DeviceId),
    Table(DeviceId),
    Pad(PadId),
    PadParam(PadId, ParamName),
    Key(DeviceId),
    Racks(Host<TrackId>),
    MacroValue(MacroId),
    Output(TrackId),
    Send(TrackId, TrackId),
    Strip(TrackId, MixParam),
    Switch(TrackId, Switch),
    Monitor(TrackId),
    Scene(SceneId),
    SceneName(SceneId),
    SceneFollow(SceneId),
    Asset(AssetId),
    Mapping(MappingId),
    Lfo(LfoId),
    Clip(ClipId),
    Slot(usize, usize),
    Length(usize, ClipAt),
    Audio(usize, ClipAt),
    ClipLaunch(usize, usize),
    Line(ClipId, LineTarget),
    SongLine(Host<TrackId>, LineTarget),
    Note(NoteId),
}

type ParamName = crate::parameters::ParamId;

/// `at` にあるクリップ。
const fn place(track: usize, at: ClipAt) -> Thing {
    match at {
        ClipAt::Scene(scene) => Thing::Slot(track, scene),
        ClipAt::Clip(clip) => Thing::Clip(clip),
    }
}

/// `change` が触るものと、中身を直されるクリップ。クリップを丸ごと入れ替える変更は、[`whole`] が答える。
fn touched(change: &Change) -> (Option<Thing>, Option<Thing>) {
    let own = match change {
        Change::Tempo { .. } => Thing::Tempo,
        Change::Tempos { .. } => Thing::Tempos,
        Change::Signatures { .. } => Thing::Signatures,
        Change::Transport { .. } => Thing::Transport,
        Change::Launch { .. } => Thing::Launch,
        Change::MasterVolume { .. } => Thing::MasterVolume,
        Change::TrackAdded { value, .. } | Change::TrackRemoved { value, .. } => {
            Thing::Track(value.id)
        }
        Change::TrackName { track, .. } => Thing::Name(*track),
        Change::DeviceMoved { track, .. } => Thing::Order(*track),
        Change::DeviceAdded { value, .. } | Change::DeviceRemoved { value, .. } => {
            Thing::Device(value.id)
        }
        Change::DeviceBypass { device_id, .. } => Thing::Bypass(*device_id),
        Change::Param {
            device_id, param, ..
        } => Thing::Param(*device_id, *param),
        Change::Sample { device_id, .. } => Thing::Sample(*device_id),
        Change::Table { device_id, .. } => Thing::Table(*device_id),
        Change::Key { device_id, .. } => Thing::Key(*device_id),
        Change::Pad { before, after, .. } => {
            let own = before.as_ref().or(after.as_ref());
            return (own.map(|own| Thing::Pad(own.id)), None);
        }
        // 足したパッドの値を直すのは、2 度め。
        Change::PadParam { pad_id, param, .. } => {
            let inside = Thing::Pad(*pad_id);
            return (Some(Thing::PadParam(*pad_id, *param)), Some(inside));
        }
        Change::Racks { track_id, .. } => Thing::Racks(*track_id),
        Change::MacroValue { macro_id, .. } => Thing::MacroValue(*macro_id),
        Change::Output { track_id, .. } => Thing::Output(*track_id),
        Change::Send { track_id, to, .. } => Thing::Send(*track_id, *to),
        Change::StripValue {
            track_id, param, ..
        } => Thing::Strip(*track_id, *param),
        Change::StripSwitch {
            track_id, switch, ..
        } => Thing::Switch(*track_id, *switch),
        Change::StripMonitor { track_id, .. } => Thing::Monitor(*track_id),
        Change::SceneAdded { value, .. } | Change::SceneRemoved { value, .. } => {
            Thing::Scene(value.id)
        }
        // 足したシーンの名前を直すのは、2 度め。
        Change::SceneName { scene_id, .. } => {
            return (
                Some(Thing::SceneName(*scene_id)),
                Some(Thing::Scene(*scene_id)),
            );
        }
        Change::SceneFollow { scene_id, .. } => {
            return (
                Some(Thing::SceneFollow(*scene_id)),
                Some(Thing::Scene(*scene_id)),
            );
        }
        // [`tangled`] が、その前に答える。
        Change::SceneMoved { .. } | Change::TrackMoved { .. } => return (None, None),
        Change::AssetAdded { value, .. } | Change::AssetRemoved { value, .. } => {
            Thing::Asset(value.id)
        }
        Change::AssetReplaced { asset_id, .. } => Thing::Asset(*asset_id),
        Change::MappingAdded { value, .. } | Change::MappingRemoved { value, .. } => {
            Thing::Mapping(value.id)
        }
        Change::MappingChanged { before, .. } => Thing::Mapping(before.id),
        Change::SongLine {
            track_id, target, ..
        } => Thing::SongLine(*track_id, *target),
        Change::Lfo { before, after, .. } => {
            return (
                before
                    .as_ref()
                    .or(after.as_ref())
                    .map(|own| Thing::Lfo(own.id)),
                None,
            );
        }
        Change::Slot { .. } | Change::Song { .. } | Change::SongMoved { .. } => {
            return (None, None)
        }
        Change::ClipLength { track, at, .. } => {
            return (Some(Thing::Length(*track, *at)), Some(place(*track, *at)));
        }
        Change::ClipAudio { track, at, .. } => {
            return (Some(Thing::Audio(*track, *at)), Some(place(*track, *at)));
        }
        Change::ClipLaunch { track, scene, .. } => {
            let clip = Thing::Slot(*track, *scene);
            return (Some(Thing::ClipLaunch(*track, *scene)), Some(clip));
        }
        Change::Envelope {
            clip_id, target, ..
        } => {
            let line = Thing::Line(*clip_id, *target);
            return (Some(line), Some(Thing::Clip(*clip_id)));
        }
        Change::NoteAdded {
            track, at, value, ..
        }
        | Change::NoteRemoved {
            track, at, value, ..
        } => return (Some(Thing::Note(value.id)), Some(place(*track, *at))),
        Change::Note {
            track, at, before, ..
        } => return (Some(Thing::Note(before.id)), Some(place(*track, *at))),
    };
    (Some(own), None)
}

/// `change` が丸ごと入れ替えるクリップと、その場所。
fn whole(change: &Change) -> BTreeSet<WholeClip> {
    match change {
        Change::Slot {
            track,
            scene,
            before,
            after,
        } => {
            let clips = [before, after].into_iter().flatten();
            let clips = clips.map(|own| WholeClip::Clip(own.id));
            clips.chain([WholeClip::Slot(*track, *scene)]).collect()
        }
        Change::Song { removed, added, .. } => {
            let all = removed.iter().chain(added);
            all.map(|own| WholeClip::Clip(own.clip.id)).collect()
        }
        _ => BTreeSet::new(),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum WholeClip {
    Clip(ClipId),
    Slot(usize, usize),
}

impl From<WholeClip> for Thing {
    fn from(own: WholeClip) -> Self {
        match own {
            WholeClip::Clip(clip) => Self::Clip(clip),
            WholeClip::Slot(track, scene) => Self::Slot(track, scene),
        }
    }
}

/// `change` が直すものを持つトラック。
fn owner(change: &Change) -> Option<Owner> {
    let number = |host: &Host<usize>| match host {
        Host::Master => None,
        Host::Track(track) => Some(Owner::Number(*track)),
    };
    let id = |host: &Host<TrackId>| match host {
        Host::Master => None,
        Host::Track(track) => Some(Owner::Id(*track)),
    };
    match change {
        Change::TrackName { track, .. }
        | Change::Slot { track, .. }
        | Change::ClipLength { track, .. }
        | Change::ClipAudio { track, .. }
        | Change::ClipLaunch { track, .. }
        | Change::NoteAdded { track, .. }
        | Change::NoteRemoved { track, .. }
        | Change::Note { track, .. } => Some(Owner::Number(*track)),
        Change::DeviceAdded { track, .. }
        | Change::DeviceRemoved { track, .. }
        | Change::DeviceMoved { track, .. } => number(track),
        Change::DeviceBypass { track_id, .. }
        | Change::Param { track_id, .. }
        | Change::Sample { track_id, .. }
        | Change::Table { track_id, .. }
        | Change::Key { track_id, .. }
        | Change::Racks { track_id, .. }
        | Change::MacroValue { track_id, .. }
        | Change::SongLine { track_id, .. }
        | Change::Lfo { track_id, .. } => id(track_id),
        Change::Output { track_id, .. }
        | Change::Send { track_id, .. }
        | Change::StripValue { track_id, .. }
        | Change::StripSwitch { track_id, .. }
        | Change::StripMonitor { track_id, .. }
        | Change::Pad { track_id, .. }
        | Change::PadParam { track_id, .. }
        | Change::Song { track_id, .. } => Some(Owner::Id(*track_id)),
        // クリップの線は、クリップで見る。ほかは、トラックの外。
        Change::Envelope { .. }
        | Change::SongMoved { .. }
        | Change::Tempo { .. }
        | Change::Tempos { .. }
        | Change::Signatures { .. }
        | Change::Transport { .. }
        | Change::Launch { .. }
        | Change::MasterVolume { .. }
        | Change::TrackAdded { .. }
        | Change::TrackRemoved { .. }
        | Change::TrackMoved { .. }
        | Change::SceneAdded { .. }
        | Change::SceneRemoved { .. }
        | Change::SceneName { .. }
        | Change::SceneFollow { .. }
        | Change::SceneMoved { .. }
        | Change::AssetAdded { .. }
        | Change::AssetRemoved { .. }
        | Change::AssetReplaced { .. }
        | Change::MappingAdded { .. }
        | Change::MappingRemoved { .. }
        | Change::MappingChanged { .. } => None,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Owner {
    Number(usize),
    Id(TrackId),
}

/// `changes` を作り直すか。どれでもなければ、並べたままで大きさは前と後の中身で決まる。
///
/// - 同じものに 2 度触る: 途中だけにあったものは、現れるときと消えるときの 2 度、触られている。
/// - 触ったあとのクリップを丸ごと入れ替える。
/// - この段で丸ごと来たクリップかトラックの、中を直す: 来たときの中身を、来た変更が覚えている。中のものには 1 度しか触らなくても、
///   直す前のものは、前にも後にもない。
/// - トラックかシーンを消すか、動かす。シーンを、触ったスロットより前に挿す: スロットの番号が、途中で別のものを指すようになる。
pub(crate) fn tangled(changes: &[Change]) -> bool {
    let mut seen = HashSet::with_capacity(changes.len());
    let mut clips = HashSet::new();
    let (mut new_clips, mut new_tracks) = (HashSet::new(), HashSet::new());
    changes.iter().any(|change| {
        if matches!(
            change,
            Change::TrackRemoved { .. }
                | Change::TrackMoved { .. }
                | Change::SceneRemoved { .. }
                | Change::SceneMoved { .. }
        ) {
            return true;
        }
        let (own, inside) = touched(change);
        let in_new = inside.is_some_and(|own| new_clips.contains(&own))
            || owner(change).is_some_and(|own| new_tracks.contains(&own));
        if in_new {
            return true;
        }
        if let Change::TrackAdded { track, value } = change {
            new_tracks.extend([Owner::Number(*track), Owner::Id(value.id)]);
            new_clips.extend(value.every_clip().map(|own| Thing::Clip(own.id)));
        }
        if let Change::SceneAdded { scene, value } = change {
            let below = |own: &Thing| matches!(own, Thing::Slot(_, at) if at >= scene);
            if clips.iter().any(below) {
                return true;
            }
            new_clips.insert(Thing::Scene(value.id));
        }
        if let Change::SongMoved { moved } = change {
            // 中身は覚えていないので、このあとに中を直しても、2 度めではない。`any` で終わらせないのは、下と同じわけ。
            let mut again = false;
            for own in moved {
                again |= !clips.insert(Thing::Clip(own.clip_id));
            }
            return again;
        }
        clips.extend(inside);
        let again = own.is_some_and(|own| !seen.insert(own));
        // `any` で終わらせない: 残りも入れる。
        let mut again_whole = false;
        for clip in whole(change) {
            new_clips.insert(clip.into());
            again_whole |= !clips.insert(clip.into());
        }
        again || again_whole
    })
}

/// `project` に当て終えた `changes` を、同じ働きの、前と後の違いだけの並びにしたもの。作れなければ `None`: 起きないはずのことで、呼ぶ側は、
/// もとの並びを使い (大きいが正しい)、数える ([`crate::Session::unjoined_steps`])。
pub(crate) fn joined(changes: &[Change], project: &Project) -> Option<Vec<Change>> {
    let mut before = project.clone();
    apply_all(changes, &mut before, Direction::Back).ok()?;
    let mut walk = Walk {
        stays: staying(&before, project),
        moved: moved(&before, project),
        later: places(project).map(|(clip, _)| clip.id).collect(),
        state: before.clone(),
        before: &before,
        after: project,
        places: Places::default(),
        changes: Vec::new(),
    };
    walk.down().and_then(|()| walk.up()).ok()?;
    let Walk {
        mut state, changes, ..
    } = walk;
    if state != *project {
        return None;
    }
    apply_all(&changes, &mut state, Direction::Back).ok()?;
    (state == before).then_some(changes)
}

/// 実行の途中の段。溜めた変更が `limit` バイトを超えたら、途中でも違いにする: 長い段でも、使うメモリは中身の大きさで決まる。
#[derive(Debug)]
pub(crate) struct Pending {
    changes: Vec<Change>,
    bytes: usize,
    limit: usize,
    /// クリップに触ったトラックと、線を書いたクリップ ([`near`])。
    tracks: BTreeSet<TrackId>,
    lines: BTreeSet<ClipId>,
    /// 違いにできず、並べたまま残した回数。
    unjoined: u64,
}

/// `project` の、`tracks` と、`lines` のどれかがいるトラックのほかは、クリップを空にした写し。
///
/// 仕事を、文書の大きさではなく、触ったところの大きさで決めるため。触ったトラックを数え落としていれば、変更を取り消すところで合わず、
/// 違いにはしない。
fn near(project: &Project, tracks: &BTreeSet<TrackId>, lines: &BTreeSet<ClipId>) -> Project {
    let drawn =
        |own: &Track| !lines.is_empty() && own.every_clip().any(|own| lines.contains(&own.id));
    let own = project.tracks.iter().map(|own| {
        if tracks.contains(&own.id) || drawn(own) {
            return own.clone();
        }
        Track {
            id: own.id,
            name: own.name.clone(),
            role: own.role,
            output: own.output,
            sends: own.sends.clone(),
            devices: own.devices.clone(),
            racks: own.racks.clone(),
            pads: own.pads.clone(),
            strip: own.strip,
            clips: vec![None; own.clips.len()],
            lfos: own.lfos.clone(),
            song: Vec::new(),
            lines: own.lines.clone(),
        }
    });
    Project {
        tempo: project.tempo,
        tempos: project.tempos.clone(),
        signatures: project.signatures.clone(),
        transport: project.transport,
        launch: project.launch,
        master: project.master.clone(),
        tracks: own.collect(),
        scenes: project.scenes.clone(),
        assets: project.assets.clone(),
        mappings: project.mappings.clone(),
    }
}

impl Pending {
    pub(crate) const fn new(limit: usize) -> Self {
        Self {
            changes: Vec::new(),
            bytes: 0,
            limit,
            tracks: BTreeSet::new(),
            lines: BTreeSet::new(),
            unjoined: 0,
        }
    }

    /// これまでの変更。
    pub(crate) fn changes(&self) -> &[Change] {
        &self.changes
    }

    /// クリップに触る変更なら、そのトラックか、クリップを覚える。番号は、当て終えた `project` でのもの。
    fn remember(&mut self, change: &Change, project: &Project) {
        match change {
            Change::Slot { track, .. }
            | Change::ClipLength { track, .. }
            | Change::ClipAudio { track, .. }
            | Change::ClipLaunch { track, .. }
            | Change::NoteAdded { track, .. }
            | Change::NoteRemoved { track, .. }
            | Change::Note { track, .. } => {
                let own = track.checked_sub(1).and_then(|at| project.tracks.get(at));
                self.tracks.extend(own.map(|own| own.id));
            }
            Change::Song { track_id, .. } => {
                self.tracks.insert(*track_id);
            }
            Change::SongMoved { moved } => {
                let places = moved.iter().flat_map(|own| [own.before, own.after]);
                self.tracks.extend(places.map(|own| own.track_id));
            }
            Change::TrackAdded { value, .. } | Change::TrackRemoved { value, .. } => {
                self.tracks.insert(value.id);
            }
            Change::Envelope { clip_id, .. } => {
                self.lines.insert(*clip_id);
            }
            _ => {}
        }
    }

    /// `project` に当て終えた、コマンド 1 つぶんの変更を足す。
    pub(crate) fn add(&mut self, planned: Vec<Change>, project: &Project) {
        for change in &planned {
            self.remember(change, project);
        }
        self.bytes += planned.iter().map(Change::bytes).sum::<usize>();
        self.changes.extend(planned);
        if self.bytes > self.limit {
            self.join(project);
            // 残りがもともと大きい段を、コマンドのたびに作り直さない。
            self.limit = self.limit.max(self.bytes.saturating_mul(2));
        }
    }

    fn join(&mut self, project: &Project) {
        if !tangled(&self.changes) {
            return;
        }
        let project = near(project, &self.tracks, &self.lines);
        match joined(&self.changes, &project) {
            Some(changes) => {
                self.bytes = changes.iter().map(Change::bytes).sum();
                self.changes = changes;
            }
            None => self.unjoined += 1,
        }
    }

    /// 履歴に残す変更と、違いにできなかった回数。`several` は、コマンドが 2 つ以上のとき: 1 つなら、もとの並びがそのまま違い。
    pub(crate) fn close(mut self, project: &Project, several: bool) -> (Vec<Change>, u64) {
        if several {
            self.join(project);
        }
        (self.changes, self.unjoined)
    }
}

/// クリップのいる場所。同じでなければ、動いた。
#[derive(Debug, Clone, Copy, PartialEq)]
enum Spot {
    Slot(TrackId, SceneId),
    Song(SongPlace, Option<ClipId>),
}

/// すべてのクリップと、いる場所。
fn places(project: &Project) -> impl Iterator<Item = (&Clip, Spot)> {
    project.tracks.iter().flat_map(|track| {
        let slots = track.clips.iter().zip(&project.scenes);
        let slots = slots.filter_map(|(clip, scene)| {
            let clip = clip.as_ref()?;
            Some((clip, Spot::Slot(track.id, scene.id)))
        });
        let song = track
            .song
            .iter()
            .map(|own| (&own.clip, Spot::Song(own.place(track.id), own.stem)));
        slots.chain(song)
    })
}

/// 前にも後にも曲にいて、場所だけを書き換えて行けるクリップと、その場所。場所が同じものは入れない。
///
/// 別のトラックへ行くのは、前にも後にもある線の先が、発つトラックに後まで残るときだけ: 行くのは、デバイスを置き終えてから。
fn moved(before: &Project, after: &Project) -> Vec<Moved> {
    let old: BTreeMap<ClipId, (TrackId, &Placement)> = song(before).collect();
    let all = song(after).filter_map(|(id, (to, own))| {
        let (from, was) = old.get(&id)?;
        let (leaves, _) = (after.track_of(*from)?, before.track_of(to)?);
        let mut lines = own.clip.envelopes.iter().map(|own| own.target);
        let holds = lines.all(|target| {
            was.clip.envelope(target).is_none() || leaves.line_value(target).is_some()
        });
        let moved = Moved {
            clip_id: id,
            before: was.place(*from),
            after: own.place(to),
        };
        (was.stem == own.stem && holds && moved.before != moved.after).then_some(moved)
    });
    all.collect()
}

/// 曲の上のクリップと、そのトラックと、配置。
fn song(project: &Project) -> impl Iterator<Item = (ClipId, (TrackId, &Placement))> {
    let tracks = project.tracks.iter();
    tracks.flat_map(|track| {
        let song = track.song.iter();
        song.map(|own| (own.clip.id, (track.id, own)))
    })
}

/// 前にも後にも同じ場所にいるか、場所だけを書き換えて行けて ([`moved`])、中身を 1 つずつ直すほうが、丸ごと入れ替えるより大きくないクリップ。
fn staying(before: &Project, after: &Project) -> BTreeSet<ClipId> {
    let old: BTreeMap<ClipId, (&Clip, Spot)> = places(before)
        .map(|(clip, spot)| (clip.id, (clip, spot)))
        .collect();
    let moves: BTreeSet<ClipId> = moved(before, after).iter().map(|own| own.clip_id).collect();
    let kept = places(after).filter(|(clip, spot)| {
        let same_place = old.get(&clip.id);
        let same_place = same_place.filter(|(_, was)| was == spot || moves.contains(&clip.id));
        same_place.is_some_and(|(was, _)| was == clip || small_edit(was, clip))
    });
    kept.map(|(clip, _)| clip.id).collect()
}

fn small_edit(before: &Clip, after: &Clip) -> bool {
    let Some(edits) = edits(before, after, (1, ClipAt::Scene(1))) else {
        return false;
    };
    let lines = lines(before, after);
    let bytes: usize = edits.iter().chain(&lines).map(Change::bytes).sum();
    let whole = |before: Option<&Clip>, after: Option<&Clip>| {
        let clip = |own: Option<&Clip>| own.cloned().map(Box::new);
        let change = Change::Slot {
            track: 1,
            scene: 1,
            before: clip(before),
            after: clip(after),
        };
        change.bytes()
    };
    bytes <= whole(Some(before), None) + whole(None, Some(after))
}

/// 同じ場所のクリップの、線と起動の設定のほかを、`before` から `after` にする変更。丸ごと入れ替えるしかなければ `None`。
fn edits(before: &Clip, after: &Clip, (track, at): (usize, ClipAt)) -> Option<Vec<Change>> {
    // `..` を書かない: 項目を足すと、ここで違いの作り方を決めることになる。
    let Clip {
        id: _,
        name,
        length_beats,
        launch: _,
        content,
        envelopes: _,
    } = after;
    if before.name != *name {
        return None;
    }
    let mut changes = Vec::new();
    let length = (!before.length_beats.same_bits(length_beats)).then_some(Change::ClipLength {
        track,
        at,
        before: before.length_beats,
        after: *length_beats,
    });
    let (old, new) = match (&before.content, content) {
        (ClipContent::Notes(old), ClipContent::Notes(new)) => (old, new),
        (ClipContent::Audio(old), ClipContent::Audio(new)) if old.asset == new.asset => {
            changes.extend(length);
            if old != new {
                changes.push(Change::ClipAudio {
                    track,
                    at,
                    before: Box::new(old.clone()),
                    after: Box::new(new.clone()),
                });
            }
            return Some(changes);
        }
        _ => return None,
    };
    let known: BTreeSet<NoteId> = old.iter().map(|own| own.id).collect();
    let left: BTreeSet<NoteId> = new.iter().map(|own| own.id).collect();
    let gone = (1..).zip(old.iter());
    let gone: Vec<(usize, &Note)> = gone.filter(|(_, own)| !left.contains(&own.id)).collect();
    // うしろから: 前のものの番号が、ずれない。
    changes.extend(
        gone.into_iter()
            .rev()
            .map(|(note, own)| Change::NoteRemoved {
                track,
                at,
                note,
                value: own.clone(),
            }),
    );
    let kept = old.iter().filter(|own| left.contains(&own.id));
    let same = new.iter().filter(|own| known.contains(&own.id));
    let pairs: Vec<(&Note, &Note)> = kept.zip(same).collect();
    if pairs.iter().any(|(old, new)| old.id != new.id) {
        return None;
    }
    // 延ばすのはノートを動かす前、縮めるのは後。はみ出すノートのある途中を作らない。
    let grows = *length_beats > before.length_beats;
    changes.extend(length.clone().filter(|_| grows));
    let moved = (1..).zip(pairs).filter(|(_, (old, new))| old != new);
    changes.extend(moved.map(|(note, (old, new))| Change::Note {
        track,
        at,
        note,
        before: old.clone(),
        after: new.clone(),
    }));
    changes.extend(length.filter(|_| !grows));
    let born = (1..).zip(new.iter());
    let born = born.filter(|(_, own)| !known.contains(&own.id));
    changes.extend(born.map(|(note, own)| Change::NoteAdded {
        track,
        at,
        note,
        value: own.clone(),
    }));
    Some(changes)
}

/// `before` の線を `after` の線にする変更。消えるものが先。
fn lines(before: &Clip, after: &Clip) -> Vec<Change> {
    let gone = before.envelopes.iter();
    let gone = gone.filter(|own| after.envelope(own.target).is_none());
    let gone = gone.map(|own| (own.target, Some(own), None));
    let new = after.envelopes.iter();
    let new = new.map(|own| (own.target, before.envelope(own.target), Some(own)));
    let changed = gone.chain(new).filter(|(_, old, new)| old != new);
    changed
        .map(|(target, old, new)| Change::Envelope {
            clip_id: after.id,
            target,
            before: old.cloned(),
            after: new.cloned(),
        })
        .collect()
}

type Step = Result<(), CommandError>;

/// `list` の中の番号 (1 始まり)。
fn number<T>(list: &[T], is: impl Fn(&T) -> bool) -> Result<usize, CommandError> {
    let found = list.iter().position(is).map(|at| at + 1);
    found.ok_or_else(|| broken("the walk lost its way"))
}

/// `new` が `old` と同じパッドで、外さずに直せるか。
fn stays_put(old: &Pad, new: &Pad) -> bool {
    old.id == new.id && old.same_keys(new) && old.sample == new.sample
}

/// トラックが、消えずに残っていてほしいほかのトラック: 出力、センド、鍵の先。
pub(crate) fn relies_on(track: &Track) -> impl Iterator<Item = TrackId> + '_ {
    let sends = track.sends.iter().map(|own| own.to);
    let keys = track.devices.iter().filter_map(|own| own.settings.key());
    track.output.into_iter().chain(sends).chain(keys)
}

/// チェーンの持ち主の、前と後。
struct Rig<'a> {
    host: Host<TrackId>,
    before: &'a [Device],
    after: &'a [Device],
    racks: [&'a Vec<Rack>; 2],
}

/// 前の状態から後の状態への道 (モジュールの「道順」)。
struct Walk<'a> {
    before: &'a Project,
    after: &'a Project,
    /// 外さないクリップ ([`staying`])。
    stays: BTreeSet<ClipId>,
    /// 場所を書き換えるもの ([`moved`])。`stays` にないものは、置き直す。
    moved: Vec<Moved>,
    /// 後の状態にあるクリップ。
    later: BTreeSet<ClipId>,
    state: Project,
    places: Places,
    changes: Vec<Change>,
}

impl<'a> Walk<'a> {
    fn make(&mut self, change: Change) -> Step {
        change.apply(&mut self.state, &mut self.places, Direction::Forward)?;
        self.changes.push(change);
        Ok(())
    }

    fn make_all(&mut self, changes: impl IntoIterator<Item = Change>) -> Step {
        changes.into_iter().try_for_each(|own| self.make(own))
    }

    /// 前にも後にもいるトラック。
    fn lasting(&self) -> Vec<(&'a Track, &'a Track)> {
        let (before, after) = (self.before, self.after);
        let tracks = before.tracks.iter();
        let pairs = tracks.filter_map(|own| Some((own, after.track_of(own.id)?)));
        pairs.collect()
    }

    /// 前にも後にもあるチェーン。
    fn rigs(&self) -> Vec<Rig<'a>> {
        let (old, new) = (&self.before.master, &self.after.master);
        let master = Rig {
            host: Host::Master,
            before: &old.devices,
            after: &new.devices,
            racks: [&old.racks, &new.racks],
        };
        let tracks = self.lasting().into_iter().map(|(old, new)| Rig {
            host: Host::Track(old.id),
            before: &old.devices,
            after: &new.devices,
            racks: [&old.racks, &new.racks],
        });
        tracks.chain([master]).collect()
    }

    fn track_number(&self, id: TrackId) -> Result<usize, CommandError> {
        number(&self.state.tracks, |own| own.id == id)
    }

    fn track(&self, id: TrackId) -> Result<&Track, CommandError> {
        let found = self.state.track_of(id);
        found.ok_or_else(|| broken("the walk lost its way"))
    }

    fn chain(&self, host: Host<TrackId>) -> Result<(Host<usize>, &[Device]), CommandError> {
        Ok(match host {
            Host::Master => (Host::Master, &self.state.master.devices),
            Host::Track(id) => (
                Host::Track(self.track_number(id)?),
                &self.track(id)?.devices,
            ),
        })
    }

    /// いまの状態の、スロットのクリップすべて: トラックとシーンの番号と、トラックの ID。
    fn slots(&self) -> Vec<(usize, usize, TrackId, Clip)> {
        let tracks = (1..).zip(&self.state.tracks);
        let slots = tracks.flat_map(|(number, track)| {
            let slots = (1..).zip(&track.clips);
            slots.filter_map(move |(scene, clip)| Some((number, scene, track.id, clip.clone()?)))
        });
        slots.collect()
    }

    /// 前の状態のトラック `track` の `clip` を、下りで外すか。消えるトラックと一緒に消えるものは、外さない。
    fn leaves(&self, track: TrackId, clip: ClipId) -> bool {
        let goes_with_its_track =
            self.after.track_of(track).is_none() && !self.later.contains(&clip);
        !self.stays.contains(&clip) && !goes_with_its_track
    }

    // ---- 下り ----

    fn down(&mut self) -> Step {
        self.lift_clips()?;
        self.lift_mappings()?;
        self.lift_lines()?;
        self.unroute()?;
        self.pull_devices()?;
        self.drop_tracks()?;
        self.drop_scenes()?;
        for asset in &self.before.assets {
            if !self.after.assets.iter().any(|own| own.id == asset.id) {
                let asset_number = number(&self.state.assets, |own| own.id == asset.id)?;
                self.make(Change::AssetRemoved {
                    asset: asset_number,
                    value: Box::new(asset.clone()),
                })?;
            }
        }
        Ok(())
    }

    /// 後の状態にないシーンを、残るものからの名指しを外してから、消す。
    fn drop_scenes(&mut self) -> Step {
        let after = &self.after.scenes;
        let lasts = |scene: SceneId| after.iter().any(|own| own.id == scene);
        for scene in &self.before.scenes {
            let kept = scene
                .follow
                .map(|own| own.renamed(|to| lasts(to).then_some(to)));
            if lasts(scene.id) && kept != scene.follow {
                self.make(Change::SceneFollow {
                    scene_id: scene.id,
                    before: scene.follow,
                    after: kept,
                })?;
            }
        }
        // 消えるものどうしの名指しも、先に外す。
        for scene in self.before.scenes.iter().filter(|own| !lasts(own.id)) {
            if scene.follow.is_some() {
                self.make(Change::SceneFollow {
                    scene_id: scene.id,
                    before: scene.follow,
                    after: None,
                })?;
            }
        }
        for scene in self.before.scenes.iter().filter(|own| !lasts(own.id)) {
            let scene_number = number(&self.state.scenes, |own| own.id == scene.id)?;
            self.make(Change::SceneRemoved {
                scene: scene_number,
                value: Scene {
                    follow: None,
                    ..scene.clone()
                },
            })?;
        }
        Ok(())
    }

    fn lift_clips(&mut self) -> Step {
        let slots = self.slots();
        let gone: BTreeSet<ClipId> = slots
            .iter()
            .filter(|(_, _, track, clip)| self.leaves(*track, clip.id))
            .map(|(.., clip)| clip.id)
            .collect();
        for (track, scene, _, clip) in &slots {
            let named = clip.launch.follow;
            let after = ClipLaunchSettings {
                follow: named.map(|own| own.renamed(|id| (!gone.contains(&id)).then_some(id))),
                ..clip.launch
            };
            self.relaunch((*track, *scene), clip.launch, after)?;
        }
        for (track, scene, _, clip) in self.slots() {
            if gone.contains(&clip.id) {
                self.make(Change::Slot {
                    track,
                    scene,
                    before: Some(Box::new(clip)),
                    after: None,
                })?;
            }
        }
        for track in &self.before.tracks {
            let song = track.song.iter();
            let gone = song.filter(|own| self.leaves(track.id, own.clip.id));
            let removed: Vec<Placement> = gone.cloned().collect();
            if !removed.is_empty() {
                self.make(Change::Song {
                    track_id: track.id,
                    removed,
                    added: Vec::new(),
                })?;
            }
        }
        Ok(())
    }

    fn relaunch(
        &mut self,
        (track, scene): (usize, usize),
        before: ClipLaunchSettings,
        after: ClipLaunchSettings,
    ) -> Step {
        if before == after {
            return Ok(());
        }
        self.make(Change::ClipLaunch {
            track,
            scene,
            before,
            after,
        })
    }

    /// 変わるものも外す: 2 つの割り当てが出どころを取り替えるとき、1 つずつ書き換えると、途中で重なる。
    fn lift_mappings(&mut self) -> Step {
        for mapping in &self.before.mappings {
            if !self.after.mappings.contains(mapping) {
                let place = number(&self.state.mappings, |own| own.id == mapping.id)?;
                self.make(Change::MappingRemoved {
                    mapping: place,
                    value: Box::new(mapping.clone()),
                })?;
            }
        }
        Ok(())
    }

    /// 動かないクリップの線の変更。`gone` なら消えるものだけ、でなければ残りだけ。
    fn line_changes(&self, gone: bool) -> Vec<Change> {
        let old: BTreeMap<ClipId, &Clip> = places(self.before)
            .map(|(clip, _)| (clip.id, clip))
            .collect();
        let stays = places(self.after).filter(|(clip, _)| self.stays.contains(&clip.id));
        let pairs = stays.filter_map(|(new, _)| Some((*old.get(&new.id)?, new)));
        let changes = pairs.flat_map(|(old, new)| lines(old, new));
        let is_gone = |own: &Change| matches!(own, Change::Envelope { after: None, .. });
        changes.filter(|own| is_gone(own) == gone).collect()
    }

    fn lift_lines(&mut self) -> Step {
        self.make_all(self.line_changes(true))?;
        let (before, after) = (self.before, self.after);
        for (host, own) in before.song_lines() {
            // 消えるトラックの線は、トラックと一緒に消える。
            let left = after.lines_of(host);
            if left.is_some_and(|lines| line_to(lines, own.target).is_none()) {
                self.make(line_change(host, own.target, Some(own), None))?;
            }
        }
        let tracks = before.tracks.iter().map(|own| Host::Track(own.id));
        for host in tracks.chain([Host::Master]) {
            // 消えるトラックの LFO は、トラックと一緒に消える。
            let (Some(old), Some(new)) = (before.lfos_of(host), after.lfos_of(host)) else {
                continue;
            };
            for lfo in old.iter().rev() {
                let kept = new.iter().any(|own| own.id == lfo.id);
                let mut left = lfo.clone();
                for own in &lfo.targets {
                    if after.stored(host, own.target).is_none() {
                        left.aim(own.target, None);
                    }
                }
                self.retune(host, Some(lfo), kept.then_some(&left))?;
            }
        }
        Ok(())
    }

    /// LFO を `before` から `after` にする。足すときは、末尾に。
    fn retune(&mut self, host: Host<TrackId>, before: Option<&Lfo>, after: Option<&Lfo>) -> Step {
        if before == after {
            return Ok(());
        }
        let missing = || broken("there is no such track");
        let lfos = self.state.lfos_of(host).ok_or_else(missing)?;
        let lfo = match before {
            Some(before) => number(lfos, |own| own.id == before.id)?,
            None => lfos.len() + 1,
        };
        self.make(Change::Lfo {
            track_id: host,
            lfo,
            before: before.cloned().map(Box::new),
            after: after.cloned().map(Box::new),
        })
    }

    /// 残るトラックの、変わる行き先と鍵を外す。残るトラックが、消えるトラックを指さなくなる。
    fn unroute(&mut self) -> Step {
        for (old, new) in self.lasting() {
            for send in &old.sends {
                if new.send_to(send.to).is_none() {
                    self.make(Change::Send {
                        track_id: old.id,
                        to: send.to,
                        before: Some(*send),
                        after: None,
                    })?;
                }
            }
            if old.output != new.output {
                self.reroute(old.id, old.output, None)?;
            }
            // 残るパッドも、ノートか音が変わるものは外して、置き直す: 入れ替わるものどうしが、途中で重ならない。
            for own in &old.pads {
                if !new.pads.iter().any(|new| stays_put(own, new)) {
                    self.make(Change::Pad {
                        track_id: old.id,
                        before: Some(Box::new(own.clone())),
                        after: None,
                    })?;
                }
            }
        }
        for rig in self.rigs() {
            for (old, new) in rig.lasting() {
                let key = old.settings.key();
                if key != new.settings.key() {
                    self.rekey(rig.host, old.id, key, None)?;
                }
                for slot in AssetSlot::ALL {
                    let before = old.settings.asset(slot);
                    if before != new.settings.asset(slot) {
                        self.refile(slot, (rig.host, old.id), before, None)?;
                    }
                }
            }
        }
        Ok(())
    }

    fn reroute(
        &mut self,
        track_id: TrackId,
        before: Option<TrackId>,
        after: Option<TrackId>,
    ) -> Step {
        if before == after {
            return Ok(());
        }
        self.make(Change::Output {
            track_id,
            before,
            after,
        })
    }

    fn rekey(
        &mut self,
        track_id: Host<TrackId>,
        device_id: DeviceId,
        before: Option<TrackId>,
        after: Option<TrackId>,
    ) -> Step {
        if before == after {
            return Ok(());
        }
        self.make(Change::Key {
            track_id,
            device_id,
            before,
            after,
        })
    }

    fn refile(
        &mut self,
        slot: AssetSlot,
        device: (Host<TrackId>, DeviceId),
        before: Option<AssetId>,
        after: Option<AssetId>,
    ) -> Step {
        if before == after {
            return Ok(());
        }
        self.make(slot.change(device, before, after))
    }

    fn pull_devices(&mut self) -> Step {
        for rig in self.rigs() {
            for own in rig.before {
                if !rig.after.iter().any(|new| new.id == own.id) {
                    let (track, chain) = self.chain(rig.host)?;
                    let device = number(chain, |device| device.id == own.id)?;
                    self.make(Change::DeviceRemoved {
                        track,
                        device,
                        value: Box::new(*own),
                    })?;
                }
            }
        }
        Ok(())
    }

    /// 後の状態にないトラックを、ほかのどれも指していないものから消す。行き先に輪はないので、いつも 1 つはある。
    fn drop_tracks(&mut self) -> Step {
        loop {
            let (tracks, after) = (&self.state.tracks, self.after);
            let mut gone = tracks
                .iter()
                .filter(|own| after.track_of(own.id).is_none())
                .peekable();
            if gone.peek().is_none() {
                return Ok(());
            }
            let used: BTreeSet<TrackId> = tracks.iter().flat_map(relies_on).collect();
            let free = gone.find(|own| !used.contains(&own.id)).map(|own| own.id);
            let free = free.ok_or_else(|| broken("the tracks lead in a circle"))?;
            let change = Change::TrackRemoved {
                track: self.track_number(free)?,
                value: Box::new(self.track(free)?.clone()),
            };
            self.make(change)?;
        }
    }

    // ---- 上り ----

    fn up(&mut self) -> Step {
        self.set_the_project()?;
        self.order_tracks()?;
        self.bring_tracks()?;
        for rig in self.rigs() {
            self.order_chain(&rig)?;
            self.set_devices(&rig)?;
        }
        let (old, new) = (&self.before.master, &self.after.master);
        self.draw(Host::Master, &old.lines, &new.lines)?;
        self.sway(Host::Master, &new.lfos)?;
        for (old, new) in self.lasting() {
            self.set_track(old, new)?;
        }
        self.place_clips()?;
        for (number, mapping) in (1..).zip(&self.after.mappings) {
            if !self.state.mappings.contains(mapping) {
                self.make(Change::MappingAdded {
                    mapping: number,
                    value: Box::new(mapping.clone()),
                })?;
            }
        }
        Ok(())
    }

    /// トラックの外のもの。
    fn set_the_project(&mut self) -> Step {
        // `..` を書かない: 項目を足すと、ここで違いの作り方を決めることになる。
        let Project {
            tempo,
            tempos,
            signatures,
            transport,
            launch,
            master,
            tracks: _,
            scenes,
            assets,
            mappings: _,
        } = self.after;
        let Master {
            volume_db,
            devices: _,
            racks: _,
            // 先のデバイスが戻ってから ([`Self::up`])。
            lines: _,
            lfos: _,
        } = master;
        let old = self.before;
        if !old.tempo.same_bits(tempo) {
            self.make(Change::Tempo {
                before: old.tempo,
                after: *tempo,
            })?;
        }
        if old.tempos != *tempos {
            self.make(Change::Tempos {
                before: old.tempos.clone(),
                after: tempos.clone(),
            })?;
        }
        if old.signatures != *signatures {
            self.make(Change::Signatures {
                before: old.signatures.clone(),
                after: signatures.clone(),
            })?;
        }
        if old.transport != *transport {
            self.make(Change::Transport {
                before: old.transport,
                after: *transport,
            })?;
        }
        if old.launch != *launch {
            self.make(Change::Launch {
                before: old.launch,
                after: *launch,
            })?;
        }
        if !old.master.volume_db.same_bits(volume_db) {
            self.make(Change::MasterVolume {
                before: old.master.volume_db,
                after: *volume_db,
            })?;
        }
        for (number, asset) in (1..).zip(assets) {
            match old.assets.iter().find(|own| own.id == asset.id) {
                Some(own) if own == asset => {}
                Some(own) => self.make(Change::AssetReplaced {
                    asset_id: asset.id,
                    before: Box::new(own.source.clone()),
                    after: Box::new(asset.source.clone()),
                })?,
                None => self.make(Change::AssetAdded {
                    asset: number,
                    value: Box::new(asset.clone()),
                })?,
            }
        }
        self.order_scenes(scenes)
    }

    /// シーンを、前から順に、後の状態の並びと名前にする。残ったクリップは、行と一緒に動く。
    fn order_scenes(&mut self, scenes: &[Scene]) -> Step {
        for (at, scene) in (1..).zip(scenes) {
            match number(&self.state.scenes, |own| own.id == scene.id) {
                Ok(from) if from == at => {}
                Ok(from) => self.make(Change::SceneMoved { from, to: at })?,
                Err(_) => self.make(Change::SceneAdded {
                    scene: at,
                    // 名指しする先は、まだいないかもしれない。
                    value: Scene {
                        follow: None,
                        ..scene.clone()
                    },
                })?,
            }
            let mut old = self.before.scenes.iter();
            let old = old.find(|own| own.id == scene.id);
            if let Some(own) = old.filter(|own| own.name != scene.name) {
                self.make(Change::SceneName {
                    scene_id: scene.id,
                    before: own.name.clone(),
                    after: scene.name.clone(),
                })?;
            }
        }
        for scene in scenes {
            let mut now = self.state.scenes.iter();
            let now = now.find(|own| own.id == scene.id);
            let before = now.and_then(|own| own.follow);
            if before != scene.follow {
                self.make(Change::SceneFollow {
                    scene_id: scene.id,
                    before,
                    after: scene.follow,
                })?;
            }
        }
        Ok(())
    }

    /// 前からあるトラックを、前から順に、後の状態の並びにする。
    fn order_tracks(&mut self) -> Step {
        let after = self.after.tracks.iter().map(|own| own.id);
        let lasting = after.filter(|id| self.state.track_of(*id).is_some());
        let lasting: Vec<TrackId> = lasting.collect();
        for (to, id) in (1..).zip(lasting) {
            let from = self.track_number(id)?;
            if from != to {
                self.make(Change::TrackMoved { from, to })?;
            }
        }
        Ok(())
    }

    /// 前の状態にないトラックを、指す先がそろったものから入れる。中のクリップも一緒に。
    fn bring_tracks(&mut self) -> Step {
        loop {
            let tracks = &self.after.tracks;
            let here = |id: TrackId| self.state.track_of(id).is_some();
            let mut new = tracks.iter().filter(|own| !here(own.id)).peekable();
            if new.peek().is_none() {
                return Ok(());
            }
            let ready = new.find(|own| relies_on(own).all(here));
            let ready = ready.ok_or_else(|| broken("the tracks lead in a circle"))?;
            let ahead = tracks.iter().take_while(|own| own.id != ready.id);
            let change = Change::TrackAdded {
                track: ahead.filter(|own| here(own.id)).count() + 1,
                value: Box::new(ready.clone()),
            };
            self.make(change)?;
        }
    }

    /// 前から順に、後の状態の並びにする。
    fn order_chain(&mut self, rig: &Rig<'_>) -> Step {
        for (at, own) in (1..).zip(rig.after) {
            let (track, chain) = self.chain(rig.host)?;
            match number(chain, |device| device.id == own.id) {
                Ok(from) if from == at => {}
                Ok(from) => self.make(Change::DeviceMoved {
                    track,
                    from,
                    to: at,
                })?,
                Err(_) => self.make(Change::DeviceAdded {
                    track,
                    device: at,
                    value: Box::new(*own),
                })?,
            }
        }
        Ok(())
    }

    fn set_devices(&mut self, rig: &Rig<'_>) -> Step {
        let track_id = rig.host;
        for (old, new) in rig.lasting() {
            let device_id = old.id;
            if old.bypassed != new.bypassed {
                self.make(Change::DeviceBypass {
                    track_id,
                    device_id,
                    before: old.bypassed,
                    after: new.bypassed,
                })?;
            }
            self.make_all(params(track_id, device_id, &old.settings, &new.settings))?;
            let key = new.settings.key();
            if key != old.settings.key() {
                self.rekey(track_id, device_id, None, key)?;
            }
            for slot in AssetSlot::ALL {
                let after = new.settings.asset(slot);
                if after != old.settings.asset(slot) {
                    self.refile(slot, (track_id, device_id), None, after)?;
                }
            }
        }
        let [before, after] = rig.racks;
        if let Some(turned) = macros::only_turned(before, after) {
            // マクロの位置だけなら、表を丸ごと覚えない。
            for (macro_id, before, after) in turned {
                self.make(Change::MacroValue {
                    track_id,
                    macro_id,
                    before,
                    after,
                })?;
            }
        } else {
            self.make(Change::Racks {
                track_id,
                before: before.clone(),
                after: after.clone(),
            })?;
        }
        Ok(())
    }

    /// トラックの、チェーンとクリップのほか。
    fn set_track(&mut self, old: &Track, new: &Track) -> Step {
        // `..` を書かない: 項目を足すと、ここで違いの作り方を決めることになる。
        let Track {
            id,
            name,
            role: _,
            output,
            sends,
            devices: _,
            racks: _,
            pads,
            strip,
            clips: _,
            lfos,
            song: _,
            lines,
        } = new;
        let track_id = *id;
        if old.name != *name {
            self.make(Change::TrackName {
                track: self.track_number(track_id)?,
                before: old.name.clone(),
                after: name.clone(),
            })?;
        }
        if old.output != *output {
            self.reroute(track_id, None, *output)?;
        }
        for send in sends {
            let before = old.send_to(send.to).copied();
            if before.as_ref() != Some(send) {
                self.make(Change::Send {
                    track_id,
                    to: send.to,
                    before,
                    after: Some(*send),
                })?;
            }
        }
        self.set_pads(track_id, pads)?;
        self.set_strip(track_id, old.strip, *strip)?;
        self.sway(Host::Track(track_id), lfos)?;
        self.draw(Host::Track(track_id), &old.lines, lines)
    }

    /// `host` の LFO を `lfos` にする。消えるものは、もう消えている ([`Self::lift_lines`])。
    fn sway(&mut self, host: Host<TrackId>, lfos: &[Lfo]) -> Step {
        for lfo in lfos {
            let mut before = self.state.lfos_of(host).unwrap_or_default().iter();
            let before = before.find(|own| own.id == lfo.id).cloned();
            self.retune(host, before.as_ref(), Some(lfo))?;
        }
        Ok(())
    }

    /// `host` の曲の線を、`old` から `new` にする。消えるものは、もう消えている ([`Self::lift_lines`])。
    fn draw(&mut self, host: Host<TrackId>, old: &[Envelope], new: &[Envelope]) -> Step {
        for own in new {
            let before = line_to(old, own.target);
            if before != Some(own) {
                self.make(line_change(host, own.target, before, Some(own)))?;
            }
        }
        Ok(())
    }

    /// 下りで外したものを置き、残したものの名前と値を直す。
    fn set_pads(&mut self, track_id: TrackId, pads: &[Pad]) -> Step {
        for new in pads {
            let mut now = self.track(track_id)?.pads.iter();
            let now = now.find(|own| own.id == new.id).cloned();
            let Some(mut now) = now else {
                self.make(Change::Pad {
                    track_id,
                    before: None,
                    after: Some(Box::new(new.clone())),
                })?;
                continue;
            };
            if now.name != new.name || now.chain != new.chain {
                let before = Some(Box::new(now.clone()));
                now.name.clone_from(&new.name);
                now.chain = new.chain;
                self.make(Change::Pad {
                    track_id,
                    before,
                    after: Some(Box::new(now.clone())),
                })?;
            }
            for (param, before, after) in now.turned(new) {
                self.make(Change::PadParam {
                    track_id,
                    pad_id: new.id,
                    param,
                    before,
                    after,
                })?;
            }
        }
        Ok(())
    }

    fn set_strip(&mut self, track_id: TrackId, old: Strip, new: Strip) -> Step {
        let Strip {
            volume_db,
            pan,
            muted,
            soloed,
            armed,
            monitor,
            off,
        } = new;
        let values = [
            (MixParam::VolumeDb, old.volume_db, volume_db),
            (MixParam::Pan, old.pan, pan),
        ];
        for (param, before, after) in values {
            if !before.same_bits(&after) {
                self.make(Change::StripValue {
                    track_id,
                    param,
                    before,
                    after,
                })?;
            }
        }
        let switches = [
            (Switch::Muted, old.muted, muted),
            (Switch::Soloed, old.soloed, soloed),
            (Switch::Armed, old.armed, armed),
            (Switch::Off, old.off, off),
        ];
        for (switch, before, after) in switches {
            if before != after {
                self.make(Change::StripSwitch {
                    track_id,
                    switch,
                    before,
                    after,
                })?;
            }
        }
        if old.monitor != monitor {
            self.make(Change::StripMonitor {
                track_id,
                before: old.monitor,
                after: monitor,
            })?;
        }
        Ok(())
    }

    /// 置くものを置く前に、いっぺんに: 残るものは、前にも後にも重ならない。
    fn move_clips(&mut self) -> Step {
        let mut moved = std::mem::take(&mut self.moved);
        moved.retain(|own| self.stays.contains(&own.clip_id));
        if moved.is_empty() {
            return Ok(());
        }
        self.make(Change::SongMoved { moved })
    }

    fn place_clips(&mut self) -> Step {
        self.move_clips()?;
        let songs: BTreeMap<ClipId, (TrackId, &Placement)> = song(self.before).collect();
        for (track, new) in (1..).zip(&self.after.tracks) {
            let Some(old) = self.before.track_of(new.id) else {
                continue;
            };
            for (scene, clip) in (1..).zip(&new.clips) {
                let Some(clip) = clip else { continue };
                if self.stays.contains(&clip.id) {
                    let was = old.clips.iter().flatten().find(|own| own.id == clip.id);
                    self.edit(was, clip, (track, ClipAt::Scene(scene)))?;
                    continue;
                }
                // 名指しは、名指すクリップがそろってから。
                let launch = ClipLaunchSettings {
                    follow: clip.launch.follow.map(|own| own.renamed(|_| None)),
                    ..clip.launch
                };
                self.make(Change::Slot {
                    track,
                    scene,
                    before: None,
                    after: Some(Box::new(Clip {
                        launch,
                        ..clip.clone()
                    })),
                })?;
            }
            let song = new.song.iter();
            let added = song.filter(|own| !self.stays.contains(&own.clip.id));
            let added: Vec<Placement> = added.cloned().collect();
            if !added.is_empty() {
                self.make(Change::Song {
                    track_id: new.id,
                    removed: Vec::new(),
                    added,
                })?;
            }
            for own in &new.song {
                if self.stays.contains(&own.clip.id) {
                    let was = songs.get(&own.clip.id).map(|(_, own)| &own.clip);
                    self.edit(was, &own.clip, (track, ClipAt::Clip(own.clip.id)))?;
                }
            }
        }
        for (track, scene, _, clip) in self.slots() {
            let new = self.after.tracks.get(track - 1);
            let new = new.and_then(|own| own.clips.get(scene - 1)?.as_ref());
            let new = new.ok_or_else(|| broken("the walk lost its way"))?;
            self.relaunch((track, scene), clip.launch, new.launch)?;
        }
        self.make_all(self.line_changes(false))
    }

    fn edit(&mut self, old: Option<&Clip>, new: &Clip, at: (usize, ClipAt)) -> Step {
        let edits = old.and_then(|old| {
            if old == new {
                Some(Vec::new())
            } else {
                edits(old, new, at)
            }
        });
        self.make_all(edits.ok_or_else(|| broken("the walk lost its way"))?)
    }
}

impl<'a> Rig<'a> {
    /// 前にも後にもあるデバイス。
    fn lasting(&self) -> impl Iterator<Item = (&'a Device, &'a Device)> {
        let after = self.after;
        let devices = self.before.iter();
        devices.filter_map(move |own| Some((own, after.iter().find(|new| new.id == own.id)?)))
    }
}

/// `old` から `new` への、パラメータの書き換え。
fn params(
    track_id: Host<TrackId>,
    device_id: DeviceId,
    old: &DeviceSettings,
    new: &DeviceSettings,
) -> Vec<Change> {
    let params = new.kind().params().iter();
    let changed = params.filter_map(|param| {
        let (before, after) = (old.get(*param)?, new.get(*param)?);
        (!before.same_bits(&after)).then_some(Change::Param {
            track_id,
            device_id,
            param: *param,
            before,
            after,
        })
    });
    changed.collect()
}

#[cfg(test)]
pub(crate) mod tests;
