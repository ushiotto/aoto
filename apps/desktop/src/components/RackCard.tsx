import type { ComponentProps } from "react";
import { useRackFold } from "../hooks/useRackFold";
import { useRackWork } from "../hooks/useRackWork";
import { landsAt, type ChainDrag } from "../logic/chainDrag";
import { rackRefusal } from "../logic/rackMoves";
import { chainRows, type RackLine, type Spot } from "../logic/racks";
import type { ChainHost } from "../logic/host";
import type { DeviceId } from "../types";
import { RackHead } from "./RackHead";
import { RackLane } from "./RackLane";

interface Props extends Pick<ComponentProps<typeof RackLane>, "run" | "grasp" | "card" | "onAdded" | "onPresets"> {
  host: ChainHost;
  line: RackLine;
  /** つまみの開いているデバイス。 */
  opened: DeviceId | undefined;
  drag: ChainDrag | null;
  /** 入ってきたデバイス。 */
  guest: Parameters<typeof useRackFold>[2];
  /** はじめに開いておくチェーン。 */
  lane: Parameters<typeof useRackFold>[3];
  /** フォーカスを、欄の中のほかの行に置く。 */
  land: (at: Spot | null) => void;
}

/** ラック 1 つ: 囲みの中に、チェーンの行が縦に並び、開いている 1 本だけが、道具と中のデバイスを見せる。 */
export function RackCard({ host, line, opened, drag, guest, lane: first, land, ...lane }: Props) {
  const { rack, number, lead } = line;
  const { open, toggle, show } = useRackFold(rack, opened, guest, first);
  const work = useRackWork(host, line, lane.run, { land, show });
  return (
    <li ref={work.root} className={`rack${landsAt(drag, null, lead) ? " drop-before" : ""}`} data-lead={lead}>
      <RackHead host={host} line={line} work={work} refusal={drag && rackRefusal(host, drag.device, rack)} />
      <ol className="rack-chains" aria-label={`${host.name} ラック ${number} のチェーン`}>
        {chainRows(host, number, rack).map(({ chain, ...rest }) => (
          <RackLane
            key={chain.id}
            host={host}
            rack={rack}
            row={{ chain, ...rest }}
            open={chain.id === open}
            onToggle={() => {
              toggle(chain.id);
            }}
            work={work}
            dropLast={landsAt(drag, chain.id, null)}
            {...lane}
          />
        ))}
      </ol>
    </li>
  );
}
