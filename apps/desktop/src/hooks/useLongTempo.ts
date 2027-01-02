import { createContext, useContext, useEffect, useState } from "react";
import type { SoundClip } from "../logic/clips";
import { createLongAsker, IDLE, longKey, type LongTempo } from "../logic/longTempo";
import type { SearchDeps } from "../logic/soundSearch";
import type { WarpAt } from "../logic/warpCommands";
import type { Job, View } from "../types";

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

/** 少しずつ読むクリップの、テンポを聞くこと。押すまで読まない。クリップを閉じるか、音か区間が替わったら、やめる。 */
export function useLongTempo(view: View, { track, clip: id }: WarpAt, clip: SoundClip): LongHearing {
  const reads = useContext(LongReads);
  const [told, setTold] = useState<LongTempo>(IDLE);
  const [asker] = useState(() => reads && createLongAsker({ ...reads, changed: setTold }));
  const key = longKey(view.project, clip);
  useEffect(
    () => () => {
      asker?.stop();
    },
    [asker, key],
  );
  return {
    told,
    reading: reads?.reading ?? null,
    start: () => asker?.start({ track, clip: id }),
    stop: () => asker?.stop(),
  };
}
