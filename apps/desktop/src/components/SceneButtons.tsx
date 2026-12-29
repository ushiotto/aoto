import type { Action } from "../logic/action";
import { mapScene } from "../logic/mapTargets";
import { sceneToSong, whyNotPut } from "../logic/songPut";
import { launchScene } from "../logic/trackCommands";
import type { Project, Scene } from "../types";
import { OpButton } from "./OpButton";
import { WhyButton } from "./WhyButton";

interface Props {
  project: Project;
  scene: Scene;
  run: (action: Action) => void;
  /** 消してよいか、尋ねる。 */
  ask: () => void;
}

/** シーンの行のボタン: 鳴らす (名前)、曲の終わりに置く、消す。 */
export function SceneButtons({ project, scene, run, ask }: Props) {
  return (
    <>
      <OpButton
        operation="scene_launch"
        {...mapScene(scene.id)}
        className="scene"
        title={scene.name}
        onClick={() => {
          run(launchScene(scene));
        }}
      >
        <span className="fit">{scene.name}</span>
      </OpButton>
      <WhyButton
        operation="scene_to_song"
        className="scene-put"
        aria-label={`曲の終わりに ${scene.name} を置く`}
        title={`${scene.name} のクリップを、曲の終わりに置く (鳴らさない)`}
        why={whyNotPut(project, scene)}
        onClick={() => {
          run(sceneToSong(scene));
        }}
      >
        +曲
      </WhyButton>
      <OpButton
        operation="scene_remove"
        className="scene-remove"
        aria-label={`シーン ${scene.name} を消す`}
        title="シーンを、クリップごと消す"
        onClick={ask}
      >
        ×
      </OpButton>
    </>
  );
}
