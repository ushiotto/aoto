import { memo, type ComponentProps } from "react";
import { useSceneOrder } from "../hooks/useSceneDrag";
import { isEven } from "../logic/even";
import { sameGrid } from "../logic/gridView";
import { activeSlots } from "../logic/launch";
import { flowOf, isRouted } from "../logic/routing";
import { inOrder } from "../logic/sceneDrag";
import type { HostId, PanelFace, StripFold } from "../logic/session";
import { SceneColumn } from "./SceneColumn";
import { TrackColumn } from "./TrackColumn";

/** `view` は、開いているクリップの中身を抜いた表示 (src/logic/gridView.ts)。 */
interface Props extends Pick<
  ComponentProps<typeof TrackColumn>,
  "view" | "meters" | "selected" | "carrying" | "run" | "select"
> {
  fold: StripFold;
  /** 右の欄を開いているトラック (かマスター) と、その面。閉じていれば null。 */
  host: HostId | null;
  face: PanelFace | null;
  showChain: (host: HostId | null, face?: PanelFace) => void;
}

/**
 * マス目の列のすべて。マス目に新しいことがあるときだけ描く: クリップを押した・離した、開いたクリップの中身が届いた、音声の知らせ、
 * 一覧の開け閉めでは、描かない。関数は、どれもいつも同じものを渡すこと (src/hooks/useSteady.ts)。
 */
export const GridColumns = memo(
  function GridColumns({ view: known, meters, fold, host, face, selected, carrying, run, select, showChain }: Props) {
    const way = useSceneOrder(known, run);
    const view = inOrder(known, way.line);
    const { tracks, scenes } = view.project;
    return (
      <>
        <div className="tracks">
          {tracks.map((track, ti) => (
            <TrackColumn
              key={track.id}
              view={view}
              track={track}
              scenes={scenes}
              number={ti + 1}
              active={activeSlots(view, track)}
              moving={view.playhead.rolling}
              selected={selected}
              carrying={carrying}
              meters={meters}
              folded={fold.folded}
              face={track.id === host ? face : null}
              flow={flowOf(tracks, track)}
              run={run}
              select={select}
              showChain={showChain}
            />
          ))}
        </div>
        <SceneColumn
          routed={isRouted(tracks)}
          view={view}
          way={way}
          meters={meters}
          fold={fold}
          chained={host === "master"}
          run={run}
          showChain={showChain}
        />
      </>
    );
  },
  (before, after) => isEven(before, after, "view") && sameGrid(before.view, after.view),
);
