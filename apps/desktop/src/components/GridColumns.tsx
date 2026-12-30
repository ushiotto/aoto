import { memo, type ComponentProps } from "react";
import { useGridOrder } from "../hooks/useGridOrder";
import { isEven } from "../logic/even";
import { sameGrid } from "../logic/gridView";
import { isRouted } from "../logic/routing";
import type { HostId, PanelFace, StripFold } from "../logic/session";
import type { SceneId } from "../types";
import { SceneColumn } from "./SceneColumn";
import { TrackColumns } from "./TrackColumns";

/** `view` は、開いているクリップの中身を抜いた表示 (src/logic/gridView.ts)。 */
interface Props extends Pick<
  ComponentProps<typeof TrackColumns>,
  "view" | "meters" | "selected" | "carrying" | "run" | "select"
> {
  fold: StripFold;
  /** 右の欄を開いているトラック (かマスター) と、その面。閉じていれば null。 */
  host: HostId | null;
  face: PanelFace | null;
  showChain: (host: HostId | null, face?: PanelFace) => void;
  /** フォローアクションの欄を開いているシーン。 */
  followed: SceneId | null;
  toggleFollow: (id: SceneId) => void;
}

/**
 * マス目の列のすべて。マス目に新しいことがあるときだけ描く: クリップを押した・離した、開いたクリップの中身が届いた、音声の知らせ、
 * 一覧の開け閉めでは、描かない。関数は、どれもいつも同じものを渡すこと (src/hooks/useSteady.ts)。
 */
export const GridColumns = memo(
  function GridColumns({ view: known, host, face, selected, carrying, select, ...rest }: Props) {
    const { meters, fold, run, showChain, followed, toggleFollow } = rest;
    const { view, ...order } = useGridOrder(known, run);
    return (
      <>
        <TrackColumns
          view={view}
          way={order.tracks}
          meters={meters}
          folded={fold.folded}
          host={host}
          face={face}
          selected={selected}
          carrying={carrying}
          run={run}
          select={select}
          showChain={showChain}
        />
        <SceneColumn
          routed={isRouted(view.project.tracks)}
          view={view}
          way={order.scenes}
          meters={meters}
          fold={fold}
          chained={host === "master"}
          run={run}
          showChain={showChain}
          followed={followed}
          toggleFollow={toggleFollow}
        />
      </>
    );
  },
  (before, after) => isEven(before, after, "view") && sameGrid(before.view, after.view),
);
