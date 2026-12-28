import type { ComponentProps } from "react";
import { useChainList } from "../hooks/useChainList";
import type { MeterFeed } from "../hooks/useMeters";
import { landsAt } from "../logic/chainDrag";
import { nameOf } from "../logic/devices";
import { linesOf } from "../logic/racks";
import type { Device, DeviceId } from "../types";
import { DeviceCard } from "./DeviceCard";
import { DeviceReadings } from "./DeviceReadings";
import { RackCard } from "./RackCard";

type Shared = "view" | "host" | "audio" | "assets" | "run" | "grasp";
interface Props extends Pick<ComponentProps<typeof DeviceCard>, Shared> {
  /** つまみを見せているデバイス。 */
  opened: Device | undefined;
  meters: MeterFeed;
  open: (device: DeviceId) => void;
  /** そのデバイスのプリセットの欄を開く。 */
  presets: (device: Device) => void;
}

/** チェーンに並ぶデバイスとラック。並べ替えのドラッグと、消す前の確認は、この一覧に 1 つずつ。 */
export function ChainList({ view, host, opened, audio, meters, assets, run, grasp, open, presets }: Props) {
  const { devices } = host;
  const { removal, guest, welcome, following, dragging } = useChainList(host, run);
  const { drag } = dragging;
  const card = (device: Device) => (
    <DeviceCard
      key={device.id}
      view={view}
      host={host}
      device={device}
      number={devices.indexOf(device) + 1}
      open={device === opened}
      audio={audio}
      readings={<DeviceReadings device={device} prefix={nameOf(host, device)} audio={audio} meters={meters} />}
      assets={assets}
      dragging={dragging}
      run={run}
      grasp={grasp}
      removal={removal}
      onOpen={() => {
        open(device.id);
      }}
      onPresets={() => {
        presets(device);
      }}
    />
  );
  return (
    <ol ref={removal.list} className={`chain-list${landsAt(drag, null, null) ? " drop-last" : ""}`} {...following}>
      {linesOf(host).map((line) =>
        line.rack === null ? (
          card(line.device)
        ) : (
          <RackCard
            key={`rack ${line.rack.id}`}
            host={host}
            line={line}
            opened={opened?.id}
            drag={drag}
            guest={guest}
            onAdded={(id) => {
              open(id);
              welcome(id);
            }}
            run={run}
            grasp={grasp}
            land={removal.land}
            card={(id) => {
              const own = devices.find((device) => device.id === id);
              return own === undefined ? null : card(own);
            }}
          />
        ),
      )}
    </ol>
  );
}
