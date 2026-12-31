//! 番号か ID で指したものを、プロジェクトの中から探す。

use crate::assets::{check_asset_count, Asset};
use crate::change::Change;
use crate::command::CommandError;
use crate::devices::Device;
use crate::ids::{
    AssetId, AssetRef, ClipId, ClipRef, DeviceId, DeviceRef, Host, HostRef, LfoId, MacroId,
    MacroRef, MappingId, NoteId, RackChainId, RackChainRef, RackId, RackRef, Ref, SceneId,
    SceneRef, TrackId, TrackRef,
};
use crate::lfo::Lfo;
use crate::macros;
use crate::macros::Macro;
use crate::mapping::Mapping;
use crate::project::{Clip, ClipContent, Note, Project, Scene, Track};
use crate::racks;
use crate::racks::{Rack, RackChain, Room};
use crate::routing::TrackRole;
use crate::song::ClipAt;
use crate::time::{Beats, TimeSignature};
use crate::transport::{check_span, SongPosition};

impl Project {
    // ここから clip_position までが、selector (番号か ID) を「いまの状態での位置」にする唯一の場所。
    pub(crate) fn track_index(&self, track: TrackRef) -> Result<usize, CommandError> {
        position_of(&self.tracks, track).ok_or(CommandError::NoSuchTrack(track))
    }

    pub(crate) fn scene_index(&self, scene: SceneRef) -> Result<usize, CommandError> {
        position_of(&self.scenes, scene).ok_or(CommandError::NoSuchScene(scene))
    }

    /// アセットと、その位置 (0 始まり)。
    pub(crate) fn asset_position(&self, asset: AssetRef) -> Result<(usize, &Asset), CommandError> {
        position_of(&self.assets, asset)
            .and_then(|index| Some((index, self.assets.get(index)?)))
            .ok_or(CommandError::NoSuchAsset(asset))
    }

    /// `asset` が指すアセット。
    ///
    /// # Errors
    ///
    /// そのアセットがないとき。
    pub fn asset(&self, asset: AssetRef) -> Result<&Asset, CommandError> {
        self.asset_position(asset).map(|(_, asset)| asset)
    }

    /// アセットをもう 1 つ足せるか。ファイルを写す前に確かめるためのもの。
    ///
    /// # Errors
    ///
    /// 上限 ([`crate::MAX_ASSETS`]) まであるとき。
    pub fn check_room_for_asset(&self) -> Result<(), CommandError> {
        check_asset_count(self.assets.len() + 1)
    }

    /// サンプラーの音を選べるトラック ([`Command::TrackSetSample`])。
    ///
    /// # Errors
    ///
    /// ないとき、音源を持たないとき。
    pub fn sampler_track(&self, track: TrackRef) -> Result<TrackId, CommandError> {
        self.instrument_of(track).map(|(id, _)| id)
    }

    /// シーンの ID。
    ///
    /// # Errors
    ///
    /// シーンがないとき。
    pub fn scene_id(&self, scene: SceneRef) -> Result<SceneId, CommandError> {
        let found = self.scenes.get(self.scene_index(scene)?);
        found
            .map(|own| own.id)
            .ok_or(CommandError::NoSuchScene(scene))
    }

    /// オーディオトラックを 1 つ足して ([`Command::AudioTrackAdd`])、そのクリップを置けるシーン。
    ///
    /// # Errors
    ///
    /// シーンがないとき、もうトラックを足せないとき。
    pub fn scene_for_new_audio_track(&self, scene: SceneRef) -> Result<SceneId, CommandError> {
        let found = self.scene_id(scene)?;
        self.check_room(TrackRole::Audio)?;
        Ok(found)
    }

    /// 楽器のトラックを足して、そこにクリップを置けるシーンの ID。
    ///
    /// # Errors
    ///
    /// シーンがないとき、トラックをもう足せないとき。
    pub fn scene_for_new_instrument_track(&self, scene: SceneRef) -> Result<SceneId, CommandError> {
        let found = self.scene_id(scene)?;
        self.check_room(TrackRole::Track)?;
        Ok(found)
    }

    /// 名指されたトラック。
    ///
    /// # Errors
    ///
    /// そのトラックがないとき。
    pub fn track(&self, track: TrackRef) -> Result<&Track, CommandError> {
        let index = self.track_index(track)?;
        self.tracks
            .get(index)
            .ok_or(CommandError::NoSuchTrack(track))
    }

