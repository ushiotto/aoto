import type { ComponentProps } from "react";
import type { ChainDragging } from "../hooks/useChainDrag";
import { useRackFold } from "../hooks/useRackFold";
import { useRackWork } from "../hooks/useRackWork";
import { carries, landsAt, refusedBy } from "../logic/chainDrag";
import { chainRows, type RackLine, type Spot } from "../logic/racks";
import type { ChainHost } from "../logic/host";
import { RackHead } from "./RackHead";
import { RackLane } from "./RackLane";
import { RackMacros } from "./RackMacros";

interface Props extends Pick<
  ComponentProps<typeof RackLane>,
  "run" | "grasp" | "card" | "stayed" | "onAdded" | "onPresets"
> {
  host: ChainHost;
  line: RackLine;
  /** つまみの開いているデバイス。 */
  opened: RackLine["lead"] | undefined;
  dragging: ChainDragging;
  /** いちばん新しい編集で、マクロが失った先。 */
  dropped: ComponentProps<typeof RackMacros>["dropped"];
  /** 入ってきたデバイス。 */
  guest: Parameters<typeof useRackFold>[2];
  /** はじめに開いておくチェーン。 */
  lane: Parameters<typeof useRackFold>[3];
  /** ラックまるごとの、プリセットの欄を開く。 */
  onRackPresets: (rack: RackLine["rack"]["id"]) => void;
  /** フォーカスを、欄の中のほかの行に置く。 */
  land: (at: Spot | null) => void;
}

/** ラック 1 つ: 囲みの中に、マクロのつまみと、その下にチェーンの行が縦に並び、開いている 1 本だけが、道具と中のデバイスを見せる。 */
export function RackCard({
  host,
  line,
  opened,
  dragging,
  dropped,
  guest,
  lane: first,
  land,
  onRackPresets,
  ...lane
}: Props) {
  const { rack, number, lead } = line;
  const { drag } = dragging;
  const { open, toggle, show } = useRackFold(rack, opened, guest, first);
  const work = useRackWork(host, line, lane.run, { land, show });
  return (
    <li
      ref={work.root}
      className={`rack${carries(drag, rack) ? " dragging" : ""}${landsAt(drag, null, lead) ? " drop-before" : ""}`}
      data-lead={lead}
      data-rack={rack.id}
    >
      <RackHead
        host={host}
        line={line}
        work={work}
        dragging={dragging}
        refusal={refusedBy(host, drag, rack)}
        onPresets={() => {
          onRackPresets(rack.id);
        }}
      />
      <RackMacros host={host} line={line} work={work.macros} dropped={dropped} run={lane.run} grasp={lane.grasp} />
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
