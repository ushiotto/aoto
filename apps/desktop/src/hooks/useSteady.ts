import { useLayoutEffect, useRef, useState } from "react";

/**
 * `run` を呼ぶ、いつも同じ関数。呼ばれたら、最後に描いた画面のものを呼ぶ。渡した部品を、描き直さずに済ませられる
 * (描き直さなかった部品から押しても、古い画面を前提にしない)。描いている途中には呼ばないこと。
 */
export function useSteady<Args extends unknown[], Result>(run: (...args: Args) => Result): (...args: Args) => Result {
  const latest = useRef(run);
  useLayoutEffect(() => {
    latest.current = run;
  });
  const [steady] = useState(
    () =>
      (...args: Args) =>
        latest.current(...args),
  );
  return steady;
}
