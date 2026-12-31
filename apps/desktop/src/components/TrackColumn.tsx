import type { ComponentProps, ReactNode } from "react";
import type { Flow } from "../logic/routing";
import type { PanelFace, Slot } from "../logic/session";
import type { Carrying } from "../hooks/useCarrying";
import type { MeterFeed } from "../hooks/useMeters";
import type { Scene, SlotState, Track, TrackId, View } from "../types";
import { RouteRow } from "./RouteRow";
import { Slots } from "./Slots";
import { TrackStrip } from "./TrackStrip";
import type { Action } from "../logic/action";

interface Props {
  view: View;
  track: Track;
  scenes: Scene[];
  /** このトラックの、止まっていないスロット */
  active: SlotState[];
  /** 曲が動いているか。止まっているあいだは、待っているスロットを点滅させない */
  moving: boolean;
  selected: Slot | null;
  carrying: Carrying;
  meters: MeterFeed;
  /** 音作りのつまみを、たたんでいるか。 */
  folded: boolean;
  /** 右の欄がこのトラックのものなら、その面。違えば null。 */
  face: PanelFace | null;
  /** 音の行き先と、ここへ来る音。 */
  flow: Flow;
  /** 見出し。 */
  head: ReactNode;
  /** 列そのものに付けるもの (src/hooks/useTrackWork.ts の `columnOf`)。 */
  column: ComponentProps<"section">;
  run: (action: Action) => void;
  select: (at: Slot) => void;
  showChain: (track: TrackId | null, face?: PanelFace) => void;
}

/** 1 トラックの列: 名前、音の行き先、クリップのスロット (リターンとグループなら、ここへ来る音)、音作り、ミキサー。 */
export function TrackColumn(props: Props) {
  const { view, track, scenes, active, moving, selected, carrying, meters, folded, face, flow } = props;
  const { run, select, showChain, head, column } = props;
  const toggle = (which: PanelFace) => {
    showChain(face === which ? null : track.id, which);
  };
  const off = track.strip.off || flow.offBy !== null;
  return (
    <section {...column} className={`${column.className ?? ""}${off ? " off" : ""}`}>
      {head}
      {flow.route && (
        <RouteRow
          name={track.name}
          route={flow.route}
          open={face === "routing"}
          toggle={() => {
            toggle("routing");
          }}
        />
      )}
      <Slots
        view={view}
        track={track}
        scenes={scenes}
        feeds={flow.feeds}
        active={active}
        moving={moving}
        selected={selected}
        carrying={carrying}
        run={run}
        select={select}
      />
      <TrackStrip
        track={track}
        meters={meters}
        offBy={flow.offBy}
        folded={folded}
        chained={face === "devices"}
        run={run}
        toggleChain={() => {
          toggle("devices");
        }}
      />
    </section>
  );
}
