import { useLanding } from "../hooks/useLanding";
import { useMore } from "../hooks/useMore";
import type { Grasp } from "../hooks/useTurn";
import type { Action } from "../logic/action";
import { OWNER_ATTRIBUTE } from "../logic/keyFocus";
import { sendKey } from "../logic/owner";
import { outputTargets } from "../logic/routeTargets";
import { groupsAround, labelsOf, neighbourSend, removeSend, setOutput } from "../logic/routing";
import type { Track, TrackId, View } from "../types";
import { AddSend } from "./AddSend";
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
      <AddSend view={view} track={track} run={run} />
    </div>
  );
}
