import type { AssetActions } from "../hooks/useAssets";
import { useTurn, type Grasp } from "../hooks/useTurn";
import type { Action } from "../logic/action";
import { isEq } from "../logic/eqCurve";
import { samplerIn } from "../logic/sampler";
import type { AudioStatus, Device, Track, View } from "../types";
import { EqGraph } from "./EqGraph";
import { KeyRow } from "./KeyRow";
import { ParamRows } from "./ParamRows";
import { SamplerFace } from "./SamplerFace";

interface Props {
  view: View;
  track: Track;
  device: Device;
  /** 読み上げの名前の頭 (どのトラックの、どのデバイスか)。 */
  prefix: string;
  audio: AudioStatus | null;
  assets: AssetActions;
  run: (action: Action) => void;
  grasp: Grasp;
}

/** 開いているデバイスのつまみ。その上に、EQ は曲線、コンプレッサーは鍵を選ぶ欄、サンプラーは選んだ音と波形が出る。 */
export function DeviceBody({ view, track, device, prefix, audio, assets, run, grasp }: Props) {
  const turning = useTurn(device.id, grasp);
  const sampler = samplerIn(device);
  return (
    <div className="device-body">
      {isEq(device) && <EqGraph device={device} turning={turning} audio={audio} prefix={prefix} run={run} />}
      {device.kind === "compressor" && (
        <KeyRow view={view} track={track} device={device.id} source={device.key} prefix={prefix} run={run} />
      )}
      {sampler !== null && (
        <SamplerFace
          view={view}
          track={track}
          sampler={sampler}
          assets={assets}
          turning={turning}
          prefix={prefix}
          run={run}
        />
      )}
      <ParamRows track={track} device={device} turning={turning} prefix={prefix} run={run} />
    </div>
  );
}
