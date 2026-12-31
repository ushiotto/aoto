//! シーンの編集。

use crate::change::Change;
use crate::command::family::{SceneAdds, Scenes};
use crate::command::CommandError;
use crate::ids::{IdAllocator, SceneRef};
use crate::mapping::MapTarget;
use crate::project::{Project, Scene};
use crate::scene_follow::SceneFollow;

impl Project {
    pub(super) fn plan_scene_adds(
        &self,
        command: SceneAdds<'_>,
        ids: &mut IdAllocator,
    ) -> Result<Vec<Change>, CommandError> {
        match command {
            SceneAdds::SceneAdd { name } => Ok(vec![Change::SceneAdded {
                scene: self.scenes.len() + 1,
                value: Scene::new(ids.allocate()?, name.clone()),
            }]),
        }
    }

    pub(super) fn plan_scenes(
        &self,
        command: Scenes<'_>,
        ids: &mut IdAllocator,
    ) -> Result<Vec<Change>, CommandError> {
        match command {
            Scenes::SceneInsert { position, name } => {
                check_scene_place(*position, self.scenes.len() + 1)?;
                Ok(vec![Change::SceneAdded {
                    scene: *position,
                    value: Scene::new(ids.allocate()?, name.clone()),
                }])
            }
            Scenes::SceneRename { scene, name } => {
                let (_, own) = self.scene_position(*scene)?;
                Ok(vec![Change::SceneName {
                    scene_id: own.id,
                    before: own.name.clone(),
                    after: name.clone(),
                }])
            }
            Scenes::SceneRemove { scene } => self.scene_removal(*scene),
            Scenes::SceneMove { scene, position } => {
                let (index, _) = self.scene_position(*scene)?;
                check_scene_place(*position, self.scenes.len())?;
                Ok(vec![Change::SceneMoved {
                    from: index + 1,
                    to: *position,
                }])
            }
            Scenes::SceneDuplicate { scene } => self.duplicate_scene(*scene, ids),
            Scenes::SceneSetFollow {
                scene,
                count,
                unit,
                a,
                chance_a,
                b,
                chance_b,
            } => {
                let find = |scene| self.scene_position(scene).map(|(_, own)| own.id);
                let follow = SceneFollow {
                    count: *count,
                    unit: *unit,
                    a: a.resolve(find)?,
                    chance_a: *chance_a,
                    b: b.resolve(find)?,
                    chance_b: *chance_b,
                };
                follow.check()?;
                self.refollow(*scene, Some(follow))
            }
            Scenes::SceneClearFollow { scene } => self.refollow(*scene, None),
        }
    }

    /// シーンの位置 (0 始まり) と中身。
    fn scene_position(&self, scene: SceneRef) -> Result<(usize, &Scene), CommandError> {
        let index = self.scene_index(scene)?;
        let own = self.scenes.get(index);
        Ok((index, own.ok_or(CommandError::NoSuchScene(scene))?))
    }

    /// シーンのフォローアクションを `after` にする変更。
    fn refollow(
        &self,
        scene: SceneRef,
        after: Option<SceneFollow>,
    ) -> Result<Vec<Change>, CommandError> {
        let (_, own) = self.scene_position(scene)?;
        Ok(vec![Change::SceneFollow {
            scene_id: own.id,
            before: own.follow,
            after,
        }])
    }

    /// シーンを消す変更: 指していた割り当て、その行のクリップ (と、それへの名指し)、行への名指し、シーンの順。
    fn scene_removal(&self, scene: SceneRef) -> Result<Vec<Change>, CommandError> {
        let (index, own) = self.scene_position(scene)?;
        let mut changes = self.unmapped(|mapped| match mapped {
            MapTarget::SceneLaunch { scene } | MapTarget::ClipLaunch { scene, .. } => {
                *scene == own.id
            }
            MapTarget::DeviceParam { .. }
            | MapTarget::TrackMix { .. }
            | MapTarget::SendLevel { .. }
            | MapTarget::MasterVolume
            | MapTarget::Macro { .. }
            | MapTarget::TrackStop { .. }
            | MapTarget::PlayStop
            | MapTarget::TransportStart
            | MapTarget::TransportStop
            | MapTarget::TrackArm { .. }
            | MapTarget::TrackMute { .. }
            | MapTarget::TrackOff { .. }
            | MapTarget::TrackSolo { .. } => false,
        });
        for (track, own) in self.tracks.iter().enumerate() {
            if own.clips.get(index).is_some_and(Option::is_some) {
                changes.extend(self.reslot(track, index, None));
            }
        }
        for other in self.scenes.iter().filter(|other| other.id != own.id) {
            let after = other
                .follow
                .map(|follow| follow.renamed(|scene| (scene != own.id).then_some(scene)));
            if after != other.follow {
                changes.push(Change::SceneFollow {
                    scene_id: other.id,
                    before: other.follow,
                    after,
                });
            }
        }
        changes.push(Change::SceneRemoved {
            scene: index + 1,
            value: own.clone(),
        });
        Ok(changes)
    }

    /// シーンを、すぐ下に、その行のクリップごと写す変更。
    fn duplicate_scene(
        &self,
        scene: SceneRef,
        ids: &mut IdAllocator,
    ) -> Result<Vec<Change>, CommandError> {
        let (index, own) = self.scene_position(scene)?;
        let below = index + 2;
        let copy = ids.allocate()?;
        let itself = |scene| Some(if scene == own.id { copy } else { scene });
        let mut changes = vec![Change::SceneAdded {
            scene: below,
            value: Scene {
                id: copy,
                name: own.name.clone(),
                follow: own.follow.map(|follow| follow.renamed(itself)),
            },
        }];
        for (track, own) in (1..).zip(&self.tracks) {
            let Some(clip) = own.clips.get(index).and_then(Option::as_ref) else {
                continue;
            };
            let mut copy = clip.replica(ids)?;
            copy.launch = clip.launch.renamed(clip.id, copy.id, true);
            // `reslot` は使えない: いまの並びの `below` には、まだ次のシーンのクリップがいる。
            changes.push(Change::Slot {
                track,
                scene: below,
                before: None,
                after: Some(Box::new(copy)),
            });
        }
        Ok(changes)
    }
}

/// シーンを置く位置 (1 始まり) が、`last` までか。
fn check_scene_place(position: usize, last: usize) -> Result<(), CommandError> {
    if (1..=last).contains(&position) {
        return Ok(());
    }
    Err(CommandError::NoSuchScenePlace { position, last })
}
