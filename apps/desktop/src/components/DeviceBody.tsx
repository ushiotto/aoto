import { useTurn, type Grasp } from "../hooks/useTurn";
import type { Action } from "../logic/action";
import { isEq } from "../logic/eqCurve";
import type { AudioStatus, Device, Track, View } from "../types";
import { EqGraph } from "./EqGraph";
import { KeyRow } from "./KeyRow";
import { ParamRows } from "./ParamRows";

interface Props {
  view: View;
  track: Track;
  device: Device;
  /** 読み上げの名前の頭 (どのトラックの、どのデバイスか)。 */
  prefix: string;
  audio: AudioStatus | null;
  run: (action: Action) => void;
  grasp: Grasp;
}

/** 開いているデバイスのつまみ。EQ は曲線、コンプレッサーは鍵を選ぶ欄が、その上に出る。 */
export function DeviceBody({ view, track, device, prefix, audio, run, grasp }: Props) {
  const turning = useTurn(device.id, grasp);
  return (
    <div className="device-body">
      {isEq(device) && <EqGraph device={device} turning={turning} audio={audio} prefix={prefix} run={run} />}
      {device.kind === "compressor" && (
        <KeyRow view={view} track={track} device={device.id} source={device.key} prefix={prefix} run={run} />
      )}
      <ParamRows track={track} device={device} turning={turning} prefix={prefix} run={run} />
    </div>
  );
}
