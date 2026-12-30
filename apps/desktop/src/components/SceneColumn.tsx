import type { MeterFeed } from "../hooks/useMeters";
import type { Way } from "../hooks/useOnWay";
import { useSceneWork } from "../hooks/useSceneWork";
import type { SceneOrder } from "../logic/sceneDrag";
import { rowPhase } from "../logic/sceneFollow";
import type { SceneId, View } from "../types";
import type { Action } from "../logic/action";
import type { HostId, StripFold } from "../logic/session";
import { MasterStrip } from "./MasterStrip";
import { SceneRow } from "./SceneRow";

interface Props {
  /** トラックの見出しの下に、音の行き先の行があるか (同じ高さを空けて、行をそろえる)。 */
  routed: boolean;
  view: View;
  /** 描いているシーンの並び。 */
  way: Way<SceneOrder>;
  meters: MeterFeed;
  fold: StripFold;
  /** マスターのデバイスチェーンの欄が開いているか。 */
  chained: boolean;
  run: (action: Action) => void;
  showChain: (host: HostId | null) => void;
  followed: SceneId | null;
  toggleFollow: (id: SceneId) => void;
}

/** 右端の列: シーンの行と、マスター。 */
export function SceneColumn({
  routed,
  view,
  way,
  meters,
  fold,
  chained,
  run,
  showChain,
  followed,
  toggleFollow,
}: Props) {
  const { project } = view;
  const work = useSceneWork(project, way, run);
  return (
    <section className="column scenes">
      <div className="head plain">Scenes</div>
      {routed && <div className="route plain">Out / Sends</div>}
      <div ref={work.root} className="slots">
        {project.scenes.map((scene, si) => (
          <SceneRow
            key={scene.id}
            project={project}
            scene={scene}
            number={si + 1}
            work={work}
            run={run}
            phase={rowPhase(view, scene.id)}
            followed={followed === scene.id}
            toggleFollow={toggleFollow}
          />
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
