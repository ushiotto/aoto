import { useRef } from "react";

/**
 * 1 度に 1 つ: 前の `run` が終わるまで、次は始めない (押し直しても、2 つ送らない)。始めるときに理由を消し、失敗したら `failed` に渡す。
 */
export function useOnce(failed: (why: string | null) => void): (run: () => Promise<void>) => void {
  const isBusy = useRef(false);
  return (run) => {
    if (isBusy.current) return;
    isBusy.current = true;
    failed(null);
    run()
      .catch((error: unknown) => {
        failed(String(error));
      })
      .finally(() => {
        isBusy.current = false;
      });
  };
}
