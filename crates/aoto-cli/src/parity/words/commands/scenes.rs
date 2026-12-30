//! シーンのコマンドの、CLI での書き方。

use super::*;

use aoto_core::family::{SceneAdds, Scenes};

pub(crate) fn scene_adds(command: SceneAdds<'_>) -> Line {
    match command {
        SceneAdds::SceneAdd { name } => ("scene-add", vec![name.clone()]),
    }
}

pub(crate) fn scenes(command: Scenes<'_>) -> Line {
    match command {
        Scenes::SceneInsert { position, name } => ("scene-insert", vec![s(position), name.clone()]),
        Scenes::SceneRename { scene, name } => ("scene-rename", vec![s(scene), name.clone()]),
        Scenes::SceneRemove { scene } => ("scene-remove", vec![s(scene)]),
        Scenes::SceneMove { scene, position } => ("scene-move", vec![s(scene), s(position)]),
        Scenes::SceneDuplicate { scene } => ("scene-duplicate", vec![s(scene)]),
        Scenes::SceneSetFollow {
            scene,
            count,
            unit,
            a,
            chance_a,
            b,
            chance_b,
        } => (
            "scene-set-follow",
            vec![
                s(scene),
                s(count),
                value(unit),
                s(a),
                s(chance_a),
                s(b),
                s(chance_b),
            ],
        ),
        Scenes::SceneClearFollow { scene } => ("scene-clear-follow", vec![s(scene)]),
    }
}
