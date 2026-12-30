//! 起動のしかたの編集。

use crate::command::family::Launching;
use crate::command::CommandError;
use crate::follow::FollowAction;
use crate::history::Change;
use crate::ids::{ClipRef, TrackRef};
use crate::launch::{ClipLaunchSettings, LaunchSettings};
use crate::project::Project;

impl Project {
    pub(super) fn plan_launching(
        &self,
        command: Launching<'_>,
    ) -> Result<Vec<Change>, CommandError> {
        match command {
            Launching::LaunchSetQuantize { quantize } => {
                Ok(self.relaunch(|launch| launch.quantize = *quantize))
            }
            Launching::LaunchSetEmptySlots { empty_slots } => {
                Ok(self.relaunch(|launch| launch.empty_slots = *empty_slots))
            }
            Launching::ClipSetLaunchMode { track, scene, mode } => {
                self.reclip(*track, *scene, |launch| launch.mode = *mode)
            }
            Launching::ClipSetLaunchQuantize {
                track,
                scene,
                quantize,
            } => self.reclip(*track, *scene, |launch| launch.quantize = *quantize),
            Launching::ClipSetFollow {
                track,
                scene,
                count,
                unit,
                a,
                chance_a,
                b,
                chance_b,
            } => {
                let find = |clip| self.slot_position(*track, clip).map(|(_, _, clip)| clip.id);
                let follow = FollowAction {
                    count: *count,
                    unit: *unit,
                    a: a.resolve(find)?,
                    chance_a: *chance_a,
                    b: b.resolve(find)?,
                    chance_b: *chance_b,
                };
                follow.check()?;
                self.reclip(*track, *scene, |launch| launch.follow = Some(follow))
            }
            Launching::ClipClearFollow { track, scene } => {
                self.reclip(*track, *scene, |launch| launch.follow = None)
            }
        }
    }

    /// プロジェクトの起動の設定を `set` で書き換える変更。
    fn relaunch(&self, set: impl FnOnce(&mut LaunchSettings)) -> Vec<Change> {
        let mut after = self.launch;
        set(&mut after);
        vec![Change::Launch {
            before: self.launch,
            after,
        }]
    }

    /// クリップの起動の設定を `set` で書き換える変更。
    fn reclip(
        &self,
        track: TrackRef,
        scene: ClipRef,
        set: impl FnOnce(&mut ClipLaunchSettings),
    ) -> Result<Vec<Change>, CommandError> {
        let (track_index, scene_index, clip) = self.slot_position(track, scene)?;
        let mut after = clip.launch;
        set(&mut after);
        Ok(vec![Change::ClipLaunch {
            track: track_index + 1,
            scene: scene_index + 1,
            before: clip.launch,
            after,
        }])
    }
}
