import { useEffect, useEffectEvent } from "react";
import { JOB_SILENCE_MS } from "../logic/jobs";
import type { Job } from "../types";

/** 仕事が出ているのに、その知らせが途絶えたら、いまの状態を読み直す。知らせが届くたびに、数え直す。 */
export function useJobWatch(job: Job | null, load: () => void): void {
  const silent = useEffectEvent(load);
  useEffect(() => {
    if (job === null) return;
    const timer = setInterval(() => {
      silent();
    }, JOB_SILENCE_MS);
    return () => {
      clearInterval(timer);
    };
  }, [job]);
}
