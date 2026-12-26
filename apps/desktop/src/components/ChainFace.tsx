import { useState } from "react";
import type { AssetActions } from "../hooks/useAssets";
import type { MeterFeed } from "../hooks/useMeters";
import type { Grasp } from "../hooks/useTurn";
import type { Action } from "../logic/action";
import { arrived, insertDevice, KIND_NAMES, kindsFor, openDevice } from "../logic/devices";
import type { ChainHost } from "../logic/host";
import type { AudioStatus, DeviceId, View } from "../types";
import { ChainList } from "./ChainList";

interface Props {
  view: View;
  host: ChainHost;
  audio: AudioStatus | null;
  meters: MeterFeed;
  assets: AssetActions;
  run: (action: Action) => void;
  grasp: Grasp;
}

/**
 * トラックかマスターのデバイスチェーン。上から順に、ノートが音源まで、音がその先を通る。つまみを見せるのは 1 つずつ (16 個あっても、見出しは
 * 一覧できる)。
 */
export function ChainFace({ view, host, audio, meters, assets, run, grasp }: Props) {
  const { devices } = host;
  const groups = kindsFor(host);
  const [chosen, setChosen] = useState<DeviceId | null>(null);
  /** デバイスを足すと頼んだとき、もうあったもの。現れたら、それを開く。 */
  const [before, setBefore] = useState<readonly DeviceId[] | null>(null);
  const added = before === null ? undefined : arrived(before, devices);
  if (added !== undefined) {
    setChosen(added.id);
    setBefore(null);
  }
  return (
    <>
      <ChainList
        view={view}
        host={host}
        opened={openDevice(devices, chosen)}
        audio={audio}
        meters={meters}
        assets={assets}
        run={run}
        grasp={grasp}
        open={setChosen}
      />
      <select
        className="route-target chain-add"
        aria-label="デバイスを足す"
        value=""
        onChange={(e) => {
          const kind = groups.flatMap(({ kinds }) => kinds).find((candidate) => candidate === e.target.value);
          if (kind === undefined) return;
          setBefore(devices.map((device) => device.id));
          run(insertDevice(host, kind));
        }}
      >
        <option value="">＋ デバイスを足す</option>
        {groups.map(({ label, kinds }) => (
          <optgroup key={label} label={label}>
            {kinds.map((kind) => (
              <option key={kind} value={kind}>
                {KIND_NAMES[kind]}
              </option>
            ))}
          </optgroup>
        ))}
      </select>
    </>
  );
}
