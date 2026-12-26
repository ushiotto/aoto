import { useEffect, useState } from "react";
import type { After } from "../logic/closeWait";

/** 待っているものすべてと、もう片づけたか。 */
function createTimers(): { after: After; open: () => void; close: () => void } {
  const waiting = new Set<ReturnType<typeof setTimeout>>();
  let closed = false;
  return {
    after(ms, run) {
      // 画面が消えたあとに片づいた依頼の続きは、もう待たない。
      if (closed) return () => {};
      const timer = setTimeout(() => {
        waiting.delete(timer);
        run();
      }, ms);
      waiting.add(timer);
      return () => {
        waiting.delete(timer);
        clearTimeout(timer);
      };
    },
    open() {
      closed = false;
    },
    close() {
      closed = true;
      for (const timer of waiting) clearTimeout(timer);
      waiting.clear();
    },
  };
}

/** `ms` ミリ秒たったら呼ぶ、作り直されない関数 (戻り値を呼ぶと、やめる)。画面が消えたら、待っているものをすべてやめる。 */
export function useAfter(): After {
  const [timers] = useState(createTimers);
  useEffect(() => {
    timers.open();
    return timers.close;
  }, [timers]);
  return timers.after;
}
