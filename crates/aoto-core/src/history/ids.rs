//! 履歴の中の ID の検査: 消えたものと現れたものを端から端まで追い、使い回しと取り違えを断る。

use std::collections::BTreeMap;

use crate::change::Change;
use crate::devices::{Device, DeviceKind};
use crate::ids::{ClipId, Host, NoteId, Raw};
use crate::lfo::Lfo;
use crate::pads::Pad;
use crate::project::{Clip, Project, Track};
use crate::racks::Rack;
use crate::routing::TrackRole;
use crate::song::ClipAt;

#[cfg(doc)]
use crate::history::History;

/// ID を持つものの種類。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Asset,
    Mapping,
    Scene,
    /// トラックは、その役割まで (役割は、作ったあとは変わらない)。
    Track(TrackRole),
    /// デバイスは、その種類まで。同じ ID のデバイスが別の種類になることは、ない
    /// (エンジンは、デバイスの状態を ID に結びつけて持つ)。
    Device(DeviceKind),
    Clip,
    /// 曲の上のクリップ。スロットのものとは、行き来しない (置くときは、新しい ID の写しになる)。
    Placed,
    Note,
    Lfo,
    Rack,
    RackChain,
    Macro,
    Pad,
}

impl std::fmt::Display for Kind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Asset => f.write_str("asset"),
            Self::Mapping => f.write_str("MIDI mapping"),
            Self::Scene => f.write_str("scene"),
            Self::Track(role) => write!(f, "{role}"),
            Self::Device(kind) => write!(f, "{kind} device"),
            Self::Clip => f.write_str("clip"),
            Self::Placed => f.write_str("clip in the song"),
            Self::Note => f.write_str("note"),
            Self::Lfo => f.write_str("LFO"),
            Self::Rack => f.write_str("rack"),
            Self::RackChain => f.write_str("rack chain"),
            Self::Macro => f.write_str("macro"),
            Self::Pad => f.write_str("pad"),
        }
    }
}

/// ID 1 つが指すもの: 種類と、それが入っているもの (クリップならトラック、ノートならクリップ) の ID。
type Named = (Kind, Option<u64>);

impl Kind {
    /// 同じ段の中で消えて現れるときに、入っているものが変わってよいか。別のトラックへ移せるのは、クリップだけ
    /// (中のノートは、クリップごと移るので、入っているクリップは変わらない)。
    const fn can_change_parent(self) -> bool {
        matches!(self, Self::Clip | Self::Placed)
    }
}

/// 履歴を古い順にたどりながら、ID の指すものを追う ([`History::validate`])。
pub(super) struct Ids {
    next_id: u64,
    /// これまでに現れた ID すべて。
    known: BTreeMap<u64, Named>,
    /// いまの状態にある ID。
    alive: BTreeMap<u64, Named>,
    /// いまの段の中で消えた ID。同じ段の中でなら、同じものとして戻ってよい (スロットの入れ替え、クリップの移動)。
    removed_here: BTreeMap<u64, Named>,
}

fn clip_ids(clip: &Clip, kind: Kind, track: u64, out: &mut Vec<(u64, Named)>) {
    out.push((clip.id.raw(), (kind, Some(track))));
    let notes = clip.notes().iter();
    out.extend(notes.map(|note| (note.id.raw(), (Kind::Note, Some(clip.id.raw())))));
}

fn device_named(device: &Device, track: Option<u64>) -> Named {
    (Kind::Device(device.kind()), track)
}

fn rack_ids(racks: &[Rack], track: Option<u64>, out: &mut Vec<(u64, Named)>) {
    for rack in racks {
        out.push((rack.id.raw(), (Kind::Rack, track)));
        let chains = rack.chains.iter();
        let named = (Kind::RackChain, Some(rack.id.raw()));
        out.extend(chains.map(|own| (own.id.raw(), named)));
        let named = (Kind::Macro, Some(rack.id.raw()));
        out.extend(rack.macros.iter().map(|own| (own.id.raw(), named)));
    }
}

fn lfo_ids(lfos: &[Lfo], track: Option<u64>, out: &mut Vec<(u64, Named)>) {
    out.extend(lfos.iter().map(|own| (own.id.raw(), (Kind::Lfo, track))));
}

fn track_ids(track: &Track, out: &mut Vec<(u64, Named)>) {
    out.push((track.id.raw(), (Kind::Track(track.role), None)));
    let devices = track.devices.iter();
    out.extend(devices.map(|device| (device.id.raw(), device_named(device, Some(track.id.raw())))));
    rack_ids(&track.racks, Some(track.id.raw()), out);
    let pads = track.pads.iter();
    out.extend(pads.map(|pad| (pad.id.raw(), (Kind::Pad, Some(track.id.raw())))));
    lfo_ids(&track.lfos, Some(track.id.raw()), out);
    for clip in track.clips.iter().flatten() {
        clip_ids(clip, Kind::Clip, track.id.raw(), out);
    }
    for own in &track.song {
        clip_ids(&own.clip, Kind::Placed, track.id.raw(), out);
    }
}

