import type { RefObject } from "react";
import type { Action } from "../logic/action";
import { removeDevice } from "../logic/devices";
import type { ChainHost } from "../logic/host";
import { OWNER_ATTRIBUTE } from "../logic/keyFocus";
import { spotBeside, type Spot } from "../logic/racks";
import type { Device, DeviceId } from "../types";
import { useBound } from "./useBound";
import { useLanding } from "./useLanding";

/** デバイスを消す前の確認。欄に 1 つだけ。 */
export interface Removal {
  /** デバイスの並ぶ一覧に付ける。 */
  list: RefObject<HTMLOListElement | null>;
  /** 確認しているデバイス。していなければ null。 */
  asking: DeviceId | null;
  /** フォーカスを、一覧の中のデバイスの見出しか、チェーンの行に置く。 */
  land: (at: Spot | null) => void;
  ask: (device: Device) => void;
  /** 消す。フォーカスは、隣のデバイスの見出し (チェーンが空になるなら、その行) へ移る。 */
  confirm: (device: Device) => void;
  /** 消さない。フォーカスは、そのデバイスの見出しへ戻る。 */
  dismiss: (device: Device) => void;
}

/** 消す前の確認の状態。別のデバイスで確認を始めると、前の確認は閉じる。閉じたら、フォーカスを見出しに置く。 */
export function useRemoval(host: ChainHost, run: (action: Action) => void): Removal {
  const [asking, setAsking] = useBound<DeviceId>((id) => (host.devices.some((device) => device.id === id) ? id : null));
  // デバイスの見出しのボタンか、ラックのチェーンの行。
  const landing = useLanding<HTMLOListElement, Spot>((list, at) => {
    if (at === null) return null;
    const row =
      "chain" in at ? `[data-rack-chain="${at.chain}"]` : `li[${OWNER_ATTRIBUTE}="${at.device}"] .device-name`;
    return list.querySelector<HTMLElement>(row);
  });

  const close = (at: Spot | null) => {
    setAsking(null);
    landing.land(at);
  };
  return {
    list: landing.root,
    asking,
    land: landing.land,
    ask: (device) => {
      setAsking(device.id);
    },
    confirm: (device) => {
      close(spotBeside(host, device.id));
      run(removeDevice(host, device));
    },
    dismiss: (device) => {
      close({ device: device.id });
    },
  };
}
