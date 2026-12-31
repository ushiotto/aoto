import type { Action } from "../logic/action";
import { addRefusal, sendTargets } from "../logic/routeTargets";
import { addSend } from "../logic/routing";
import type { Track, View } from "../types";
import { RouteSelect } from "./RouteSelect";

interface Props {
  view: View;
  track: Track;
  run: (action: Action) => void;
}

/** センドを足す欄。足せるリターンがなく、もう作れもしないなら、そのわけも。 */
export function AddSend({ view, track, run }: Props) {
  const targets = sendTargets(view, track);
  /** リターンを、もう作れない理由。 */
  const full = addRefusal(view, "return");
  return (
    <>
      <RouteSelect
        add
        label="センドを足す"
        value={null}
        first={
          targets.length > 0 ? "＋ センドを足す" : `足せるリターンがない${full === null ? " (+ Return で作る)" : ""}`
        }
        targets={targets}
        onChoose={(to) => {
          if (to !== null) run(addSend(track.id, to));
        }}
      />
      {targets.length === 0 && full !== null && <p className="device-note">{full}</p>}
    </>
  );
}
