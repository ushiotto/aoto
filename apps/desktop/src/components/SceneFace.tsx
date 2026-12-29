import { useKeyTarget } from "../hooks/useKeyTarget";
import type { SceneWork } from "../hooks/useSceneWork";
import type { Action } from "../logic/action";
import { renameScene } from "../logic/sceneEdit";
import type { Project, Scene } from "../types";
import { OpButton } from "./OpButton";
import { SceneButtons } from "./SceneButtons";
import { EditInput } from "./TextFields";

interface Props {
  project: Project;
  scene: Scene;
  number: number;
  work: SceneWork;
  run: (action: Action) => void;
  /** 名前を書き換え中か。 */
  renaming: boolean;
  setRenaming: (renaming: boolean) => void;
  /** 書き換えを、自分で終えた。フォーカスは、番号に戻る。 */
  end: () => void;
  ask: () => void;
}

/**
 * 消してよいか尋ねていないときの、シーンの行。番号が、行のつまみ: ドラッグで並べ替え、ダブルクリックか Enter / F2 で名前を変える。
 * 名前は、押すと鳴るボタンなので、書き換えの入口にはしない (ダブルクリックで 2 度鳴る)。
 */
export function SceneFace({ project, scene, number, work, run, renaming, setRenaming, end, ask }: Props) {
  const rename = () => {
    setRenaming(true);
  };
  const handle = useKeyTarget({ edit: rename }, { active: !renaming });
  return (
    <>
      <OpButton
        operation="scene_rename"
        className="scene-number"
        aria-label={`シーン ${number} ${scene.name} の名前を変える・動かす`}
        title={`${scene.name} — ダブルクリックか Enter で名前を変える、ドラッグで並べ替える`}
        onDoubleClick={rename}
        onPointerDown={(e) => {
          work.begin(e, scene.id);
        }}
        {...work.handlers}
        {...handle}
      >
        {number}
      </OpButton>
      {renaming ? (
        <EditInput
          className="track-name-input"
          label={`${scene.name} の新しい名前`}
          text={scene.name}
          onLeave={() => {
            setRenaming(false);
          }}
          onCancel={end}
          onCommit={(typed) => {
            end();
            const command = renameScene(scene, typed);
            if (command) run(command);
          }}
        />
      ) : (
        <SceneButtons project={project} scene={scene} run={run} ask={ask} />
      )}
    </>
  );
}
