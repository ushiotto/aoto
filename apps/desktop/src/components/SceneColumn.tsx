import { launchScene } from "../logic/trackCommands";
import type { MeterFeed } from "../hooks/useMeters";
import type { View } from "../types";
import type { Action } from "../logic/action";
import type { HostId, StripFold } from "../logic/session";
import { mapScene } from "../logic/mapTargets";
import { sceneToSong, whyNotPut } from "../logic/songPut";
import { MasterStrip } from "./MasterStrip";
import { OpButton } from "./OpButton";
import { WhyButton } from "./WhyButton";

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
          <div className="scene-row" key={scene.id}>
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
              <span className="dim">{si + 1}</span>
            </OpButton>
            <WhyButton
              operation="scene_to_song"
              className="scene-put"
              aria-label={`曲の終わりに ${scene.name} を置く`}
              title={`${scene.name} のクリップを、曲の終わりに置く (鳴らさない)`}
              why={whyNotPut(view.project, scene)}
              onClick={() => {
                run(sceneToSong(scene));
              }}
            >
              +曲
            </WhyButton>
          </div>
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
