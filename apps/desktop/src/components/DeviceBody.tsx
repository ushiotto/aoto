import { useTurn, type Grasp } from "../hooks/useTurn";
import type { Action } from "../logic/action";
import { isEq } from "../logic/eqCurve";
import type { AudioStatus, Device, Track } from "../types";
import { EqGraph } from "./EqGraph";
import { ParamRows } from "./ParamRows";

interface Props {
  track: Track;
  device: Device;
  /** 読み上げの名前の頭 (どのトラックの、どのデバイスか)。 */
  prefix: string;
  audio: AudioStatus | null;
  run: (action: Action) => void;
  grasp: Grasp;
}

/** 開いているデバイスのつまみ。EQ は、その上に曲線が出る。 */
export function DeviceBody({ track, device, prefix, audio, run, grasp }: Props) {
  const turning = useTurn(device.id, grasp);
  return (
    <div className="device-body">
      {isEq(device) && <EqGraph device={device} turning={turning} audio={audio} prefix={prefix} run={run} />}
      <ParamRows track={track} device={device} turning={turning} prefix={prefix} run={run} />
    </div>
  );
}