    /// クリップを持つトラック。リターンとグループは断る。
    pub(crate) fn clip_track(&self, track: TrackRef) -> Result<&Track, CommandError> {
        let found = self.track(track)?;
        if found.role.has_clips() {
            return Ok(found);
        }
        Err(CommandError::NoClips {
            track,
            role: found.role,
        })
    }

    /// 音源のあるトラック。オーディオトラックは断る。
    pub(crate) fn instrument_track(&self, track: TrackRef) -> Result<&Track, CommandError> {
        let found = self.clip_track(track)?;
        if found.role.has_instrument() {
            return Ok(found);
        }
        Err(CommandError::NoInstrument { track })
    }

    /// `track` の音源のデバイスと、トラックの ID。
    pub(crate) fn instrument_of(
        &self,
        track: TrackRef,
    ) -> Result<(TrackId, &Device), CommandError> {
        let found = self.instrument_track(track)?;
        let device = found.source().ok_or(CommandError::NoSuchDevice {
            track: track.into(),
            device: Ref::Position(1),
        })?;
        Ok((found.id, device))
    }

    /// クリップと、そのトラック。クリップの ID でなら、曲の上のものも指せる。
    ///
    /// # Errors
    ///
    /// トラックがない、そこにクリップがないとき。
    pub fn clip(&self, track: TrackRef, scene: ClipRef) -> Result<(&Track, &Clip), CommandError> {
        if let Some((track_index, id)) = self.in_the_song(track, scene)? {
            let own = self.tracks.get(track_index);
            let found = own.and_then(|own| Some((own, &own.placement(id)?.clip)));
            return found.ok_or(CommandError::NoSuchClip { track, clip: scene });
        }
        self.slot_clip(track, scene)
    }

    /// `clip` が、曲の上のクリップを指しているなら、トラックの位置 (0 始まり) とクリップの ID。
    fn in_the_song(
        &self,
        track: TrackRef,
        clip: ClipRef,
    ) -> Result<Option<(usize, ClipId)>, CommandError> {
        let index = self.track_index(track)?;
        let own = self.tracks.get(index);
        Ok(match clip {
            ClipRef::Clip { clip: id } if own.is_some_and(|own| own.placement(id).is_some()) => {
                Some((index, id))
            }
            ClipRef::Clip { .. } | ClipRef::Scene(_) => None,
        })
    }

    /// スロットのクリップと、そのトラック。起動するものは、これで探す: 曲の上のクリップは起動しない。
    pub(crate) fn slot_clip(
        &self,
        track: TrackRef,
        scene: ClipRef,
    ) -> Result<(&Track, &Clip), CommandError> {
        let (track_index, scene_index) = self.slot_index(track, scene)?;
        let found = self.tracks.get(track_index);
        found
            .and_then(|t| Some((t, t.clips.get(scene_index)?.as_ref()?)))
            .ok_or(CommandError::EmptySlot { track, scene })
    }

    /// トラックと、その中のスロットの位置 (0 始まりのシーン位置)。曲の上のクリップは断る。
    pub(super) fn slot_index(
        &self,
        track: TrackRef,
        clip: ClipRef,
    ) -> Result<(usize, usize), CommandError> {
        let track_index = self.track_index(track)?;
        self.clip_track(track)?;
        let scene_index = match clip {
            ClipRef::Scene(scene) => self.scene_index(scene)?,
            ClipRef::Clip { clip: id } => self
                .tracks
                .get(track_index)
                .and_then(|t| {
                    t.clips
                        .iter()
                        .position(|slot| slot.as_ref().is_some_and(|c| c.id == id))
                })
                .ok_or_else(|| match self.in_the_song(track, clip) {
                    Ok(Some(_)) => CommandError::InTheSong { track, clip },
                    _ => CommandError::NoSuchClip { track, clip },
                })?,
        };
        Ok((track_index, scene_index))
    }

    /// オーディオクリップを置けるスロットの、トラックとシーン (並びが変わっても、同じスロットを指す)。
    ///
    /// # Errors
    ///
    /// トラックかシーンがない・オーディオトラックではない・もうクリップがあるとき。
    pub fn empty_audio_slot(
        &self,
        track: TrackRef,
        scene: SceneRef,
    ) -> Result<(TrackId, SceneId), CommandError> {
        self.empty_slot(TrackRole::Audio, track, scene)
    }

    /// オーディオトラックの ID。
    ///
    /// # Errors
    ///
    /// トラックがないとき、オーディオトラックではないとき。
    pub fn audio_track(&self, track: TrackRef) -> Result<TrackId, CommandError> {
        self.track_holding(TrackRole::Audio, track)
            .map(|own| own.id)
    }

