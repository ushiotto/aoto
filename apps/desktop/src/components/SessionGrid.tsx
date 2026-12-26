import type { MeterFeed } from "../hooks/useMeters";
import type { Action } from "../logic/action";
import { keyArea } from "../logic/keyFocus";
import { activeSlots } from "../logic/launch";
import type { HostId, Slot } from "../logic/slots";
import { flowOf, isRouted } from "../logic/routing";
import type { PanelFace } from "../logic/session";
import type { View } from "../types";
import { SceneColumn } from "./SceneColumn";
import { TrackColumn } from "./TrackColumn";

interface Props {
  view: View;
  selected: Slot | null;
  meters: MeterFeed;
  /** 右の欄を開いているトラック (かマスター) と、その面。 */
  panel: { host: HostId; face: PanelFace } | null;
  run: (action: Action) => void;
  select: (at: Slot) => void;
  showChain: (host: HostId | null, face?: PanelFace) => void;
}

/**
 * トラックとシーンのマス目。キーの効く場所「セッション」(矢印で選択を動かす、Delete でクリップを消す)。
 * マス目の中を押したら、フォーカスはここに来る (WebKit は、押したボタンにフォーカスを移さない)。
 */
export function SessionGrid({ view, selected, meters, panel, run, select, showChain }: Props) {
  const { project } = view;
  const routed = isRouted(project.tracks);
  return (
    <main className={`session${routed ? " routed" : ""}`} tabIndex={-1} {...keyArea("grid")}>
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
            meters={meters}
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
        chained={panel?.host === "master"}
        run={run}
        showChain={showChain}
      />
    </main>
  );
}
