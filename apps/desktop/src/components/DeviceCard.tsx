import type { ChainDragging } from "../hooks/useChainDrag";
import type { Removal } from "../hooks/useRemoval";
import type { Grasp } from "../hooks/useTurn";
import type { Action } from "../logic/action";
import { KIND_NAMES, latencyText } from "../logic/devices";
import { curveRate } from "../logic/eqCurve";
import { keyDevice } from "../logic/keyFocus";
import type { AudioStatus, Device, Track } from "../types";
import { DeviceBody } from "./DeviceBody";
import { DeviceHead } from "./DeviceHead";

interface Props {
  track: Track;
  device: Device;
  /** 表示する番号 (1 始まり。CLI の `device` と同じ)。対象を指すのには使わない (ID で指す)。 */
  number: number;
  open: boolean;
  audio: AudioStatus | null;
  dragging: ChainDragging;
  run: (action: Action) => void;
  grasp: Grasp;
  removal: Removal;
  /** つまみを開く。 */
  onOpen: () => void;
}

/** チェーンのデバイス 1 つ: 見出し (並べ替え・開く・バイパス・消す) と、開いていればつまみ。 */
export function DeviceCard({ track, device, number, open, audio, dragging, run, grasp, removal, onOpen }: Props) {
  const { drag } = dragging;
  const prefix = `${track.name} ${number} ${KIND_NAMES[device.kind]}`;
  const latency = latencyText(device.kind, curveRate(audio).rate);
  const states = [
    "device",
    open ? "open" : "",
    device.bypassed ? "bypassed" : "",
    drag?.device === device.id ? "dragging" : "",
    drag?.before === device.id ? "drop-before" : "",
  ];
  return (
    <li className={states.filter(Boolean).join(" ")} {...keyDevice(device.id)}>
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
      {latency !== null && (
        <p className="device-note" title="このデバイスを通すと、音がこれだけ遅れる (バイパスしても同じ)">
          {latency}
        </p>
      )}
      {open && <DeviceBody track={track} device={device} prefix={prefix} audio={audio} run={run} grasp={grasp} />}
    </li>
  );
}
