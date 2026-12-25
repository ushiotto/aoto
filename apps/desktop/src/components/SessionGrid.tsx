import type { Action } from "../logic/action";
import { keyArea } from "../logic/keyFocus";
import { playingClip, type Slot } from "../logic/slots";
import type { View } from "../types";
import { SceneColumn } from "./SceneColumn";
import { TrackColumn } from "./TrackColumn";

interface Props {
  view: View;
  selected: Slot | null;
  run: (action: Action) => void;
  select: (at: Slot) => void;
}

/**
 * トラックとシーンのマス目。キーの効く場所「セッション」(矢印で選択を動かす、Delete でクリップを消す)。
 * マス目の中を押したら、フォーカスはここに来る (WebKit は、押したボタンにフォーカスを移さない)。
 */
export function SessionGrid({ view, selected, run, select }: Props) {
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
            playing={playingClip(view.runtime, track)}
            selected={selected}
            run={run}
            select={select}
          />
        ))}
      </div>
      <SceneColumn scenes={project.scenes} run={run} />
    </main>
  );
}
