import { useEffect, useEffectEvent, useRef } from "react";
import { edgeSpeed, edgeStep } from "../logic/edgeScroll";

/** ポインターがこれだけ動くまでは、スクロールしない (px): 端の近くのつまみを押しただけで、一覧が動きださないように。 */
const SLACK = 4;

/** スクロールの向き。`x` なら、下の「高さ」は、どれも横の位置。 */
export type Axis = "x" | "y";
/** 一覧の見えている範囲。 */
type Shown = (list: Element) => { top: number; bottom: number };

interface Held {
  list: Element;
  shown: Shown;
  /** 掴んだ高さ。 */
  from: number;
  /** いまのポインターの高さ。 */
  y: number;
}

export interface EdgeScroll {
  /** 掴んだ。`list` は、スクロールする一覧。`shown` は、その見えている範囲 (言わなければ、一覧のすべて)。 */
  start: (list: Element | null, y: number, shown?: Shown) => void;
  /** ポインターが動いた。 */
  follow: (y: number) => void;
}

/**
 * ドラッグのあいだ、ポインターが一覧の端にあれば、一覧をスクロールする。ポインターが止まっていても続き、ドラッグが終われば止まる。
 * 一覧が動いたら (ホイールでも)、`scrolled` に、いまのポインターの高さを知らせる: 下にあるものが変わっている。
 */
export function useEdgeScroll(dragging: boolean, scrolled: (y: number) => void, axis: Axis = "y"): EdgeScroll {
  const along = axis === "x" ? "scrollLeft" : "scrollTop";
  const held = useRef<Held | null>(null);
  const tell = useEffectEvent(scrolled);
  useEffect(() => {
    let frame = 0;
    let [last, rest, seen] = [performance.now(), 0, held.current?.list[along] ?? 0];
    const step = (now: number) => {
      const { current } = held;
      if (current !== null) {
        const { list, shown, from, y } = current;
        const speed = Math.abs(y - from) < SLACK ? 0 : edgeSpeed(y, shown(list));
        const next = edgeStep(speed, now - last, rest);
        ({ rest } = next);
        if (next.by !== 0) list[along] += next.by;
        if (list[along] !== seen) {
          seen = list[along];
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
  }, [dragging, along]);
  return {
    start: (list, y, shown = (all) => all.getBoundingClientRect()) => {
      held.current = list && { list, shown, from: y, y };
    },
    follow: (y) => {
      if (held.current !== null) held.current = { ...held.current, y };
    },
  };
}
