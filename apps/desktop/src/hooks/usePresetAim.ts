import type { RefObject } from "react";
import type { ChainHost } from "../logic/host";
import { laneRow, wholeChainRefusal } from "../logic/racks";
import { placeOf, titleOf, type Place } from "../logic/presetRows";
import { deviceNow, type PresetAim } from "../logic/presetTrail";
import type { Device, DeviceId, RackChainId } from "../types";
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
  /** この当てる先では、保存も当てることもできないわけ。できるなら null。 */
  refused: string | null;
  /** 当てる先の名前。 */
  title: string;
}

export interface PresetAiming {
  browsing: Browsing | null;
  /** デバイス 1 つか、チェーン全体か、ラックのチェーンに足す、プリセットの欄を開く。 */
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
/** 欄に出すもの。`id` は、当てる先のデバイスの、いまのもの。 */
function browsingOf(host: ChainHost, { aim, place, before }: Held, id: DeviceId | null): Browsing {
  const { into } = aim;
  const device = host.devices.find((own) => own.id === id);
  const inside = into === undefined ? [] : (laneRow(host, into.chain)?.chain.devices ?? []);
  return {
    aim,
    place,
    device,
    lane: into?.chain ?? null,
    opens: device?.id ?? inside.findLast((own) => !before.includes(own)),
    refused: aim.device === null && into === undefined ? wholeChainRefusal(host) : null,
    title: titleOf(host, aim, device),
  };
}

/** チェーンの欄で、プリセットの欄を開いているか・どこに当てるか。当てる先のデバイスが (当てたのではなく) 消えたら、閉じる。 */
export function usePresetAim(host: ChainHost, { waiting, heirs }: PresetActions): PresetAiming {
  const now = (device: DeviceId | null) => (device === null ? null : deviceNow(host, device, heirs));
  // 当てている途中は、デバイスが入れ替わるところなので、まだ見つからなくても閉じない。
  const [held, hold] = useBound<Held>((own) => {
    const { device, into } = own.aim;
    if (into !== undefined) return laneRow(host, into.chain) === undefined ? null : own;
    return device === null || waiting.length > 0 || now(device) !== null ? own : null;
  });
  const { root, land } = usePresetOpener();
  return {
    browsing: held && browsingOf(host, held, now(held.aim.device)),
    browse: (at) => {
      hold({ aim: { host: host.id, ...at }, place: placeOf(host, at), before: host.devices.map(({ id }) => id) });
    },
    close: () => {
      hold(null);
      if (held === null) return;
      const { device, into } = held.aim;
      land(into === undefined ? { device: now(device) } : { lane: into.chain });
    },
    root,
  };
}
