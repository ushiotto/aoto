import type { ComponentProps } from "react";
import { useKeyTarget } from "../hooks/useKeyTarget";
import type { SceneWork } from "../hooks/useSceneWork";
import { renameScene } from "../logic/sceneEdit";
import type { SceneId } from "../types";
import { OpButton } from "./OpButton";
import { SceneButtons } from "./SceneButtons";
import { EditInput } from "./TextFields";

interface Props extends Pick<ComponentProps<typeof SceneButtons>, "project" | "scene" | "run" | "ask" | "phase"> {
  number: number;
  work: SceneWork;
  /** 名前を書き換え中か。 */
  renaming: boolean;
  setRenaming: (renaming: boolean) => void;
  /** 書き換えを、自分で終えた。フォーカスは、番号に戻る。 */
  end: () => void;
  followed: boolean;
  toggleFollow: (id: SceneId) => void;
}

/**
 * 消してよいか尋ねていないときの、シーンの行。番号が、行のつまみ: ドラッグで並べ替え、ダブルクリックか Enter / F2 で名前を変える。
 * 名前は、押すと鳴るボタンなので、書き換えの入口にはしない (ダブルクリックで 2 度鳴る)。
 */
export function SceneFace({ scene, number, work, renaming, setRenaming, end, followed, toggleFollow, ...rest }: Props) {
  const { run } = rest;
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
        <SceneButtons
          {...rest}
          scene={scene}
          followed={followed}
          follow={() => {
            toggleFollow(scene.id);
          }}
        />
      )}
    </>
  );
}
