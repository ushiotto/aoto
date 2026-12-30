import type { RefObject } from "react";
import type { ChainHost } from "../logic/host";
import { laneRow, membersOf, racksOf } from "../logic/racks";
import { padsKept } from "../logic/presetPads";
import { placeOf, titleOf, type Place } from "../logic/presetRows";
import { deviceNow, rackNow, type PresetAim } from "../logic/presetTrail";
import type { Device, DeviceId, RackChainId, RackId } from "../types";
import { useBound } from "./useBound";
import { usePresetOpener } from "./usePresetOpener";
import type { PresetActions } from "./usePresets";

/** 開いているプリセットの欄。 */
export interface Browsing {
  aim: PresetAim;
  /** 当てる先の種類。入れ替えても変わらない。 */
  place: Place;
  /** 当てる先のデバイスの、いまのもの。チェーンごとか、入れ替わっている途中なら undefined。 */
  device: Device | undefined;
  /** 足す先のラックのチェーン。足すのでなければ null。 */
  lane: RackChainId | null;
  /** 欄を閉じたら開いておくデバイス: 当てる先か、足したもののうち最後のもの。無ければ undefined。 */
  opens: DeviceId | undefined;
  /** 当てる先の名前。 */
  title: string;
  /** 保存すると一緒に入る、ドラムのパッドのこと。なければ null。 */
  pads: string | null;
}

export interface PresetAiming {
  browsing: Browsing | null;
  /** デバイスかラック 1 つか、チェーン全体か、足すための、プリセットの欄を開く。 */
  browse: (at: Omit<PresetAim, "host">) => void;
  /** 閉じる。フォーカスは、開いたボタンに戻る。 */
  close: () => void;
  /** デバイスの並びに付ける。 */
  root: RefObject<HTMLDivElement | null>;
}

/** 開いた欄と、そのときもうあったデバイス。 */
interface Held extends Pick<Browsing, "aim" | "place"> {
  before: readonly DeviceId[];
}

/** 当てる先の、いまのもの。 */
interface Now {
  device: DeviceId | null;
  rack: RackId | null;
}

/** 当てたものが入るところの、いまのデバイス。 */
function insideOf(host: ChainHost, { into }: PresetAim, now: Now): readonly DeviceId[] {
  if (into === "end") return host.devices.map(({ id }) => id);
  if (into !== undefined) return laneRow(host, into.chain)?.chain.devices ?? [];
  const rack = racksOf(host).find(({ id }) => id === now.rack);
  return rack === undefined ? [] : membersOf(rack);
}

/** 欄に出すもの。 */
function browsingOf(host: ChainHost, { aim, place, before }: Held, now: Now): Browsing {
  const { into, rack } = aim;
  const device = host.devices.find((own) => own.id === now.device);
  const inside = insideOf(host, aim, now);
  return {
    aim,
    place,
    device,
    lane: into === undefined || into === "end" ? null : into.chain,
    opens: device?.id ?? inside.findLast((own) => !before.includes(own)),
    pads: padsKept(host, { ...aim, device: now.device }),
    title: titleOf(host, rack === undefined ? aim : { ...aim, rack: now.rack ?? rack }, device),
  };
}

/** チェーンの欄で、プリセットの欄を開いているか・どこに当てるか。当てる先が (当てたのではなく) 消えたら、閉じる。 */
export function usePresetAim(host: ChainHost, { waiting, heirs }: PresetActions): PresetAiming {
  const now = ({ device, rack }: PresetAim): Now => ({
    device: device === null ? null : deviceNow(host, device, heirs),
    rack: rack === undefined ? null : rackNow(racksOf(host), rack, heirs),
  });
  // 当てている途中は、デバイスが入れ替わるところなので、まだ見つからなくても閉じない。
  const [held, hold] = useBound<Held>((own) => {
    const { device, rack, into } = own.aim;
    if (into === "end") return own;
    if (into !== undefined) return laneRow(host, into.chain) === undefined ? null : own;
    const there = now(own.aim);
    const gone = (device ?? rack) !== undefined && there.device === null && there.rack === null;
    return gone && waiting.length === 0 ? null : own;
  });
  const { root, land } = usePresetOpener();
  return {
    browsing: held && browsingOf(host, held, now(held.aim)),
    browse: (at) => {
      hold({ aim: { host: host.id, ...at }, place: placeOf(host, at), before: host.devices.map(({ id }) => id) });
    },
    close: () => {
      hold(null);
      if (held === null) return;
      const { rack, into } = held.aim;
      const there = now(held.aim);
      if (into === "end") land("end");
      else if (into) land({ lane: into.chain });
      else if (rack === undefined) land({ device: there.device });
      else land({ rack: there.rack });
    },
    root,
  };
}
