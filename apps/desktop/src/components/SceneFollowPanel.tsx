import { useKeyTarget } from "../hooks/useKeyTarget";
import type { Action } from "../logic/action";
import { chanceOf } from "../logic/followDeeds";
import {
  choiceOf,
  clearSceneFollow,
  SCENE_FOLLOW_UNIT_LABELS,
  SCENE_FOLLOW_UNITS,
  sceneChoices,
  setSceneAction,
  setSceneOther,
  setSceneUnit,
  stepSceneChance,
  stepSceneCount,
} from "../logic/sceneFollow";
import type { Project, Scene } from "../types";
import { FollowFields } from "./FollowFields";
import { OpButton } from "./OpButton";

interface Props {
  project: Project;
  scene: Scene;
  run: (action: Action) => void;
  close: () => void;
}

/** シーンのフォローアクションの欄。マス目の下に、横 1 行で出る。 */
export function SceneFollowPanel({ project, scene, run, close }: Props) {
  // 「やめる」(Escape) で、欄を閉じる。
  const keys = useKeyTarget({ cancel: close });
  const { options, labels } = sceneChoices(project);
  const { id, name, follow } = scene;
  return (
    <section
      className="scene-follow-panel follow-panel launch"
      aria-label={`${name} のフォローアクションの設定`}
      {...keys}
    >
      <strong className="fit" title={name}>
        {name}
      </strong>
      <FollowFields
        label="行のフォローアクション"
        operations={{ chance: "scene_follow_chance", count: "scene_follow_count" }}
        value={follow ? { ...follow, a: choiceOf(follow.a), b: choiceOf(follow.b), chance: chanceOf(follow) } : null}
        options={options}
        labels={labels}
        units={SCENE_FOLLOW_UNITS}
        unitLabels={SCENE_FOLLOW_UNIT_LABELS}
        onAction={(choice) => {
          run(choice === null ? clearSceneFollow(id) : setSceneAction(id, choice));
        }}
        onOther={(choice) => {
          run(setSceneOther(id, choice));
        }}
        onChance={(direction) => {
          run(stepSceneChance(id, direction));
        }}
        onCount={(direction) => {
          run(stepSceneCount(id, direction));
        }}
        onUnit={(unit) => {
          run(setSceneUnit(id, unit));
        }}
      />
      <OpButton operation="scene_follow_open" className="panel-close" aria-label="欄を閉じる" onClick={close}>
        ×
      </OpButton>
    </section>
  );
}
