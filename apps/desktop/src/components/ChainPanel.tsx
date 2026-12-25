import { useState } from "react";
import { type MeterFeed, useMeter } from "../hooks/useMeters";
import type { Grasp } from "../hooks/useTurn";
import type { Action } from "../logic/action";
import { arrived, EFFECT_KINDS, insertDevice, KIND_NAMES, openDevice } from "../logic/devices";
import { keyArea } from "../logic/keyFocus";
import type { AudioStatus, DeviceId, Track } from "../types";
import { ChainList } from "./ChainList";
import { OpButton } from "./OpButton";

interface Props {
  track: Track;
  audio: AudioStatus | null;
  meters: MeterFeed;
  run: (action: Action) => void;
  grasp: Grasp;
  close: () => void;
}

/**
 * トラックのデバイスチェーンの欄。上から順に音が通る。つまみを見せるのは 1 つずつ (16 個あっても、見出しは一覧できる)。
 * 画面の右に置く: 窓が低いとき、下にはピアノロールと分け合う高さが残らない。
 */
export function ChainPanel({ track, audio, meters, run, grasp, close }: Props) {
  const { devices } = track;
  const [chosen, setChosen] = useState<DeviceId | null>(null);
  /** デバイスを足すと頼んだとき、もうあったもの。現れたら、それを開く。 */
  const [before, setBefore] = useState<readonly DeviceId[] | null>(null);
  const added = before === null ? undefined : arrived(before, devices);
  if (added !== undefined) {
    setChosen(added.id);
    setBefore(null);
  }
  return (
    <section className="chain" aria-label="デバイスチェーン" {...keyArea("chain")}>
      <div className="chain-head">
        <strong className="fit" title={track.name}>
          {track.name}
        </strong>
        <OverCount track={track} meters={meters} />
        <OpButton
          operation="chain_close"
          aria-label="デバイスチェーンを閉じる"
          title="デバイスチェーンを閉じる"
          onClick={close}
        >
          ×
        </OpButton>
      </div>
      <ChainList
        track={track}
        opened={openDevice(devices, chosen)}
        audio={audio}
        run={run}
        grasp={grasp}
        open={setChosen}
      />
      <select
        className="chain-add"
        aria-label="デバイスを足す"
        value=""
        onChange={(e) => {
          const kind = EFFECT_KINDS.find((candidate) => candidate === e.target.value);
          if (kind === undefined) return;
          setBefore(devices.map((device) => device.id));
          run(insertDevice(track, kind));
        }}
      >
        <option value="">＋ デバイスを足す</option>
        {EFFECT_KINDS.map((kind) => (
          <option key={kind} value={kind}>
            {KIND_NAMES[kind]}
          </option>
        ))}
      </select>
    </section>
  );
}

/** このトラックの音の、0 dB を超えたサンプルの数 (直近 0.4 秒)。止めはしないので、数で知らせる。 */
function OverCount({ track, meters }: Pick<Props, "track" | "meters">) {
  const { samplesOver } = useMeter(meters, track.id);
  return (
    <span
      className={`over-count${samplesOver > 0 ? " hot" : ""}`}
      title="トラックの出力 (音量のあと) で、0 dB を超えたサンプルの数。直近 0.4 秒。音は止めない"
    >
      0 dB 超え {samplesOver}
    </span>
  );
}
