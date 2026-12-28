import type { RefObject } from "react";
import type { ChainHost } from "../logic/host";
import { OWNER_ATTRIBUTE } from "../logic/keyFocus";
import { wholeChainRefusal } from "../logic/racks";
import { placeOf, titleOf, type Place } from "../logic/presetRows";
import { deviceNow, type PresetAim } from "../logic/presetTrail";
import type { Device, DeviceId } from "../types";
import { useBound } from "./useBound";
import { useLanding } from "./useLanding";
import type { PresetActions } from "./usePresets";

/** 開いているプリセットの欄。 */
export interface Browsing {
  aim: PresetAim;
  /** 当てる先の種類。入れ替えても変わらない。 */
  place: Place;
  /** 当てる先のデバイスの、いまのもの。チェーンごとか、入れ替わっている途中なら undefined。 */
  device: Device | undefined;
  /** この当てる先では、保存も当てることもできないわけ。できるなら null。 */
  refused: string | null;
  /** 当てる先の名前。 */
  title: string;
}

export interface PresetAiming {
  browsing: Browsing | null;
  /** デバイス 1 つ (null なら、チェーン全体) のプリセットの欄を開く。 */
  browse: (device: DeviceId | null) => void;
  /** 閉じる。フォーカスは、開いたボタンに戻る。 */
  close: () => void;
  /** デバイスの並びに付ける。 */
  root: RefObject<HTMLDivElement | null>;
}

/** チェーンの欄で、プリセットの欄を開いているか・どこに当てるか。当てる先のデバイスが (当てたのではなく) 消えたら、閉じる。 */
export function usePresetAim(host: ChainHost, { waiting, heirs }: PresetActions): PresetAiming {
  const now = (device: DeviceId | null) => (device === null ? null : deviceNow(host, device, heirs));
  // 当てている途中は、デバイスが入れ替わるところなので、まだ見つからなくても閉じない。
  const [held, hold] = useBound<Pick<Browsing, "aim" | "place">>((own) =>
    own.aim.device === null || waiting.length > 0 || now(own.aim.device) !== null ? own : null,
  );
  const { root, land } = useLanding<HTMLDivElement, DeviceId>((face, at) => {
    const own = at === null ? null : face.querySelector<HTMLElement>(`li[${OWNER_ATTRIBUTE}="${at}"] .device-presets`);
    return own ?? face.querySelector<HTMLElement>(".chain-presets");
  });
  const refused = held?.aim.device === null ? wholeChainRefusal(host) : null;
  const id = held === null ? null : now(held.aim.device);
  const device = host.devices.find((own) => own.id === id);
  return {
    browsing: held === null ? null : { ...held, device, refused, title: titleOf(host, held.aim, device) },
    browse: (at) => {
      hold({ aim: { host: host.id, device: at }, place: placeOf(host, at) });
    },
    close: () => {
      hold(null);
      land(id);
    },
    root,
  };
}