    /// ノートのクリップを置ける、空のスロット。
    ///
    /// # Errors
    ///
    /// トラックかシーンがない・ノートを鳴らすトラックではない・もうクリップがあるとき。
    pub fn empty_note_slot(
        &self,
        track: TrackRef,
        scene: SceneRef,
    ) -> Result<(TrackId, SceneId), CommandError> {
        self.empty_slot(TrackRole::Track, track, scene)
    }

    /// スロットにある、ノートのクリップ。
    ///
    /// # Errors
    ///
    /// トラックかシーンがない・スロットが空・ノートのクリップではないとき。
    pub fn note_clip(
        &self,
        track: TrackRef,
        scene: SceneRef,
    ) -> Result<(TrackId, SceneId, ClipId), CommandError> {
        let (track_index, scene_index) = self.slot_index(track, ClipRef::Scene(scene))?;
        let clip = self.tracks.get(track_index);
        let clip = clip.and_then(|own| own.clips.get(scene_index)?.as_ref());
        let row = self.scenes.get(scene_index);
        let empty = || CommandError::EmptySlot {
            track,
            scene: scene.into(),
        };
        let (clip, row) = clip.zip(row).ok_or_else(empty)?;
        if clip.audio().is_some() {
            return Err(CommandError::SlotTaken { track, scene });
        }
        Ok((self.track(track)?.id, row.id, clip.id))
    }

    fn empty_slot(
        &self,
        role: TrackRole,
        track: TrackRef,
        scene: SceneRef,
    ) -> Result<(TrackId, SceneId), CommandError> {
        let (_, scene_index) = self.vacant(role, track, scene)?;
        let target = self.track(track)?;
        let row = self.scenes.get(scene_index);
        let row = row.ok_or(CommandError::EmptySlot {
            track,
            scene: scene.into(),
        })?;
        Ok((target.id, row.id))
    }

    /// `track` が、役割 `role` のトラックなら、それ。
    pub(crate) fn track_holding(
        &self,
        role: TrackRole,
        track: TrackRef,
    ) -> Result<&Track, CommandError> {
        let target = self.clip_track(track)?;
        if target.role == role {
            return Ok(target);
        }
        Err(match role {
            TrackRole::Audio => CommandError::NeedsAudioTrack { track },
            TrackRole::Track | TrackRole::Return | TrackRole::Group => {
                CommandError::NeedsInstrumentTrack { track }
            }
        })
    }

    /// 役割 `role` のトラックの、空いているスロットの位置 (0 始まりのトラック位置・シーン位置)。
    pub(super) fn vacant(
        &self,
        role: TrackRole,
        track: TrackRef,
        scene: SceneRef,
    ) -> Result<(usize, usize), CommandError> {
        let (track_index, scene_index) = self.slot_index(track, ClipRef::Scene(scene))?;
        let target = self.track_holding(role, track)?;
        if target.clips.get(scene_index).is_some_and(Option::is_some) {
            return Err(CommandError::SlotTaken { track, scene });
        }
        Ok((track_index, scene_index))
    }

    /// 中身を直すクリップと、その場所 (トラックは 0 始まりの位置)。クリップの ID でなら、曲の上のものも指せる。
    pub(super) fn clip_position(
        &self,
        track: TrackRef,
        clip: ClipRef,
    ) -> Result<(usize, ClipAt, &Clip), CommandError> {
        if let Some((index, id)) = self.in_the_song(track, clip)? {
            return Ok((index, ClipAt::Clip(id), self.clip(track, clip)?.1));
        }
        let (track, scene, found) = self.slot_position(track, clip)?;
        Ok((track, ClipAt::Scene(scene + 1), found))
    }

    /// クリップの小節を数える拍子: 曲の上のものは、置いたところの拍子。スロットのものは、曲の頭の拍子。
    pub(super) fn signature_of_clip(
        &self,
        track: TrackRef,
        clip: ClipRef,
    ) -> Result<TimeSignature, CommandError> {
        let placed = self.in_the_song(track, clip)?.and_then(|(index, id)| {
            let mut song = self.tracks.get(index)?.song.iter();
            song.find(|own| own.clip.id == id)
        });
        Ok(placed.map_or(self.signature_at_start(), |own| {
            self.time().meter().at(own.start)
        }))
    }

