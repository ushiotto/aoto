import type { AssetActions } from "../hooks/useAssets";
import { useChainDrag } from "../hooks/useChainDrag";
import { useRemoval } from "../hooks/useRemoval";
import type { Grasp } from "../hooks/useTurn";
import type { Action } from "../logic/action";
import type { AudioStatus, Device, DeviceId, Track, View } from "../types";
import { DeviceCard } from "./DeviceCard";

interface Props {
  view: View;
  track: Track;
  /** つまみを見せているデバイス。 */
  opened: Device | undefined;
  audio: AudioStatus | null;
  assets: AssetActions;
  run: (action: Action) => void;
  grasp: Grasp;
  open: (device: DeviceId) => void;
}

/** チェーンに並ぶデバイス。並べ替えのドラッグと、消す前の確認は、この一覧に 1 つずつ。 */
export function ChainList({ view, track, opened, audio, assets, run, grasp, open }: Props) {
  const { devices } = track;
  const dragging = useChainDrag(devices, run);
  const removal = useRemoval(track, run);
  return (
    <ol ref={removal.list} className={`chain-list${dragging.drag?.before === null ? " drop-last" : ""}`}>
      {devices.map((device, at) => (
        <DeviceCard
          key={device.id}
          view={view}
          track={track}
          device={device}
          number={at + 1}
          open={device === opened}
          audio={audio}
          assets={assets}
          dragging={dragging}
          run={run}
          grasp={grasp}
          removal={removal}
          onOpen={() => {
            open(device.id);
          }}
        />
      ))}
    </ol>
  );
}
