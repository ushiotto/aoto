import type { ComponentProps, ReactNode } from "react";
import { chainRemoveRefusal } from "../logic/rackEdit";
import { emptyText } from "../logic/racks";
import type { DeviceId } from "../types";
import { ChainRowHead } from "./ChainRowHead";
import { ChainTools } from "./ChainTools";

interface Props extends ComponentProps<typeof ChainRowHead>, Pick<ComponentProps<typeof ChainTools>, "grasp"> {
  /** ドラッグを離すと、このチェーンのいちばんうしろに入るか。 */
  dropLast: boolean;
  /** デバイス 1 つの行。 */
  card: (device: DeviceId) => ReactNode;
}

/** ラックのチェーン 1 本: 行と、開いていれば、道具と中のデバイス。 */
export function RackLane({ dropLast, card, grasp, ...head }: Props) {
  const { rack, row, open, work, run } = head;
  const { chain } = row;
  return (
    <li>
      <ChainRowHead {...head} />
      {open && <ChainTools row={row} whyKept={chainRemoveRefusal(rack, chain)} work={work} run={run} grasp={grasp} />}
      {open && chain.devices.length === 0 && <p className="device-note">{emptyText(chain)}</p>}
      {open && chain.devices.length > 0 && (
        <ol className={`rack-devices${dropLast ? " drop-last" : ""}`}>{chain.devices.map((device) => card(device))}</ol>
      )}
    </li>
  );
}
