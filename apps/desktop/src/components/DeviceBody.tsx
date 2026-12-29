import type { AssetActions } from "../hooks/useAssets";
import { useTurnOf, type Grasp } from "../hooks/useTurn";
import type { Action } from "../logic/action";
import { isEq, type ChainHost } from "../logic/devices";
import { drumsNote, samplerIn } from "../logic/sampler";
import type { AudioStatus, Device, View } from "../types";
import { EqGraph } from "./EqGraph";
import { KeyRow } from "./KeyRow";
import { ParamRows } from "./ParamRows";
import { SamplerFace } from "./SamplerFace";

interface Props {
  view: View;
  host: ChainHost;
  device: Device;
  /** 読み上げの名前の頭 (どのトラックの、どのデバイスか)。 */
  prefix: string;
  audio: AudioStatus | null;
  assets: AssetActions;
  run: (action: Action) => void;
  grasp: Grasp;
}

/** 開いているデバイスのつまみ。その上に、EQ は曲線、コンプレッサーは鍵を選ぶ欄、サンプラーは選んだ音と波形が出る。 */
export function DeviceBody({ view, host, device, prefix, audio, assets, run, grasp }: Props) {
  const turning = useTurnOf(view.project, device.id, grasp);
  const sampler = samplerIn(device);
  const track = view.project.tracks.find(({ id }) => id === host.id);
  const drums = drumsNote(device, track?.pads);
  return (
    <div className="device-body">
      {isEq(device) && <EqGraph device={device} turning={turning} audio={audio} prefix={prefix} run={run} />}
      {device.kind === "compressor" && (
        <KeyRow view={view} host={host} device={device.id} source={device.key} prefix={prefix} run={run} />
      )}
      {sampler !== null && track && (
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
      {drums !== null && <p className="wave-note">{drums}</p>}
      <ParamRows host={host} device={device} turning={turning} prefix={prefix} run={run} />
    </div>
  );
}
