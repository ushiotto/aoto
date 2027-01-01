//! トラックの編集。

use crate::change::Change;
use crate::command::family::Tracks;
use crate::command::CommandError;
use crate::devices::LEGACY_CHAIN;
use crate::ids::{DeviceId, Host, IdAllocator, Raw, TrackId, TrackRef};
use crate::mapping::MapTarget;
use crate::mixer::MixParam;
use crate::project::{Project, Track};
use crate::routing::{RoutingError, TrackRole, TrackSend};
use crate::target::LineTarget;

impl Project {
    pub(super) fn plan_tracks(
        &self,
        command: Tracks<'_>,
        ids: &mut IdAllocator,
    ) -> Result<Vec<Change>, CommandError> {
        match command {
            Tracks::TrackAdd { name } => {
                self.check_room(TrackRole::Track)?;
                let id = ids.allocate()?;
                let mut devices = [DeviceId::from_raw(0); LEGACY_CHAIN.len()];
                for device in &mut devices {
                    *device = ids.allocate()?;
                }
                Ok(vec![Change::TrackAdded {
                    track: self.tracks.len() + 1,
                    value: Box::new(Track::new(id, name, self.scenes.len(), devices)),
                }])
            }
            Tracks::AudioTrackAdd { name } => self.add_bus(name, TrackRole::Audio, ids),
            Tracks::ReturnAdd { name } => self.add_bus(name, TrackRole::Return, ids),
            Tracks::GroupAdd { name } => self.add_bus(name, TrackRole::Group, ids),
            Tracks::TrackSetOutput { track, group } => {
                let target = self.track(*track)?;
                let after = group.map(|group| self.track(group)).transpose()?;
                let after = after.map(|group| group.id);
                self.check_output(target, after)?;
                Ok(vec![Change::Output {
                    track_id: target.id,
                    before: target.output,
                    after,
                }])
            }
            Tracks::SendSet {
                track,
                to,
                level_db,
            } => self.resend(*track, *to, |before, to| {
                let level_db = MixParam::VolumeDb.accept(*level_db)?;
                let pre = before.is_some_and(|send| send.pre);
                Ok(Some(TrackSend { to, level_db, pre }))
            }),
            Tracks::SendSetPre { track, to, pre } => {
                let from = self.track(*track)?.id;
                self.resend(*track, *to, |before, to| {
                    let before = before.ok_or(RoutingError::NoSuchSend { from, to })?;
                    Ok(Some(TrackSend {
                        pre: *pre,
                        ..before
                    }))
                })
            }
            Tracks::SendRemove { track, to } => {
                let from = self.track(*track)?.id;
                let removed = self.resend(*track, *to, |before, to| {
                    before.ok_or(RoutingError::NoSuchSend { from, to })?;
                    Ok(None)
                })?;
                let to = self.track(*to)?.id;
                let mut changes =
                    self.unmapped(|mapped| *mapped == MapTarget::SendLevel { track: from, to });
                let sent = LineTarget::SendLevel { to };
                changes.extend(self.unautomated(Host::Track(from), |target| target == sent));
                changes.extend(removed);
                Ok(changes)
            }
            Tracks::TrackRemove { track } => self.removal(*track),
            Tracks::TrackRename { track, name } => {
                let index = self.track_index(*track)?;
                Ok(vec![Change::TrackName {
                    track: index + 1,
                    before: self.track(*track)?.name.clone(),
                    after: name.clone(),
                }])
            }
            Tracks::TrackMove { track, position } => self.move_track(*track, *position),
            Tracks::TrackDuplicate { track } => self.duplicate_track(*track, ids),
        }
    }

    /// `track` から `to` へのセンドを、`edit` で書き換える変更。
    fn resend(
        &self,
        track: TrackRef,
        to: TrackRef,
        edit: impl FnOnce(Option<TrackSend>, TrackId) -> Result<Option<TrackSend>, CommandError>,
    ) -> Result<Vec<Change>, CommandError> {
        let (from, to) = (self.track(track)?, self.track(to)?.id);
        self.check_send(from, to)?;
        let before = from.send_to(to).copied();
        Ok(vec![Change::Send {
            track_id: from.id,
            to,
            before,
            after: edit(before, to)?,
        }])
    }

    /// 音源のないトラック (オーディオトラック・リターン・グループ) を、末尾に足す変更。
    fn add_bus(
        &self,
        name: &str,
        role: TrackRole,
        ids: &mut IdAllocator,
    ) -> Result<Vec<Change>, CommandError> {
        self.check_room(role)?;
        Ok(vec![Change::TrackAdded {
            track: self.tracks.len() + 1,
            value: Box::new(Track::bus(ids.allocate()?, name, role, self.scenes.len())),
        }])
    }

    /// トラックを消す変更: 中身 (グループなら) を中のものから順に。そこへのセンド (リターンなら) と、そこを指す鍵を、先に消す。
    fn removal(&self, track: TrackRef) -> Result<Vec<Change>, CommandError> {
        let target = self.track(track)?;
        let gone = self.with_members(target.id);
        let mut changes = self.unmapped(|mapped| match mapped {
            MapTarget::SendLevel { track, to } => gone.contains(track) || *to == target.id,
            MapTarget::DeviceParam { track, .. } | MapTarget::Macro { track, .. } => {
                track.track().is_some_and(|track| gone.contains(&track))
            }
            MapTarget::TrackMix { track, .. }
            | MapTarget::ClipLaunch { track, .. }
            | MapTarget::TrackStop { track }
            | MapTarget::TrackArm { track }
            | MapTarget::TrackMute { track }
            | MapTarget::TrackOff { track }
            | MapTarget::TrackSolo { track } => gone.contains(track),
            MapTarget::MasterVolume
            | MapTarget::SceneLaunch { .. }
            | MapTarget::PlayStop
            | MapTarget::TransportStart
            | MapTarget::TransportStop => false,
        });
        for from in &self.tracks {
            let sent = LineTarget::SendLevel { to: target.id };
            changes.extend(self.unautomated(Host::Track(from.id), |own| own == sent));
            changes.extend(from.send_to(target.id).map(|send| Change::Send {
                track_id: from.id,
                to: target.id,
                before: Some(*send),
                after: None,
            }));
        }
        let mut left = self.tracks.clone();
        let mut master = self.master.devices.clone();
        let chains = left.iter_mut();
        let chains = chains.map(|track| (Host::Track(track.id), &mut track.devices));
        for (track_id, chain) in chains.chain([(Host::Master, &mut master)]) {
            for device in chain {
                let Some(key) = device.settings.key_mut() else {
                    continue;
                };
                if let Some(before) = key.take_if(|key| gone.contains(key)) {
                    changes.push(Change::Key {
                        track_id,
                        device_id: device.id,
                        before: Some(before),
                        after: None,
                    });
                }
            }
        }
        for id in gone {
            let index = left.iter().position(|track| track.id == id);
            let index = index.ok_or(CommandError::NoSuchTrack(track))?;
            changes.push(Change::TrackRemoved {
                track: index + 1,
                value: Box::new(left.remove(index)),
            });
        }
        Ok(changes)
    }
}
