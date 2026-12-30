//! トラックの編集。

use crate::command::family::Tracks;
use crate::command::CommandError;
use crate::devices::LEGACY_CHAIN;
use crate::envelope::Automated;
use crate::history::Change;
use crate::ids::{DeviceId, Host, IdAllocator, Raw};
use crate::mapping::MapTarget;
use crate::mixer::MixParam;
use crate::project::{Project, Track};
use crate::routing::{RoutingError, TrackRole, TrackSend};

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
                let sent = Automated::SendLevel { to };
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
}
