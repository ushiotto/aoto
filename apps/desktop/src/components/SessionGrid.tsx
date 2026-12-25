import type { MeterFeed } from "../hooks/useMeters";
import type { Action } from "../logic/action";
import { keyArea } from "../logic/keyFocus";
import { activeSlots } from "../logic/launch";
import type { Slot } from "../logic/slots";
import { membersOf } from "../logic/trackEdit";
import type { TrackId, View } from "../types";
import { SceneColumn } from "./SceneColumn";
import { TrackColumn } from "./TrackColumn";

interface Props {
  view: View;
  selected: Slot | null;
  meters: MeterFeed;
  /** デバイスチェーンの欄を開いているトラック。 */
  chain: TrackId | null;
  run: (action: Action) => void;
  select: (at: Slot) => void;
  showChain: (track: TrackId | null) => void;
}

/**
 * トラックとシーンのマス目。キーの効く場所「セッション」(矢印で選択を動かす、Delete でクリップを消す)。
 * マス目の中を押したら、フォーカスはここに来る (WebKit は、押したボタンにフォーカスを移さない)。
 */
export function SessionGrid({ view, selected, meters, chain, run, select, showChain }: Props) {
  const { project } = view;
  return (
    <main className="session" tabIndex={-1} {...keyArea("grid")}>
      <div className="tracks">
        {project.tracks.map((track, ti) => (
          <TrackColumn
            key={track.id}
            track={track}
            scenes={project.scenes}
            number={ti + 1}
            members={membersOf(project.tracks, track)}
            active={activeSlots(view, track)}
            moving={view.playhead.rolling}
            selected={selected}
            meters={meters}
            chained={track.id === chain}
            run={run}
            select={select}
            showChain={showChain}
          />
        ))}
      </div>
      <SceneColumn scenes={project.scenes} master={project.master} meters={meters} run={run} />
    </main>
  );
}
