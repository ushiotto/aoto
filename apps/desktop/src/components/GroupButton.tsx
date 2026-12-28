import type { Removal } from "../hooks/useRemoval";
import type { Action } from "../logic/action";
import { nameOf } from "../logic/devices";
import type { ChainHost } from "../logic/host";
import { canGroup, groupDevice, groupRefusal } from "../logic/rackEdit";
import type { Device } from "../types";
import { WhyButton } from "./WhyButton";

interface Props {
  host: ChainHost;
  device: Device;
  run: (action: Action) => void;
  removal: Removal;
}

/** エフェクト 1 つを、ラックにするボタン。ラックの中と、音源・ノートのデバイスには出ない。 */
export function GroupButton({ host, device, run, removal }: Props) {
  if (!canGroup(host, device)) return null;
  return (
    <WhyButton
      operation="rack_group"
      className="device-group"
      aria-label={`${nameOf(host, device)} をラックにする`}
      title="ラック (並列のチェーン) にする。音は変わらない"
      why={groupRefusal(host, device)}
      onClick={() => {
        // ラックに入ると、行は作り直されるので、通ってからフォーカスを置く。
        run({
          alone: groupDevice(host, device),
          passed: () => {
            removal.land({ device: device.id });
          },
        });
      }}
    >
      Rack
    </WhyButton>
  );
}
