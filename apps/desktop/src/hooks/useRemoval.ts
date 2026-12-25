import { useEffect, useRef, useState, type RefObject } from "react";
import type { Action } from "../logic/action";
import { neighbourOf, removeDevice } from "../logic/devices";
import { DEVICE_ATTRIBUTE } from "../logic/keyFocus";
import type { Device, DeviceId, Track } from "../types";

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

/** `list` の中の、デバイス `id` の見出しのボタン。 */
const headingOf = (list: Element | null, id: DeviceId) =>
  list?.querySelector<HTMLElement>(`li[${DEVICE_ATTRIBUTE}="${id}"] .device-name`);

/** 消す前の確認の状態。別のデバイスで確認を始めると、前の確認は閉じる。閉じたら、フォーカスを見出しに置く。 */
export function useRemoval(track: Track, run: (action: Action) => void): Removal {
  const [asking, setAsking] = useState<DeviceId | null>(null);
  /** 確認を閉じたあと、フォーカスを置くデバイス。閉じるたびに、新しい値になる。 */
  const [landing, setLanding] = useState<{ device: DeviceId | null } | null>(null);
  const list = useRef<HTMLOListElement>(null);
  useEffect(() => {
    if (landing !== null && landing.device !== null) headingOf(list.current, landing.device)?.focus();
  }, [landing]);

  const close = (device: DeviceId | null) => {
    setAsking(null);
    setLanding({ device });
  };
  return {
    list,
    asking,
    ask: (device) => {
      setAsking(device.id);
    },
    confirm: (device) => {
      close(neighbourOf(track.devices, device.id));
      run(removeDevice(track, device));
    },
    dismiss: (device) => {
      close(device.id);
    },
  };
}
