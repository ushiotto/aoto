import type { ComponentProps } from "react";
import { useTurnOf, type Grasp } from "../hooks/useTurn";
import type { Action } from "../logic/action";
import { isEq, rowsOf, setParam, type ChainHost } from "../logic/devices";
import { paramTarget } from "../logic/mapTargets";
import type { AudioStatus, Device, View } from "../types";
import { EqGraph } from "./EqGraph";
import { KeyRow } from "./KeyRow";
import { ParamRows } from "./ParamRows";
import { SourceFace } from "./SourceFace";

interface Props extends Pick<ComponentProps<typeof SourceFace>, "assets" | "hear"> {
  view: View;
  host: ChainHost;
  device: Device;
  /** 読み上げの名前の頭 (どのトラックの、どのデバイスか)。 */
  prefix: string;
  audio: AudioStatus | null;
  run: (action: Action) => void;
  grasp: Grasp;
}

/** 開いているデバイスのつまみ。その上に、EQ は曲線、コンプレッサーは鍵を選ぶ欄、サンプラーは選んだ音と波形、ドラムはパッドが出る。 */
export function DeviceBody({ view, host, device, prefix, audio, assets, hear, run, grasp }: Props) {
  const turning = useTurnOf(view.project, device.id, grasp);
  const track = view.project.tracks.find(({ id }) => id === host.id);
  return (
    <div className="device-body">
      {isEq(device) && <EqGraph device={device} turning={turning} audio={audio} prefix={prefix} run={run} />}
      {device.kind === "compressor" && (
        <KeyRow view={view} host={host} device={device.id} source={device.key} prefix={prefix} run={run} />
      )}
      {device.kind === "instrument" && track && (
        <SourceFace
          view={view}
          track={track}
          source={device}
          assets={assets}
          hear={hear}
          turning={turning}
          prefix={prefix}
          run={run}
          grasp={grasp}
        />
      )}
      <ParamRows
        owner={{
          home: device,
          set: (param, value) => setParam(host, device, param, value),
          target: (param) => paramTarget(host, device, param),
        }}
        rows={rowsOf(device)}
        turning={turning}
        prefix={prefix}
        run={run}
      />
    </div>
  );
}
