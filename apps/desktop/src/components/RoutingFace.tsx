import { useLanding } from "../hooks/useLanding";
import { useMore } from "../hooks/useMore";
import type { Grasp } from "../hooks/useTurn";
import type { Action } from "../logic/action";
import { OWNER_ATTRIBUTE } from "../logic/keyFocus";
import { sendKey } from "../logic/knobs";
import {
  addRefusal,
  addSend,
  groupsAround,
  labelsOf,
  neighbourSend,
  outputTargets,
  removeSend,
  sendTargets,
  setOutput,
} from "../logic/routing";
import type { Track, TrackId, View } from "../types";
import { RouteSelect } from "./RouteSelect";
import { SendRow } from "./SendRow";

interface Props {
  view: View;
  track: Track;
  run: (action: Action) => void;
  grasp: Grasp;
}

/** トラックの音の行き先: 出力 (マスターかグループ) と、リターンへのセンド。 */
export function RoutingFace({ view, track, run, grasp }: Props) {
  const { tracks } = view.project;
  const labels = labelsOf(tracks);
  const around = groupsAround(tracks, track).map(({ id, name }) => labels.get(id) ?? name);
  const targets = sendTargets(view, track);
  /** リターンを、もう作れない理由。 */
  const full = addRefusal(view, "return");
  const landing = useLanding<HTMLDivElement, TrackId>((face, to) =>
    face.querySelector<HTMLElement>(
      to === null ? ".chain-add" : `li[${OWNER_ATTRIBUTE}="${sendKey(track.id, to)}"] .send-remove`,
    ),
  );
  const more = useMore<HTMLOListElement>(track.sends.length);
  return (
    <div ref={landing.root} className="routing">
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
      {around.length > 1 && <p className="device-note">{around.join(" → ")} → Master</p>}
      <span className="dim">Sends · {track.sends.length}</span>
      <ol {...more} className="chain-list" aria-label={`${track.name} のセンド`}>
        {track.sends.map((send) => (
          <SendRow
            key={send.to}
            track={track}
            send={send}
            to={labels.get(send.to) ?? ""}
            run={run}
            grasp={grasp}
            remove={() => {
              landing.land(neighbourSend(track, send.to));
              run(removeSend(track.id, send.to));
            }}
          />
        ))}
      </ol>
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
    </div>
  );
}
