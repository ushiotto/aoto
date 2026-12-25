import { launchScene } from "../logic/trackCommands";
import type { Scene } from "../types";
import type { Action } from "../logic/action";
import { OpButton } from "./OpButton";

interface Props {
  scenes: Scene[];
  run: (action: Action) => void;
}

/** 右端の列: シーンをまとめて再生するボタン。 */
export function SceneColumn({ scenes, run }: Props) {
  return (
    <section className="column scenes">
      <div className="head plain">Scenes</div>
      <div className="slots">
        {scenes.map((scene, si) => (
          <OpButton
            operation="scene_launch"
            key={scene.id}
            className="scene"
            title={scene.name}
            onClick={() => {
              run(launchScene(scene));
            }}
          >
            <span className="fit">{scene.name}</span>
            <span className="dim">{si + 1}</span>
          </OpButton>
        ))}
      </div>
      <div className="strip">
        <span className="dim">Limiter OFF</span>
      </div>
    </section>
  );
}
