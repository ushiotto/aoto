import type { Action } from "../logic/action";
import { outputTargets } from "../logic/routeTargets";
import { setOutput } from "../logic/routing";
import type { Track, View } from "../types";
import { RouteSelect } from "./RouteSelect";

interface Props {
  view: View;
  track: Track;
  run: (action: Action) => void;
}

/** トラックの出力を選ぶ欄: マスターか、グループ。 */
export function RouteOutput({ view, track, run }: Props) {
  return (
    <div className="route-output">
      <span className="dim">Output</span>
      <RouteSelect
        label={`${track.name} の出力`}
        value={track.output}
        first="Master"
        targets={outputTargets(view, track)}
        onChoose={(group) => {
          run(setOutput(track.id, group));
        }}
      />
    </div>
  );
}
