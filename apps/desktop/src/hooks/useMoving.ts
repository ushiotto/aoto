import { createContext, useContext, useEffect, useState, useSyncExternalStore } from "react";
import { onMoving, wantMoving } from "../api";
import type { ScreenTarget } from "../logic/mapTargets";
import { targetText } from "../logic/mapWords";
import { createMovingFeed, type MovingFeed } from "../logic/moving";
import type { DocumentId, ParamValue } from "../types";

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
