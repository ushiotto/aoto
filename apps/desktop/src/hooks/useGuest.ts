import { useEffectEvent, useLayoutEffect, useRef, useState, type FocusEvent } from "react";
import type { ChainHost } from "../logic/host";
import { OWNER_ATTRIBUTE } from "../logic/keyFocus";
import { homeOf, type Spot } from "../logic/racks";
import type { DeviceId, RackChainId } from "../types";

/** 画面の操作で、ラックのチェーンに入ったデバイス。入るたびに新しいもの。 */
export interface Guest {
  device: DeviceId;
}
export interface Guests {
  guest: Guest | null;
  /** `device` のいるチェーンを開く。 */
  welcome: (device: DeviceId) => void;
  onFocus: (e: FocusEvent) => void;
  onBlur: () => void;
}

/**
 * チェーンを移ったデバイスの迎え方。開いていないチェーンに入ったら、使う人が開いていたものをたたんでも、そこを開く。フォーカスを持ったまま
 * 移ったら (キーで)、行は作り直されるので、フォーカスも連れていく。
 */
export function useGuest(host: ChainHost, land: (at: Spot | null) => void): Guests {
  const [guest, setGuest] = useState<Guest | null>(null);
  const held = useRef<{ device: DeviceId; lane: RackChainId | null } | null>(null);
  const laneOf = (device: DeviceId) => homeOf(host, device)?.chain.id ?? null;
  const follow = useEffectEvent(() => {
    const was = held.current;
    if (was === null || !host.devices.some(({ id }) => id === was.device)) return;
    const lane = laneOf(was.device);
    if (lane === was.lane) return;
    held.current = { ...was, lane };
    setGuest({ device: was.device });
    land({ device: was.device });
  });
  useLayoutEffect(() => {
    follow();
  });
  return {
    guest,
    welcome: (device) => {
      setGuest({ device });
    },
    onFocus: ({ target }) => {
      const id = Number(target.closest(`[${OWNER_ATTRIBUTE}]`)?.getAttribute(OWNER_ATTRIBUTE) ?? Number.NaN);
      held.current = Number.isNaN(id) ? null : { device: id, lane: laneOf(id) };
    },
    onBlur: () => {
      held.current = null;
    },
  };
}