    /// スロットのクリップと、その位置 (0 始まりのトラック位置・シーン位置)。
    pub(super) fn slot_position(
        &self,
        track: TrackRef,
        scene: ClipRef,
    ) -> Result<(usize, usize, &Clip), CommandError> {
        let (track_index, scene_index) = self.slot_index(track, scene)?;
        self.tracks
            .get(track_index)
            .and_then(|t| t.clips.get(scene_index))
            .and_then(Option::as_ref)
            .map(|clip| (track_index, scene_index, clip))
            .ok_or(CommandError::EmptySlot { track, scene })
    }

    /// ノートのクリップと、その位置と、ノートの並び。オーディオのクリップは断る。
    pub(crate) fn notes_position(
        &self,
        track: TrackRef,
        scene: ClipRef,
    ) -> Result<(usize, ClipAt, &Clip, &[Note]), CommandError> {
        let (track_index, at, clip) = self.clip_position(track, scene)?;
        match &clip.content {
            ClipContent::Notes(notes) => Ok((track_index, at, clip, notes)),
            ClipContent::Audio(_) => Err(CommandError::NotANoteClip { track, scene }),
        }
    }

    /// `host` のチェーン。
    pub(crate) fn chain(&self, host: HostRef) -> Result<Chain<'_>, CommandError> {
        Ok(match host {
            Host::Master => Chain {
                place: Host::Master,
                id: Host::Master,
                plays: false,
                devices: &self.master.devices,
                racks: &self.master.racks,
            },
            Host::Track(track) => {
                let found = self.track(track)?;
                Chain {
                    place: Host::Track(self.track_index(track)? + 1),
                    id: Host::Track(found.id),
                    plays: found.role.has_instrument(),
                    devices: &found.devices,
                    racks: &found.racks,
                }
            }
        })
    }

    /// `host` のチェーンと、その中のデバイスの位置 (0 始まり)、そのデバイス。
    pub(crate) fn device_position(
        &self,
        host: HostRef,
        device: DeviceRef,
    ) -> Result<(Chain<'_>, usize, &Device), CommandError> {
        let chain = self.chain(host)?;
        let missing = CommandError::NoSuchDevice {
            track: host,
            device,
        };
        let index = position_of(chain.devices, device).ok_or(missing.clone())?;
        let found = chain.devices.get(index).ok_or(missing)?;
        Ok((chain, index, found))
    }

    /// `host` のチェーンと、その中のラックの位置 (0 始まり)。
    pub(super) fn rack_position(
        &self,
        track: HostRef,
        rack: RackRef,
    ) -> Result<(Chain<'_>, usize), CommandError> {
        let chain = self.chain(track)?;
        let missing = CommandError::NoSuchRack { track, rack };
        let index = position_of(chain.racks, rack).ok_or(missing)?;
        Ok((chain, index))
    }

    /// [`rack_position`](Self::rack_position) と、ラックの中のチェーンの位置 (0 始まり)。
    pub(crate) fn rack_chain_position(
        &self,
        track: HostRef,
        rack: RackRef,
        chain: RackChainRef,
    ) -> Result<(Chain<'_>, usize, usize), CommandError> {
        let (own, index) = self.rack_position(track, rack)?;
        let chains = own.racks.get(index).map(|own| own.chains.as_slice());
        let at = position_of(chains.unwrap_or_default(), chain);
        let at = at.ok_or(CommandError::NoSuchRackChain { track, rack, chain })?;
        Ok((own, index, at))
    }

    /// `track` のラックのチェーン 1 本と、そこへ新しいデバイスを挿せる位置。
    ///
    /// # Errors
    ///
    /// 持ち主・ラック・チェーンのどれかがないとき。
    pub fn room_in_rack(
        &self,
        track: HostRef,
        rack: RackRef,
        chain: RackChainRef,
    ) -> Result<Room, CommandError> {
        let (own, index, at) = self.rack_chain_position(track, rack, chain)?;
        let room = own.racks.get(index);
        let room = room.and_then(|rack| racks::room(own.devices, rack, at));
        room.ok_or(CommandError::NoSuchRackChain { track, rack, chain })
    }

    /// `track` のマクロの、ラックの指し方と、ラックの中の位置 (0 始まり)。
    pub(super) fn macro_position(
        &self,
        track: HostRef,
        r#macro: MacroRef,
    ) -> Result<(RackRef, usize), CommandError> {
        let missing = CommandError::NoSuchMacro { track, r#macro };
        let (rack, at) = match r#macro {
            MacroRef::Within { rack, r#macro } => {
                let (chain, index) = self.rack_position(track, rack)?;
                let own = chain.racks.get(index);
                (own, own.and_then(|own| position_of(&own.macros, r#macro)))
            }
            MacroRef::Id { id } => {
                let place = |own: &Rack| own.macros.iter().position(|own| own.id == id);
                let mut racks = self.chain(track)?.racks.iter();
                let found = racks.find_map(|own| Some((own, place(own)?)));
                found.map_or((None, None), |(own, at)| (Some(own), Some(at)))
            }
        };
        let (rack, at) = rack.zip(at).ok_or(missing)?;
        Ok((Ref::Id { id: rack.id }, at))
    }

    /// `track` のマクロ 1 つ。
    pub(crate) fn find_macro(
        &self,
        track: HostRef,
        r#macro: MacroRef,
    ) -> Result<&Macro, CommandError> {
        let (rack, at) = self.macro_position(track, r#macro)?;
        let (chain, index) = self.rack_position(track, rack)?;
        let own = chain.racks.get(index).and_then(|own| own.macros.get(at));
        own.ok_or(CommandError::NoSuchMacro { track, r#macro })
    }

    /// 曲の上の位置を、いまの拍子で tick に直す。
    pub(crate) fn beats_of(&self, position: SongPosition) -> Result<Beats, CommandError> {
        position.resolve(self.time().meter())
    }

    /// 2 つの位置を、いまの拍子で拍に直し、範囲として通るかを確かめる。
    pub(super) fn span(
        &self,
        start: SongPosition,
        end: SongPosition,
    ) -> Result<(f64, f64), CommandError> {
        let start = self.beats_of(start)?.to_f64();
        let end = self.beats_of(end)?.to_f64();
        check_span(start, end)?;
        Ok((start, end))
    }
}

/// デバイスのコマンドが指した、チェーン 1 本 ([`Project::chain`])。
#[derive(Debug, Clone, Copy)]
pub(crate) struct Chain<'a> {
    /// 持ち主の、いまの番号 (1 始まり)。
    pub(crate) place: Host<usize>,
    /// 持ち主の ID。
    pub(crate) id: Host<TrackId>,
    /// 音源のあるチェーンか (トラックだけ)。
    pub(super) plays: bool,
    pub(crate) devices: &'a [Device],
    pub(crate) racks: &'a [Rack],
}

impl Chain<'_> {
    /// ラックの表を `after` にする変更。変わらなければ `None`。ラックを出入りするものは、どれもここを通るので、いなくなったデバイスを
    /// 指すマクロの先も、ここで外す。
    pub(crate) fn rerack(&self, mut after: Vec<Rack>) -> Option<Change> {
        macros::release(&mut after);
        (after != self.racks).then(|| Change::Racks {
            track_id: self.id,
            before: self.racks.to_vec(),
            after,
        })
    }
}

/// ID を持つもの。[`position_of`] が、種類によらず同じやり方で探すためのもの。
pub(super) trait Entity {
    type Id: PartialEq + Copy;
    fn id(&self) -> Self::Id;
}

impl Entity for Track {
    type Id = TrackId;
    fn id(&self) -> TrackId {
        self.id
    }
}

impl Entity for Device {
    type Id = DeviceId;
    fn id(&self) -> DeviceId {
        self.id
    }
}

impl Entity for Scene {
    type Id = SceneId;
    fn id(&self) -> SceneId {
        self.id
    }
}

impl Entity for Asset {
    type Id = AssetId;
    fn id(&self) -> AssetId {
        self.id
    }
}

impl Entity for Macro {
    type Id = MacroId;
    fn id(&self) -> MacroId {
        self.id
    }
}

impl Entity for Mapping {
    type Id = MappingId;
    fn id(&self) -> MappingId {
        self.id
    }
}

impl Entity for Rack {
    type Id = RackId;
    fn id(&self) -> RackId {
        self.id
    }
}

impl Entity for RackChain {
    type Id = RackChainId;
    fn id(&self) -> RackChainId {
        self.id
    }
}

impl Entity for Lfo {
    type Id = LfoId;
    fn id(&self) -> LfoId {
        self.id
    }
}

impl Entity for Note {
    type Id = NoteId;
    fn id(&self) -> NoteId {
        self.id
    }
}

/// selector が指すものの、いまの位置 (0 始まり)。番号は 1 始まりで読む。ID は、その ID を持つものだけを指す。
pub(super) fn position_of<T: Entity>(items: &[T], selector: Ref<T::Id>) -> Option<usize> {
    match selector {
        Ref::Position(number) => number.checked_sub(1).filter(|index| *index < items.len()),
        Ref::Id { id } => items.iter().position(|item| item.id() == id),
    }
}
