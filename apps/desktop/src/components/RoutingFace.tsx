import { useLanding } from "../hooks/useLanding";
import { useMore } from "../hooks/useMore";
import type { Grasp } from "../hooks/useTurn";
import type { Action } from "../logic/action";
import { groupsAround, labelsOf, neighbourSend, removeSend, sendRemoverOf } from "../logic/routing";
import type { Track, TrackId, View } from "../types";
import { AddSend } from "./AddSend";
import { RouteOutput } from "./RouteOutput";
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
    face.querySelector<HTMLElement>(to === null ? ".chain-add" : sendRemoverOf(track.id, to)),
  );
  const more = useMore<HTMLOListElement>(track.sends.length);
  return (
    <div ref={landing.root} className="routing">
      <RouteOutput view={view} track={track} run={run} />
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
