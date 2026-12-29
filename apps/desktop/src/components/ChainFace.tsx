import { useState, type ComponentProps, type ReactNode, type RefObject } from "react";
import type { AssetActions } from "../hooks/useAssets";
import type { MeterFeed } from "../hooks/useMeters";
import type { Grasp } from "../hooks/useTurn";
import type { Action } from "../logic/action";
import { arrived, insertDevice, KIND_NAMES, kindsFor, openDevice } from "../logic/devices";
import type { ChainHost } from "../logic/host";
import type { AudioStatus, DeviceId, RackChainId, View } from "../types";
import { ChainList } from "./ChainList";
import { OpButton } from "./OpButton";

interface Props {
  view: View;
  host: ChainHost;
  audio: AudioStatus | null;
  meters: MeterFeed;
  assets: AssetActions;
  hear: ComponentProps<typeof ChainList>["hear"];
  run: (action: Action) => void;
  grasp: Grasp;
  /** フォーカスを戻すときに、中を探す要素に付ける。 */
  root: RefObject<HTMLDivElement | null>;
  /** はじめに開いておくデバイス。 */
  start: DeviceId | null;
  /** はじめに開いておくラックのチェーン。 */
  lane: RackChainId | null;
  /** デバイス 1 つ (null なら、チェーン全体) のプリセットの欄を開く。 */
  browse: (device: DeviceId | null) => void;
  /** ラックのチェーンに足す、プリセットの欄を開く。 */
  intoRack: ComponentProps<typeof ChainList>["intoRack"];
  /** ラックまるごとの、プリセットの欄を開く。 */
  ofRack: ComponentProps<typeof ChainList>["ofRack"];
  /** チェーンの末尾に足す、プリセットの欄を開く。 */
  atEnd: () => void;
  /** 並びと、足す欄のあいだに置くもの。 */
  children?: ReactNode;
}

/** 足す一覧のうち、デバイスの種類ではないもの。 */
const PRESETS = "presets";

/**
 * トラックかマスターのデバイスチェーン。上から順に、ノートが音源まで、音がその先を通る。つまみを見せるのは 1 つずつ (16 個あっても、見出しは
 * 一覧できる)。
 */
export function ChainFace({
  view,
  host,
  audio,
  meters,
  assets,
  hear,
  run,
  grasp,
  root,
  start,
  lane,
  browse,
  intoRack,
  ofRack,
  atEnd,
  children,
}: Props) {
  const { devices } = host;
  const groups = kindsFor(host);
  const [chosen, setChosen] = useState<DeviceId | null>(start);
  /** デバイスを足すと頼んだとき、もうあったもの。現れたら、それを開く。 */
  const [before, setBefore] = useState<readonly DeviceId[] | null>(null);
  const added = before === null ? undefined : arrived(before, devices);
  if (added !== undefined) {
    setChosen(added.id);
    setBefore(null);
  }
  return (
    <div ref={root} className="chain-face">
      <ChainList
        view={view}
        host={host}
        opened={openDevice(devices, chosen)}
        audio={audio}
        meters={meters}
        assets={assets}
        hear={hear}
        run={run}
        grasp={grasp}
        open={setChosen}
        lane={lane}
        presets={(device) => {
          browse(device.id);
        }}
        intoRack={intoRack}
        ofRack={ofRack}
      />
      {children}
      <div className="chain-foot">
        <select
          className="route-target chain-add"
          aria-label="デバイスを足す"
          value=""
          onChange={(e) => {
            if (e.target.value === PRESETS) {
              atEnd();
              return;
            }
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
          <option value={PRESETS}>プリセット…</option>
        </select>
        <OpButton
          operation="presets_open"
          className="chain-presets"
          aria-label={`${host.name} のチェーンのプリセット`}
          title="チェーン全体のプリセットを、試す・保存する"
          onClick={() => {
            browse(null);
          }}
        >
          プリセット…
        </OpButton>
      </div>
    </div>
  );
}
