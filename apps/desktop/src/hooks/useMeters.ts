import { useEffect, useState, useSyncExternalStore } from "react";
import { onMeters } from "../api";
import { type Bars, type MeterSource, type Reductions, reductionsOf, show, type Shown, SILENT } from "../logic/meters";
import { peakText } from "../logic/preview";
import type { DeviceId, Meters, Preview, PreviewMeter } from "../types";

/** メーターの読みの置き場。読むたびに画面全体を描き直さないよう、React の状態には入れない。 */
export interface MeterFeed {
  subscribe: (changed: () => void) => () => void;
  of: (key: MeterSource) => Bars;
  /** デバイスが下げている量 (dB)。 */
  reductionOf: (device: DeviceId) => number;
  /** デバイスが、鍵の音を待っているフレーム数。 */
  waitOf: (device: DeviceId) => number;
  /** 鳴っている試し聞き。鳴っていなければ null。 */
  preview: () => PreviewMeter | null;
  put: (meters: Meters) => void;
}

function createFeed(): MeterFeed {
  let shown: Shown = new Map();
  let reductions: Reductions = new Map();
  let preview: PreviewMeter | null = null;
  const listeners = new Set<() => void>();
  return {
    subscribe(changed) {
      listeners.add(changed);
      return () => {
        listeners.delete(changed);
      };
    },
    of: (key) => shown.get(key) ?? SILENT,
    reductionOf: (device) => reductions.get(device)?.db ?? 0,
    waitOf: (device) => reductions.get(device)?.wait ?? 0,
    preview: () => preview,
    put(meters) {
      shown = show(shown, meters);
      reductions = reductionsOf(meters);
      preview = meters.preview ?? null;
      for (const changed of listeners) changed();
    },
  };
}

/** アプリから届くメーターの値を受け取り続ける。読むだけで、アプリの状態も、通し番号も、音も変わらない。 */
export function useMeterFeed(): MeterFeed {
  const [feed] = useState(createFeed);
  useEffect(() => {
    let unmounted = false;
    let stop = () => {};
    const start = async () => {
      // 購読できなくても、画面は使える (メーターが動かないだけ)。
      stop = await onMeters((meters) => {
        feed.put(meters);
      }).catch(() => stop);
      if (unmounted) stop();
    };
    void start();
    return () => {
      unmounted = true;
      stop();
    };
  }, [feed]);
  return feed;
}

/** メーター 1 つの見た目。変わったときだけ、使っている部品が描き直される。 */
export function useMeter(feed: MeterFeed, key: MeterSource): Bars {
  return useSyncExternalStore(feed.subscribe, () => feed.of(key));
}

/** デバイス 1 つが下げている量 (dB)。変わったときだけ、使っている部品が描き直される。 */
export function useReduction(feed: MeterFeed, device: DeviceId): number {
  return useSyncExternalStore(feed.subscribe, () => feed.reductionOf(device));
}

/** デバイス 1 つが、鍵の音を待っているフレーム数。変わったときだけ、使っている部品が描き直される。 */
export function useKeyWait(feed: MeterFeed, device: DeviceId): number {
  return useSyncExternalStore(feed.subscribe, () => feed.waitOf(device));
}

/** `path` の音の、ここまでに読んだピークの文字。変わったときだけ、使っている部品が描き直される。 */
export function usePeak(feed: MeterFeed, preview: Preview, path: string): string | null {
  return useSyncExternalStore(feed.subscribe, () => peakText(preview, path, feed.preview()));
}
