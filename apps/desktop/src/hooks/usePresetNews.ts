import { useCallback, useMemo, useRef, useState } from "react";
import {
  cleared,
  told,
  type NewsPlace,
  type PresetNews,
  type PresetResult,
  type WaitingLoad,
} from "../logic/presetNews";

/** プリセットの操作の、欄ごとの結果と、当てるのを待っているもの。 */
export interface PresetNotes {
  news: PresetNews;
  /** 当てている・待っているもの (押した順)。 */
  waiting: readonly WaitingLoad[];
  /** 欄 `at` に、結果を出す (null なら、前の結果を片づける)。`continued` は、前の結果が出たときに、もう待っていたか。 */
  tell: (at: NewsPlace, result: Omit<PresetResult, "id"> | null, continued?: boolean) => void;
  /** `name` を当てはじめた。終わったら、返す関数を呼ぶ。 */
  begin: (at: NewsPlace, name: string) => () => void;
}

export function usePresetNews(): PresetNotes {
  const [news, setNews] = useState<PresetNews>(new Map());
  const [waiting, setWaiting] = useState<readonly WaitingLoad[]>([]);
  const last = useRef(0);
  const nextId = useCallback(() => {
    last.current += 1;
    return last.current;
  }, []);
  const tell = useCallback<PresetNotes["tell"]>(
    (at, result, continued = false) => {
      const id = nextId();
      setNews((now) => (result === null ? cleared(now, at) : told(now, at, { id, ...result }, continued)));
    },
    [nextId],
  );
  const begin = useCallback<PresetNotes["begin"]>(
    (at, name) => {
      const id = nextId();
      setWaiting((now) => [...now, { id, at, name }]);
      return () => {
        setWaiting((now) => now.filter((load) => load.id !== id));
      };
    },
    [nextId],
  );
  return useMemo(() => ({ news, waiting, tell, begin }), [news, waiting, tell, begin]);
}
