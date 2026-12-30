import { useState, useSyncExternalStore } from "react";
import { wantPerformance } from "../api";
import { clipsSoFar, hearPerformed, performedNow, type Performed } from "../logic/performed";
import type { PerformanceChange, PerformedTrack, TrackId, View } from "../types";

/** 録っている演奏の置き場。届くたびに画面全体を描き直さないよう、React の状態には入れない。 */
export interface PerformedFeed {
  subscribe: (changed: () => void) => () => void;
  held: () => Performed | null;
  hear: (change: PerformanceChange) => void;
  /** 全体を頼む (画面が開いたとき、知らせを取りこぼしたとき)。 */
  want: () => void;
}

const want = () => {
  // 届かなければ、次の知らせが、番号の続かないものとして、また頼む。
  wantPerformance().catch(() => {});
};

function createFeed(): PerformedFeed {
  let held: Performed | null = null;
  const listeners = new Set<() => void>();
  return {
    subscribe(changed) {
      listeners.add(changed);
      return () => {
        listeners.delete(changed);
      };
    },
    held: () => held,
    hear(change) {
      const heard = hearPerformed(held, change);
      if (heard.missed) want();
      if (heard.held === held) return;
      ({ held } = heard);
      for (const changed of listeners) changed();
    },
    want,
  };
}

/** 録っている演奏の置き場。知らせは src/hooks/useViewSync.ts が受け取る。 */
export function usePerformedFeed(): PerformedFeed {
  const [feed] = useState(createFeed);
  return feed;
}

/** トラック 1 本の、曲に並ぶことになるもの。録っていないか、起動も停止もしていなければ null。このトラックが替わったときだけ、描き直される。 */
export function usePerformedTrack(feed: PerformedFeed, view: View, track: TrackId): PerformedTrack | null {
  return useSyncExternalStore(feed.subscribe, () => performedNow(view, feed.held())?.tracks.get(track) ?? null);
}

/** いま終えたら曲に並ぶ、クリップの数。`counted` は {@link clipsSoFar} のもの。 */
export function useClipsSoFar(feed: PerformedFeed, view: View, counted: boolean): number {
  return useSyncExternalStore(feed.subscribe, () => clipsSoFar(performedNow(view, feed.held()), counted));
}
