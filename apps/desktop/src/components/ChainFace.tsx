import { useState } from "react";
import type { AssetActions } from "../hooks/useAssets";
import type { MeterFeed } from "../hooks/useMeters";
import type { Grasp } from "../hooks/useTurn";
import type { Action } from "../logic/action";
import { arrived, insertDevice, KIND_NAMES, kindsFor, openDevice } from "../logic/devices";
import type { AudioStatus, DeviceId, Track, View } from "../types";
import { ChainList } from "./ChainList";

interface Props {
  view: View;
  track: Track;
  audio: AudioStatus | null;
  meters: MeterFeed;
  assets: AssetActions;
  run: (action: Action) => void;
  grasp: Grasp;
}

/** トラックのデバイスチェーン。上から順に、ノートが音源まで、音がその先を通る。つまみを見せるのは 1 つずつ (16 個あっても、見出しは一覧できる)。 */
export function ChainFace({ view, track, audio, meters, assets, run, grasp }: Props) {
  const { devices } = track;
  const groups = kindsFor(track);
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
        track={track}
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
          run(insertDevice(track, kind));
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
