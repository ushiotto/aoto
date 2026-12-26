import type { Flow } from "../logic/routing";
import type { PanelFace, Slot } from "../logic/session";
import type { Carrying } from "../hooks/useCarrying";
import type { MeterFeed } from "../hooks/useMeters";
import type { Scene, SlotState, Track, TrackId, View } from "../types";
import { RouteRow } from "./RouteRow";
import { Slots } from "./Slots";
import { TrackHead } from "./TrackHead";
import { TrackStrip } from "./TrackStrip";
import type { Action } from "../logic/action";

interface Props {
  view: View;
  track: Track;
  scenes: Scene[];
  /** 表示するトラック番号 (1 始まり)。対象を指すのには使わない (ID で指す)。 */
  number: number;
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
  run: (action: Action) => void;
  select: (at: Slot) => void;
  showChain: (track: TrackId | null, face?: PanelFace) => void;
}

/** 1 トラックの列: 名前、音の行き先、クリップのスロット (リターンとグループなら、ここへ来る音)、音作り、ミキサー。 */
export function TrackColumn(props: Props) {
  const { view, track, scenes, number, active, moving, selected, carrying, meters, folded, face, flow } = props;
  const { run, select, showChain } = props;
  const toggle = (which: PanelFace) => {
    showChain(face === which ? null : track.id, which);
  };
  return (
    <section className="column">
      <TrackHead key={track.name} track={track} number={number} inside={flow.inside} run={run} />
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
