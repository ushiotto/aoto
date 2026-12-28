import { useCarrying, type CarryProps } from "../hooks/useCarrying";
import type { MeterFeed } from "../hooks/useMeters";
import type { Action } from "../logic/action";
import { keyArea } from "../logic/keyFocus";
import { activeSlots } from "../logic/launch";
import { flowOf, isRouted } from "../logic/routing";
import type { HostId, Lifted, PanelFace, Slot, StripFold } from "../logic/session";
import type { View } from "../types";
import { SceneColumn } from "./SceneColumn";
import { TrackColumn } from "./TrackColumn";

interface Props extends Pick<CarryProps, "selected" | "lifted" | "arrival"> {
  view: View;
  meters: MeterFeed;
  fold: StripFold;
  /** 右の欄を開いているトラック (かマスター) と、その面。 */
  panel: { host: HostId; face: PanelFace } | null;
  run: (action: Action) => void;
  select: (at: Slot) => void;
  lift: (lifted: Lifted | null) => void;
  showChain: (host: HostId | null, face?: PanelFace) => void;
}

/**
 * トラックとシーンのマス目。キーの効く場所「セッション」(矢印で選択を動かす、Delete でクリップを消す、⌘X / ⌘C / ⌘V で移す・写す)。
 * クリップのドラッグは、トラックをまたぐので、ここが持つ。
 * マス目の中を押したら、フォーカスはここに来る (WebKit は、押したボタンにフォーカスを移さない)。
 */
export function SessionGrid({
  view,
  selected,
  lifted,
  arrival,
  meters,
  fold,
  panel,
  run,
  select,
  lift,
  showChain,
}: Props) {
  const { project } = view;
  const routed = isRouted(project.tracks);
  const carrying = useCarrying({ project, arrival, selected, lifted, run, lift });
  return (
    <main className={`session${routed ? " routed" : ""}`} tabIndex={-1} {...keyArea("grid")}>
      <output className="spoken">{carrying.words}</output>
      <div className="tracks">
        {project.tracks.map((track, ti) => (
          <TrackColumn
            key={track.id}
            view={view}
            track={track}
            scenes={project.scenes}
            number={ti + 1}
            active={activeSlots(view, track)}
            moving={view.playhead.rolling}
            selected={selected}
            carrying={carrying}
            meters={meters}
            folded={fold.folded}
            face={track.id === panel?.host ? panel.face : null}
            flow={flowOf(project.tracks, track)}
            run={run}
            select={select}
            showChain={showChain}
          />
        ))}
      </div>
      <SceneColumn
        routed={routed}
        view={view}
        meters={meters}
        fold={fold}
        chained={panel?.host === "master"}
        run={run}
        showChain={showChain}
      />
    </main>
  );
}
