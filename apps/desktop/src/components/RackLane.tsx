import type { ComponentProps, ReactNode } from "react";
import { LANE_ATTRIBUTE } from "../hooks/useChainDrag";
import { chainRemoveRefusal, duplicateRefusal, stayedText } from "../logic/rackEdit";
import type { Lane } from "../logic/presetTrail";
import { emptyText } from "../logic/racks";
import type { DeviceId, StayedTargets } from "../types";
import { ChainRowHead } from "./ChainRowHead";
import { ChainTools } from "./ChainTools";
import { EffectAdd } from "./EffectAdd";

interface Props extends ComponentProps<typeof ChainRowHead>, Pick<ComponentProps<typeof ChainTools>, "grasp"> {
  /** ドラッグを離すと、このチェーンのいちばんうしろに入るか。 */
  dropLast: boolean;
  /** いちばん新しい編集で複製したとき、もとのチェーンに残ったもの。 */
  stayed: readonly StayedTargets[];
  /** 足したデバイスが、画面に出た。 */
  onAdded: (device: DeviceId) => void;
  /** このチェーンに足す、プリセットの欄を開く。 */
  onPresets: (into: Lane) => void;
  /** デバイス 1 つの行。 */
  card: (device: DeviceId) => ReactNode;
}

/** ラックのチェーン 1 本: 行と、開いていれば、道具と中のデバイス。 */
export function RackLane({ dropLast, stayed, card, grasp, onAdded, onPresets, ...head }: Props) {
  const { host, rack, row, open, work, run } = head;
  const { chain } = row;
  const left = stayedText(stayed, chain);
  return (
    <li className={dropLast ? "drop-into" : undefined} {...{ [LANE_ATTRIBUTE]: chain.id }}>
      <ChainRowHead {...head} />
      {open && (
        <ChainTools
          row={row}
          whyOne={duplicateRefusal(host, rack, chain)}
          whyKept={chainRemoveRefusal(rack, chain)}
          work={work}
          run={run}
          grasp={grasp}
        >
          <EffectAdd
            host={host}
            chain={chain}
            label={row.label}
            run={run}
            onAdded={onAdded}
            onPresets={() => {
              onPresets({ rack: rack.id, chain: chain.id });
            }}
          />
        </ChainTools>
      )}
      {open && left !== "" && <output className="chain-stayed">{left}</output>}
      {open && chain.devices.length === 0 && <p className="device-note">{emptyText(chain)}</p>}
      {open && chain.devices.length > 0 && (
        <ol className="rack-devices">{chain.devices.map((device) => card(device))}</ol>
      )}
    </li>
  );
}
