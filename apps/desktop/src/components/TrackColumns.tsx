import type { ComponentProps } from "react";
import type { Way } from "../hooks/useOnWay";
import { useTrackWork } from "../hooks/useTrackWork";
import { activeSlots } from "../logic/launch";
import { flowOf } from "../logic/routing";
import type { HostId, PanelFace } from "../logic/session";
import type { TrackOrder } from "../logic/trackDrag";
import { TrackColumn } from "./TrackColumn";
import { TrackHead } from "./TrackHead";

interface Props extends Pick<
  ComponentProps<typeof TrackColumn>,
  "view" | "meters" | "selected" | "carrying" | "folded" | "run" | "select" | "showChain"
> {
  /** 描いているトラックの並び。 */
  way: Way<TrackOrder>;
  /** 右の欄を開いているトラック (かマスター) と、その面。閉じていれば null。 */
  host: HostId | null;
  face: PanelFace | null;
}

/** トラックの列を並べたもの。 */
export function TrackColumns({ view, way, host, face, ...rest }: Props) {
  const { tracks, scenes } = view.project;
  const { root, work } = useTrackWork(view.project, way, rest.run);
  return (
    <div ref={root} className="tracks">
      {tracks.map((track, ti) => {
        const flow = flowOf(tracks, track);
        return (
          <TrackColumn
            key={track.id}
            {...rest}
            view={view}
            track={track}
            scenes={scenes}
            active={activeSlots(view, track)}
            moving={view.playhead.rolling}
            face={track.id === host ? face : null}
            flow={flow}
            column={work.columnOf(track.id)}
            head={
              <TrackHead
                key={track.name}
                track={track}
                number={ti + 1}
                inside={flow.inside}
                work={work}
                run={rest.run}
              />
            }
          />
        );
      })}
    </div>
  );
}
