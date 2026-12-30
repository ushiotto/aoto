//! シーンの変更。

use crate::change::bit;
use crate::change::checks::keep_mapped;
use crate::change::family::Scenes;
use crate::change::find::{broken, carry, insertion, position};
use crate::change::{Change, Direction};
use crate::command::CommandError;
use crate::ids::SceneId;
use crate::project::{Project, Scene, Track};
use crate::scene_follow::SceneFollow;

impl Scenes<'_> {
    /// [`Change::apply`]
    pub(super) fn apply(
        self,
        project: &mut Project,
        direction: Direction,
    ) -> Result<(), CommandError> {
        use Direction::{Back, Forward};
        match (self, direction) {
            (
                Self::SceneName {
                    scene_id,
                    before,
                    after,
                },
                _,
            ) => {
                let (from, to) = direction.pick(before, after);
                let mut scenes = project.scenes.iter_mut();
                let own = scenes.find(|own| own.id == *scene_id);
                let own = own.ok_or_else(|| broken(format!("there is no scene {scene_id}")))?;
                if own.name != *from {
                    return Err(broken(format!(
                        "the name of scene {scene_id} is not the one that was recorded"
                    )));
                }
                own.name.clone_from(to);
                Ok(())
            }
            (
                Self::SceneFollow {
                    scene_id,
                    before,
                    after,
                },
                _,
            ) => {
                let (from, to) = direction.pick(before, after);
                refollow(project, *scene_id, *from, *to)
            }
            (Self::SceneMoved { from, to }, _) => {
                let (from, to) = direction.pick(from, to);
                move_scene(project, *from, *to)
            }
            (Self::SceneAdded { scene, value }, Forward)
            | (Self::SceneRemoved { scene, value }, Back) => insert_scene(project, *scene, value),
            (Self::SceneAdded { scene, value }, Back)
            | (Self::SceneRemoved { scene, value }, Forward) => {
                remove_scene(project, *scene, value)
            }
        }
    }

    /// [`Change::changes_nothing`]
    pub(super) fn changes_nothing(self) -> bool {
        match self {
            Self::SceneName { before, after, .. } => before == after,
            Self::SceneMoved { from, to } => from == to,
            Self::SceneFollow { before, after, .. } => before == after,
            Self::SceneAdded { .. } | Self::SceneRemoved { .. } => false,
        }
    }

    /// [`Change::touched`]
    pub(super) fn touched(self) -> Option<u16> {
        match self {
            Self::SceneName { before, after, .. } => Some(bit(before != after, 0)),
            Self::SceneFollow { before, after, .. } => Some(bit(before != after, 0)),
            Self::SceneAdded { .. } | Self::SceneRemoved { .. } | Self::SceneMoved { .. } => None,
        }
    }

    /// [`Change::followed_by`]
    pub(super) fn followed_by(self, next: Self) -> Option<Change> {
        match (self, next) {
            (
                Self::SceneName {
                    scene_id,
                    before,
                    after,
                },
                Self::SceneName {
                    scene_id: same,
                    before: joint,
                    after: newer,
                },
            ) if scene_id == same && after == joint => Some(Change::SceneName {
                scene_id: *scene_id,
                before: before.clone(),
                after: newer.clone(),
            }),
            (
                Self::SceneFollow {
                    scene_id,
                    before,
                    after,
                },
                Self::SceneFollow {
                    scene_id: same,
                    before: joint,
                    after: newer,
                },
            ) if scene_id == same && after == joint => Some(Change::SceneFollow {
                scene_id: *scene_id,
                before: *before,
                after: *newer,
            }),
            _ => None,
        }
    }

    /// [`Change::bytes`] のうち、ヒープのぶん。
    pub(super) fn heap_bytes(self) -> usize {
        match self {
            Self::SceneMoved { .. } | Self::SceneFollow { .. } => 0,
            Self::SceneName { before, after, .. } => before.len() + after.len(),
            Self::SceneAdded { value, .. } | Self::SceneRemoved { value, .. } => value.name.len(),
        }
    }
}

/// スロットを持つトラック。
fn with_slots(project: &mut Project) -> impl Iterator<Item = &mut Track> {
    let tracks = project.tracks.iter_mut();
    tracks.filter(|track| track.role.has_clips())
}

fn insert_scene(project: &mut Project, scene: usize, value: &Scene) -> Result<(), CommandError> {
    let index = insertion(scene, project.scenes.len(), "scene")?;
    project.scenes.insert(index, value.clone());
    keep_followed(project, |project| {
        project.scenes.remove(index);
    })?;
    for track in with_slots(project) {
        track.clips.insert(index, None);
    }
    Ok(())
}

fn remove_scene(project: &mut Project, scene: usize, value: &Scene) -> Result<(), CommandError> {
    let index = position(scene, project.scenes.len(), "scene")?;
    if project.scenes.get(index) != Some(value) {
        return Err(broken(format!(
            "scene {scene} is not the one that was recorded"
        )));
    }
    let empty = |track: &Track| track.clips.get(index).is_some_and(Option::is_none);
    if !with_slots(project).all(|track| empty(track)) {
        return Err(broken(format!("scene {scene} still holds a clip")));
    }
    let removed = project.scenes.remove(index);
    keep_mapped(project, |project| {
        project.scenes.insert(index, removed.clone());
    })?;
    keep_followed(project, |project| project.scenes.insert(index, removed))?;
    for track in with_slots(project) {
        track.clips.remove(index);
    }
    Ok(())
}

/// シーンのフォローアクションを `from` から `to` にする。
fn refollow(
    project: &mut Project,
    scene_id: SceneId,
    from: Option<SceneFollow>,
    to: Option<SceneFollow>,
) -> Result<(), CommandError> {
    let find = |project: &Project| project.scenes.iter().position(|own| own.id == scene_id);
    let index = find(project).ok_or_else(|| broken(format!("there is no scene {scene_id}")))?;
    let set = |project: &mut Project, follow| {
        if let Some(own) = project.scenes.get_mut(index) {
            own.follow = follow;
        }
    };
    if project.scenes.get(index).map(|own| own.follow) != Some(from) {
        return Err(broken(format!(
            "the follow action of scene {scene_id} is not the one that was recorded"
        )));
    }
    set(project, to);
    keep_followed(project, |project| set(project, from))
}

/// シーンのフォローアクションが、いないシーンを名指しするようになったら、`undo` で戻して断る。
fn keep_followed(
    project: &mut Project,
    undo: impl FnOnce(&mut Project),
) -> Result<(), CommandError> {
    let checked = project.check_scene_follows();
    checked.map_err(|(scene, problem)| {
        undo(project);
        broken(format!("scene {scene}: {problem}"))
    })
}

/// シーンと、その行のスロットを、位置 `from` から位置 `to` へ動かす。
fn move_scene(project: &mut Project, from: usize, to: usize) -> Result<(), CommandError> {
    let count = project.scenes.len();
    let (from, to) = (
        position(from, count, "scene")?,
        position(to, count, "scene")?,
    );
    let uneven = |track: &Track| track.clips.len() != count;
    if with_slots(project).any(|track| uneven(track)) {
        return Err(broken("a track does not have one slot for each scene"));
    }
    carry(&mut project.scenes, from, to);
    for track in with_slots(project) {
        carry(&mut track.clips, from, to);
    }
    Ok(())
}
