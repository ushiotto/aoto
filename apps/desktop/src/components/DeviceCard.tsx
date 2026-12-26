import type { ComponentProps, ReactNode } from "react";
import type { ChainDragging } from "../hooks/useChainDrag";
import type { Removal } from "../hooks/useRemoval";
import { nameOf } from "../logic/devices";
import { keyOwner } from "../logic/keyFocus";
import { DeviceBody } from "./DeviceBody";
import { DeviceHead } from "./DeviceHead";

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
}

/** チェーンのデバイス 1 つ: 見出し (並べ替え・開く・バイパス・消す) と、開いていればつまみ。 */
export function DeviceCard(props: Props) {
  const { track, device, number, open, readings, dragging, run, removal, onOpen } = props;
  const { drag } = dragging;
  const prefix = nameOf(track, device);
  const states = [
    "device",
    open ? "open" : "",
    device.bypassed ? "bypassed" : "",
    drag?.device === device.id ? "dragging" : "",
    drag?.before === device.id ? "drop-before" : "",
  ];
  return (
    <li className={states.filter(Boolean).join(" ")} {...keyOwner(device.id)}>
      <DeviceHead
        device={device}
        prefix={prefix}
        number={number}
        open={open}
        dragging={dragging}
        run={run}
        onOpen={onOpen}
        removal={removal}
      />
      {readings}
      {open && <DeviceBody {...props} prefix={prefix} />}
    </li>
  );
}