impl Ids {
    pub(super) fn of(project: &Project, next_id: u64) -> Result<Self, String> {
        let mut all = Vec::new();
        all.extend(
            project
                .scenes
                .iter()
                .map(|scene| (scene.id.raw(), (Kind::Scene, None))),
        );
        let assets = project.assets.iter();
        all.extend(assets.map(|asset| (asset.id.raw(), (Kind::Asset, None))));
        let mappings = project.mappings.iter();
        all.extend(mappings.map(|mapping| (mapping.id.raw(), (Kind::Mapping, None))));
        for track in &project.tracks {
            track_ids(track, &mut all);
        }
        let master = project.master.devices.iter();
        all.extend(master.map(|device| (device.id.raw(), device_named(device, None))));
        rack_ids(&project.master.racks, None, &mut all);
        lfo_ids(&project.master.lfos, None, &mut all);
        let mut ids = Self {
            next_id,
            known: BTreeMap::new(),
            alive: BTreeMap::new(),
            removed_here: BTreeMap::new(),
        };
        ids.add(&all)?;
        Ok(ids)
    }

    pub(super) fn begin_entry(&mut self) {
        self.removed_here.clear();
    }

    fn add(&mut self, added: &[(u64, Named)]) -> Result<(), String> {
        for &(id, named) in added {
            if id >= self.next_id {
                return Err(format!(
                    "it uses id {id}, but the next id to hand out is {}: ids at or above it are not in use yet",
                    self.next_id
                ));
            }
            if self.alive.contains_key(&id) {
                return Err(format!(
                    "id {id} is used more than once, but every track, device, rack, pad, scene, clip, note and asset needs its own id"
                ));
            }
            if let Some(&(was_kind, was_parent)) = self.known.get(&id) {
                let (kind, parent) = named;
                if !self.removed_here.contains_key(&id) {
                    return Err(format!(
                        "id {id} was removed earlier in the history, but it is back here: an id is never used again"
                    ));
                }
                if was_kind != kind {
                    return Err(format!(
                        "id {id} was a {was_kind} earlier in the history, but here it is a {kind}"
                    ));
                }
                if was_parent != parent && !kind.can_change_parent() {
                    let name = |parent: Option<u64>| {
                        parent.map_or_else(|| "nothing".to_owned(), |p| format!("id {p}"))
                    };
                    return Err(format!(
                        "id {id} belonged to {} earlier in the history, but here it belongs to {}",
                        name(was_parent),
                        name(parent)
                    ));
                }
            }
            self.known.insert(id, named);
            self.alive.insert(id, named);
        }
        Ok(())
    }

    /// 株が、曲の上のクリップに配ったことのある ID か。もう消えていてもよい。一度も現れなかったもの (履歴から落ちた配置のもの) は、番号の範囲だけを
    /// 見る。履歴をたどり終えてから呼ぶ。
    pub(super) fn check_stem(&self, stem: ClipId) -> Result<(), String> {
        self.check_origin("placement", stem.raw(), Kind::Placed)
    }

    /// ノートの株が、ノートに配ったことのある ID か。見方は [`Self::check_stem`] と同じ。
    pub(super) fn check_note_stem(&self, stem: NoteId) -> Result<(), String> {
        self.check_origin("note", stem.raw(), Kind::Note)
    }

    fn check_origin(&self, what: &str, stem: u64, own: Kind) -> Result<(), String> {
        if !(1..self.next_id).contains(&stem) {
            return Err(format!(
                "a {what} was split from {stem}, which is not in use yet"
            ));
        }
        match self.known.get(&stem) {
            Some((kind, _)) if *kind != own => Err(format!(
                "a {what} was split from {stem}, but that is a {kind}"
            )),
            _ => Ok(()),
        }
    }

    fn remove(&mut self, removed: &[(u64, Named)]) {
        for (id, _) in removed {
            if let Some(named) = self.alive.remove(id) {
                self.removed_here.insert(*id, named);
            }
        }
    }

