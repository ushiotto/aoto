import { launchScene } from "../logic/trackCommands";
import type { MeterFeed } from "../hooks/useMeters";
import type { View } from "../types";
import type { Action } from "../logic/action";
import type { HostId, StripFold } from "../logic/session";
import { mapScene } from "../logic/mapTargets";
import { MasterStrip } from "./MasterStrip";
import { OpButton } from "./OpButton";

interface Props {
  /** トラックの見出しの下に、音の行き先の行があるか (同じ高さを空けて、行をそろえる)。 */
  routed: boolean;
  view: View;
  meters: MeterFeed;
  fold: StripFold;
  /** マスターのデバイスチェーンの欄が開いているか。 */
  chained: boolean;
  run: (action: Action) => void;
  showChain: (host: HostId | null) => void;
}

/** 右端の列: シーンをまとめて再生するボタンと、マスター。 */
export function SceneColumn({ routed, view, meters, fold, chained, run, showChain }: Props) {
  return (
    <section className="column scenes">
      <div className="head plain">Scenes</div>
      {routed && <div className="route plain">Out / Sends</div>}
      <div className="slots">
        {view.project.scenes.map((scene, si) => (
          <OpButton
            operation="scene_launch"
            {...mapScene(scene.id)}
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
      <MasterStrip
        view={view}
        meters={meters}
        fold={fold}
        chained={chained}
        run={run}
        toggleChain={() => {
          showChain(chained ? null : "master");
        }}
      />
    </section>
  );
}
