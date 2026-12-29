import { useHeadMode } from "../hooks/useHeadMode";
import { useKeyTarget } from "../hooks/useKeyTarget";
import { SCENE_ATTRIBUTE } from "../hooks/useSceneDrag";
import type { SceneWork } from "../hooks/useSceneWork";
import type { Action } from "../logic/action";
import { keyArea } from "../logic/keyFocus";
import { removeSceneAsk, rowOf } from "../logic/sceneEdit";
import type { RowPhase } from "../logic/sceneFollow";
import type { Project, Scene, SceneId } from "../types";
import { RemoveConfirm } from "./RemoveConfirm";
import { SceneFace } from "./SceneFace";

interface Props {
  project: Project;
  scene: Scene;
  /** 表示する番号 (1 始まり)。対象を指すのには使わない (ID で指す)。 */
  number: number;
  work: SceneWork;
  run: (action: Action) => void;
  /** この行が進んでいるか、待っているか。 */
  phase: RowPhase | null;
  /** フォローアクションの欄が、このシーンのものか。 */
  followed: boolean;
  toggleFollow: (id: SceneId) => void;
}

/** シーンの行。中のどこにフォーカスがあっても、キーはこのシーンに効く (src/logic/keymapScenes.ts)。 */
export function SceneRow({ project, scene, number, work, run, phase, followed, toggleFollow }: Props) {
  const clips = rowOf(project, scene.id);
  const { root, mode, setMode, end } = useHeadMode(clips);
  const ask = () => {
    setMode({ members: clips, again: false });
  };
  const back = () => {
    end(".scene-number");
  };
  const row = useKeyTarget({ ...work.keysOf(scene.id), remove: ask }, { active: mode === "idle" });
  const { drag } = work;
  const last = project.scenes.at(-1)?.id === scene.id;
  const marks = [
    drag?.scene === scene.id ? " dragging" : "",
    drag?.before === scene.id ? " drop-before" : "",
    last && drag?.before === "end" ? " drop-after" : "",
  ];
  return (
    <div
      ref={root}
      className={`scene-row${marks.join("")}`}
      {...{ [SCENE_ATTRIBUTE]: scene.id }}
      {...keyArea("scene")}
      {...row}
    >
      {typeof mode === "object" ? (
        <RemoveConfirm
          // クリップが変わったら、尋ね直す: フォーカスも「No」から始める。
          key={`${mode.members} ${mode.again}`}
          operation="scene_remove"
          ask={removeSceneAsk(project, scene, mode.again)}
          onCancel={back}
          onConfirm={() => {
            back();
            work.remove(scene.id, () => {
              setMode({ members: null, again: true });
            });
          }}
        />
      ) : (
        <SceneFace
          project={project}
          scene={scene}
          number={number}
          work={work}
          run={run}
          renaming={mode === "renaming"}
          setRenaming={(renaming) => {
            setMode(renaming ? "renaming" : "idle");
          }}
          end={back}
          ask={ask}
          phase={phase}
          followed={followed}
          toggleFollow={toggleFollow}
        />
      )}
    </div>
  );
}
