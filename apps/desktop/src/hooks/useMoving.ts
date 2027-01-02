import { createContext, useContext, useEffect, useState, useSyncExternalStore } from "react";
import { onMoving, wantMoving } from "../api";
import type { ScreenTarget } from "../logic/mapTargets";
import { targetText } from "../logic/mapWords";
import { movedValue, received, type Moved } from "../logic/moving";
import type { DocumentId, MovingChange, ParamValue } from "../types";

/** 線が動かしている値の置き場。届くたびに画面全体を描き直さないよう、React の状態には入れない。 */
export interface MovingFeed {
  subscribe: (changed: () => void) => () => void;
  of: (document: DocumentId, name: string) => ParamValue | null;
  put: (change: MovingChange) => void;
}

export function createMovingFeed(): MovingFeed {
  let moved: Moved | null = null;
  const listeners = new Set<() => void>();
  return {
    subscribe(changed) {
      listeners.add(changed);
      return () => {
        listeners.delete(changed);
      };
    },
    of: (document, name) => movedValue(moved, document, name),
    put(change) {
      const next = received(moved, change);
      if (next === moved) return;
      moved = next;
      for (const changed of listeners) changed();
    },
  };
}

/** つまみのいる文書と、そこで線が動かしている値。 */
export const Moving = createContext<{ document: DocumentId; feed: MovingFeed } | null>(null);

/** アプリから届く、線が動かしている値を受け取り続ける。読むだけで、アプリの状態も音も変わらない。 */
export function useMovingFeed(): MovingFeed {
  const [feed] = useState(createMovingFeed);
  useEffect(() => {
    let unmounted = false;
    let stop = () => {};
    const start = async () => {
      // 購読できなくても、画面は使える (つまみが、しまってある値を見せるだけ)。
      stop = await onMoving(feed.put).catch(() => stop);
      if (unmounted) {
        stop();
        return;
      }
      // 並びは替わったときにだけ届くので、聞きはじめてから頼む。
      await wantMoving().catch(() => {});
    };
    void start();
    return () => {
      unmounted = true;
      stop();
    };
  }, [feed]);
  return feed;
}

const nowhere = () => () => {};

/** 部品 `map` の、いま鳴っている値。線が動かしていなければ null。変わったときだけ、使っている部品が描き直される。 */
export function useMoved(map: ScreenTarget | undefined): ParamValue | null {
  const moving = useContext(Moving);
  const name = map && targetText(map);
  return useSyncExternalStore(moving?.feed.subscribe ?? nowhere, () =>
    moving === null || name === undefined ? null : moving.feed.of(moving.document, name),
  );
}
