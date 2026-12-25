import { launchScene } from "../logic/trackCommands";
import type { MeterFeed } from "../hooks/useMeters";
import type { Master, Scene } from "../types";
import type { Action } from "../logic/action";
import { MasterStrip } from "./MasterStrip";
import { OpButton } from "./OpButton";

interface Props {
  /** トラックの見出しの下に、音の行き先の行があるか (同じ高さを空けて、行をそろえる)。 */
  routed: boolean;
  scenes: Scene[];
  master: Master;
  meters: MeterFeed;
  run: (action: Action) => void;
}

/** 右端の列: シーンをまとめて再生するボタンと、マスター。 */
export function SceneColumn({ routed, scenes, master, meters, run }: Props) {
  return (
    <section className="column scenes">
      <div className="head plain">Scenes</div>
      {routed && <div className="route plain">Out / Sends</div>}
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
      <MasterStrip master={master} meters={meters} run={run} />
    </section>
  );
}
