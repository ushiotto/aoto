import { useState } from "react";

/**
 * 最後に時計を見た時刻 (1970-01-01 UTC からのミリ秒) と、いま見直す関数。はじめに見るのは、部品が現れたとき。時刻で決まることは、
 * 描いたときのものではなく、押したときに見直したもので決める: 部品は、期限をまたいで開いたままかもしれない。
 */
export function useNow(): [seen: number, look: () => number] {
  const [seen, setSeen] = useState(() => Date.now());
  return [
    seen,
    () => {
      const now = Date.now();
      setSeen(now);
      return now;
    },
  ];
}
