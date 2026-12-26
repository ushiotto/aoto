import type { RefObject } from "react";
import type { Action } from "../logic/action";
import { neighbourOf, removeDevice } from "../logic/devices";
import type { ChainHost } from "../logic/host";
import { OWNER_ATTRIBUTE } from "../logic/keyFocus";
import type { Device, DeviceId } from "../types";
import { useBound } from "./useBound";
import { useLanding } from "./useLanding";

/** デバイスを消す前の確認。欄に 1 つだけ。 */
export interface Removal {
  /** デバイスの並ぶ一覧に付ける。 */
  list: RefObject<HTMLOListElement | null>;
  /** 確認しているデバイス。していなければ null。 */
  asking: DeviceId | null;
  ask: (device: Device) => void;
  /** 消す。フォーカスは、隣のデバイスの見出しへ移る。 */
  confirm: (device: Device) => void;
  /** 消さない。フォーカスは、そのデバイスの見出しへ戻る。 */
  dismiss: (device: Device) => void;
}

/** 消す前の確認の状態。別のデバイスで確認を始めると、前の確認は閉じる。閉じたら、フォーカスを見出しに置く。 */
export function useRemoval(host: ChainHost, run: (action: Action) => void): Removal {
  const [asking, setAsking] = useBound<DeviceId>((id) => (host.devices.some((device) => device.id === id) ? id : null));
  // デバイスの見出しのボタン。
  const landing = useLanding<HTMLOListElement, DeviceId>((list, id) =>
    id === null ? null : list.querySelector<HTMLElement>(`li[${OWNER_ATTRIBUTE}="${id}"] .device-name`),
  );

  const close = (device: DeviceId | null) => {
    setAsking(null);
    landing.land(device);
  };
  return {
    list: landing.root,
    asking,
    ask: (device) => {
      setAsking(device.id);
    },
    confirm: (device) => {
      close(neighbourOf(host.devices, device.id));
      run(removeDevice(host, device));
    },
    dismiss: (device) => {
      close(device.id);
    },
  };
}
