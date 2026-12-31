import { useState } from "react";
import { wantPerformance } from "../api";

/** 録っているあいだだけ届くものの置き場。届くたびに画面全体を描き直さないよう、React の状態には入れない。 */
export interface Feed<Held, Change> {
  subscribe: (changed: () => void) => () => void;
  held: () => Held | null;
  hear: (change: Change) => void;
  /** 全体を頼む (画面が開いたとき、知らせを取りこぼしたとき)。どの置き場から頼んでも、録っているもののすべてが届く。 */
  want: () => void;
}

/** 知らせ 1 つのあとに、持っているもの。`missed` なら、あいだの知らせが届いていない。 */
export type Hear<Held, Change> = (held: Held | null, change: Change) => { held: Held | null; missed: boolean };

const want = () => {
  // 届かなければ、次の知らせが、番号の続かないものとして、また頼む。
  wantPerformance().catch(() => {});
};

function createFeed<Held, Change>(hear: Hear<Held, Change>): Feed<Held, Change> {
  let held: Held | null = null;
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
      const heard = hear(held, change);
      if (heard.missed) want();
      if (heard.held === held) return;
      ({ held } = heard);
      for (const changed of listeners) changed();
    },
    want,
  };
}

/** 置き場 1 つ。知らせは src/hooks/useViewSync.ts が受け取る。 */
export function useFeed<Held, Change>(hear: Hear<Held, Change>): Feed<Held, Change> {
  const [feed] = useState(() => createFeed(hear));
  return feed;
}
