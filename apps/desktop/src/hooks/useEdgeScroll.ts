import { useEffect, useEffectEvent, useRef } from "react";
import { edgeSpeed, edgeStep } from "../logic/edgeScroll";

/** ポインターがこれだけ動くまでは、スクロールしない (px): 端の近くのつまみを押しただけで、一覧が動きださないように。 */
const SLACK = 4;

interface Held {
  list: Element;
  /** 掴んだ高さ。 */
  from: number;
  /** いまのポインターの高さ。 */
  y: number;
}

export interface EdgeScroll {
  /** 掴んだ。`list` は、スクロールする一覧。 */
  start: (list: Element | null, y: number) => void;
  /** ポインターが動いた。 */
  follow: (y: number) => void;
}

/**
 * ドラッグのあいだ、ポインターが一覧の端にあれば、一覧をスクロールする。ポインターが止まっていても続き、ドラッグが終われば止まる。
 * 一覧が動いたら (ホイールでも)、`scrolled` に、いまのポインターの高さを知らせる: 下にあるものが変わっている。
 */
export function useEdgeScroll(dragging: boolean, scrolled: (y: number) => void): EdgeScroll {
  const held = useRef<Held | null>(null);
  const tell = useEffectEvent(scrolled);
  useEffect(() => {
    let frame = 0;
    let [last, rest, seen] = [performance.now(), 0, held.current?.list.scrollTop ?? 0];
    const step = (now: number) => {
      const { current } = held;
      if (current !== null) {
        const { list, from, y } = current;
        const speed = Math.abs(y - from) < SLACK ? 0 : edgeSpeed(y, list.getBoundingClientRect());
        const next = edgeStep(speed, now - last, rest);
        ({ rest } = next);
        if (next.by !== 0) list.scrollTop += next.by;
        if (list.scrollTop !== seen) {
          seen = list.scrollTop;
          tell(y);
        }
      }
      last = now;
      frame = requestAnimationFrame(step);
    };
    if (dragging) frame = requestAnimationFrame(step);
    return () => {
      cancelAnimationFrame(frame);
    };
  }, [dragging]);
  return {
    start: (list, y) => {
      held.current = list && { list, from: y, y };
    },
    follow: (y) => {
      if (held.current !== null) held.current = { ...held.current, y };
    },
  };
}
