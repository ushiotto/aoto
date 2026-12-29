import type { ComponentProps, ReactNode } from "react";
import type { ChainDragging } from "../hooks/useChainDrag";
import type { Removal } from "../hooks/useRemoval";
import { carries, landsAt } from "../logic/chainDrag";
import { nameOf } from "../logic/devices";
import { keyOwner } from "../logic/keyFocus";
import { homeOf, takesRack } from "../logic/racks";
import { DeviceBody } from "./DeviceBody";
import { DeviceHead } from "./DeviceHead";
import { GroupButton } from "./GroupButton";

interface Props extends Omit<ComponentProps<typeof DeviceBody>, "prefix"> {
  /** 表示する番号 (1 始まり。CLI の `device` と同じ)。対象を指すのには使わない (ID で指す)。 */
  number: number;
  open: boolean;
  /** 見出しの下に、いつも出す数値。 */
  readings: ReactNode;
  dragging: ChainDragging;
  removal: Removal;
  /** つまみを開く。 */
  onOpen: () => void;
  /** プリセットの欄を開く。 */
  onPresets: () => void;
}

/** チェーンのデバイス 1 つ: 見出し (並べ替え・開く・バイパス・消す) と、開いていればつまみ。 */
export function DeviceCard(props: Props) {
  const { host, device, number, open, readings, dragging, run, removal, onOpen, onPresets } = props;
  const { drag } = dragging;
  const prefix = nameOf(host, device);
  const home = homeOf(host, device.id)?.chain.id ?? null;
  const states = [
    "device",
    open ? "open" : "",
    device.bypassed ? "bypassed" : "",
    carries(drag, device) ? "dragging" : "",
    landsAt(drag, home, device.id) ? "drop-before" : "",
  ];
  return (
    <li className={states.filter(Boolean).join(" ")} {...keyOwner(device.id)}>
      <DeviceHead
        device={device}
        prefix={prefix}
        number={number}
        open={open}
        withRack={takesRack(host, device.id)}
        dragging={dragging}
        run={run}
        onOpen={onOpen}
        onPresets={onPresets}
        removal={removal}
      >
        <GroupButton host={host} device={device} run={run} removal={removal} />
      </DeviceHead>
      {readings}
      {open && <DeviceBody {...props} prefix={prefix} />}
    </li>
  );
}
