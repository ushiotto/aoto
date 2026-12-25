import { useEffect, useEffectEvent, useRef, type RefObject } from "react";
import type { Direction } from "../logic/trackCommands";
import { NO_REST, wheelStep } from "../logic/wheel";

/**
 * その要素の上のホイールを、刻みにして渡す。欄はスクロールさせない (React の `onWheel` は、既定の動きを止められない)。
 * `fine` は ⇧ (macOS は、⇧ のあいだ、縦の動きを横の動きとして届ける)。
 */
export function useWheelSteps<T extends HTMLElement>(
  onStep: (direction: Direction, fine: boolean) => void,
): RefObject<T | null> {
  const ref = useRef<T>(null);
  const rest = useRef(NO_REST);
  const turn = useEffectEvent((e: WheelEvent) => {
    e.preventDefault();
    const next = wheelStep(rest.current, e.deltaY === 0 ? e.deltaX : e.deltaY, e.timeStamp);
    rest.current = next.rest;
    if (next.step !== null) onStep(next.step, e.shiftKey);
  });
  useEffect(() => {
    const element = ref.current;
    element?.addEventListener("wheel", turn, { passive: false });
    return () => {
      element?.removeEventListener("wheel", turn);
    };
  }, []);
  return ref;
}
