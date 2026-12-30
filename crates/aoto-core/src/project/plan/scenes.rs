//! シーンの編集。

use crate::command::family::{SceneAdds, Scenes};
use crate::command::CommandError;
use crate::history::Change;
use crate::ids::IdAllocator;
use crate::project::{check_scene_place, Project, Scene};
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
}