    /// 前向きに適用し終えた `change` で、消えた ID と現れた ID を追う。`project` は適用したあとの状態。
    pub(super) fn follow(&mut self, change: &Change, project: &Project) -> Result<(), String> {
        let track_id = |track: usize| {
            let found = track.checked_sub(1).and_then(|i| project.tracks.get(i));
            found.map(|track| track.id.raw())
        };
        let host_id = |host: Host<usize>| host.track().and_then(track_id);
        let clip_id = |track: usize, at: ClipAt| {
            let track = track.checked_sub(1).and_then(|i| project.tracks.get(i))?;
            match at {
                ClipAt::Scene(scene) => {
                    let slot = scene.checked_sub(1).and_then(|i| track.clips.get(i))?;
                    slot.as_ref().map(|clip| clip.id.raw())
                }
                ClipAt::Clip(clip) => Some(clip.raw()),
            }
        };
        let (mut removed, mut added) = (Vec::new(), Vec::new());
        match change {
            Change::Tempo { .. }
            | Change::Tempos { .. }
            | Change::Signatures { .. }
            | Change::Transport { .. }
            | Change::Launch { .. }
            | Change::ClipLaunch { .. }
            | Change::TrackName { .. }
            | Change::TrackMoved { .. }
            | Change::SceneName { .. }
            | Change::SceneFollow { .. }
            | Change::SceneMoved { .. }
            // 曲のクリップは、入っているトラックが変わってよい ([`Kind::can_change_parent`])。
            | Change::SongMoved { .. }
            | Change::DeviceMoved { .. }
            | Change::DeviceBypass { .. }
            | Change::Param { .. }
            | Change::Sample { .. }
            | Change::Table { .. }
            | Change::PadParam { .. }
            | Change::Key { .. }
            | Change::MacroValue { .. }
            | Change::StripValue { .. }
            | Change::StripSwitch { .. }
            | Change::StripMonitor { .. }
            | Change::Output { .. }
            | Change::Send { .. }
            | Change::MasterVolume { .. }
            | Change::ClipLength { .. }
            | Change::ClipAudio { .. }
            | Change::Envelope { .. }
            | Change::SongLine { .. }
            | Change::Note { .. }
            | Change::MappingChanged { .. }
            | Change::AssetReplaced { .. } => {}
            Change::Lfo {
                track_id,
                before,
                after,
                ..
            } => {
                let host = track_id.track().map(Raw::raw);
                let named = |own: &Lfo| (own.id.raw(), (Kind::Lfo, host));
                match (before, after) {
                    (Some(own), None) => removed.push(named(own)),
                    (None, Some(own)) => added.push(named(own)),
                    (Some(_), Some(_)) | (None, None) => {}
                }
            }
            Change::Pad {
                track_id,
                before,
                after,
            } => {
                let named = |own: &Pad| (own.id.raw(), (Kind::Pad, Some(track_id.raw())));
                removed.extend(before.as_deref().map(named));
                added.extend(after.as_deref().map(named));
            }
            // 前の表のものがすべて消え、後の表のものがすべて現れる: 残ったものも、別のラックへ移っていないかを見る。
            Change::Racks {
                track_id,
                before,
                after,
            } => {
                let host = track_id.track().map(Raw::raw);
                rack_ids(before, host, &mut removed);
                rack_ids(after, host, &mut added);
            }
            Change::MappingAdded { value, .. } => {
                added.push((value.id.raw(), (Kind::Mapping, None)));
            }
            Change::MappingRemoved { value, .. } => {
                removed.push((value.id.raw(), (Kind::Mapping, None)));
            }
            Change::AssetAdded { value, .. } => added.push((value.id.raw(), (Kind::Asset, None))),
            Change::AssetRemoved { value, .. } => {
                removed.push((value.id.raw(), (Kind::Asset, None)));
            }
            Change::DeviceAdded { track, value, .. } => {
                // 挿すデバイスは、いつも新しい ID を持つ (`device-insert`)。同じ段で抜いた ID でも、挿し直せない。
                // 戻ってよいのは、トラックごと戻るとき (`TrackAdded`) だけで、そのときも種類は同じ。
                let id = value.id.raw();
                if self.removed_here.contains_key(&id) {
                    return Err(format!(
                        "device id {id} was removed in this step and is inserted again: \
                         an inserted device always gets an id that was never used"
                    ));
                }
                added.push((id, device_named(value, host_id(*track))));
            }
            Change::DeviceRemoved { track, value, .. } => {
                removed.push((value.id.raw(), device_named(value, host_id(*track))));
            }
            Change::TrackAdded { value, .. } => track_ids(value, &mut added),
            Change::TrackRemoved { value, .. } => track_ids(value, &mut removed),
            Change::SceneAdded { value, .. } => added.push((value.id.raw(), (Kind::Scene, None))),
            Change::SceneRemoved { value, .. } => {
                removed.push((value.id.raw(), (Kind::Scene, None)));
            }
            Change::Slot {
                track,
                before,
                after,
                ..
            } => {
                if let Some(track) = track_id(*track) {
                    if let Some(clip) = before {
                        clip_ids(clip, Kind::Clip, track, &mut removed);
                    }
                    if let Some(clip) = after {
                        clip_ids(clip, Kind::Clip, track, &mut added);
                    }
                }
            }
            Change::Song {
                track_id,
                removed: gone,
                added: new,
            } => {
                let track = track_id.raw();
                for own in gone {
                    clip_ids(&own.clip, Kind::Placed, track, &mut removed);
                }
                for own in new {
                    clip_ids(&own.clip, Kind::Placed, track, &mut added);
                }
            }
            Change::NoteAdded {
                track, at, value, ..
            } => added.push((value.id.raw(), (Kind::Note, clip_id(*track, *at)))),
            Change::NoteRemoved {
                track, at, value, ..
            } => removed.push((value.id.raw(), (Kind::Note, clip_id(*track, *at)))),
        }
        self.remove(&removed);
        self.add(&added)
    }
}
