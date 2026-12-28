import type { ComponentProps } from "react";
import { useRackFold } from "../hooks/useRackFold";
import { useRackWork } from "../hooks/useRackWork";
import { dropIn, type ChainDrag } from "../logic/chainDrag";
import { chainRows, type RackLine, type Spot } from "../logic/racks";
import type { ChainHost } from "../logic/host";
import type { DeviceId } from "../types";
import { RackHead } from "./RackHead";
import { RackLane } from "./RackLane";

interface Props extends Pick<ComponentProps<typeof RackLane>, "run" | "grasp" | "card"> {
  host: ChainHost;
  line: RackLine;
  /** つまみの開いているデバイス。 */
  opened: DeviceId | undefined;
  drag: ChainDrag | null;
  /** フォーカスを、欄の中のほかの行に置く。 */
  land: (at: Spot | null) => void;
}

/** ラック 1 つ: 囲みの中に、チェーンの行が縦に並び、開いている 1 本だけが、道具と中のデバイスを見せる。 */
export function RackCard({ host, line, opened, drag, land, ...lane }: Props) {
  const { rack, number, lead } = line;
  const { open, toggle, show } = useRackFold(rack, opened);
  const work = useRackWork(host, line, lane.run, { land, show });
  const drop = dropIn(drag, lead);
  return (
    <li ref={work.root} className={`rack${drop === "before" ? " drop-before" : ""}`} data-lead={lead}>
      <RackHead host={host} line={line} work={work} />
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
            dropLast={drop === chain.id}
            {...lane}
          />
        ))}
      </ol>
    </li>
  );
}
