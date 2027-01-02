import { createContext, useContext, useEffect, useState } from "react";
import { createLongAsker, IDLE, type LongTempo } from "../logic/longTempo";
import type { SearchDeps } from "../logic/soundSearch";
import type { WarpAt } from "../logic/warpCommands";
import type { Job } from "../types";

interface Reads extends Pick<SearchDeps, "send" | "cancel"> {
  /** いま進んでいる、音を読む仕事。無ければ null。 */
  reading: Job | null;
}

/** 音を読む仕事を頼む口と、そのいま。 */
export const LongReads = createContext<Reads | null>(null);

export interface LongHearing {
  told: LongTempo;
  reading: Job | null;
  start: () => void;
  stop: () => void;
}

/** 少しずつ読むクリップの、テンポを聞くこと。押すまで読まない。部品が消えたら (クリップを閉じる、音か区間が替わる)、やめる。 */
export function useLongTempo({ track, clip }: WarpAt): LongHearing {
  const reads = useContext(LongReads);
  const [told, setTold] = useState<LongTempo>(IDLE);
  const [asker] = useState(() => reads && createLongAsker({ ...reads, changed: setTold }));
  useEffect(
    () => () => {
      asker?.stop();
    },
    [asker],
  );
  return {
    told,
    reading: reads?.reading ?? null,
    start: () => asker?.start({ track, clip }),
    stop: () => asker?.stop(),
  };
}
