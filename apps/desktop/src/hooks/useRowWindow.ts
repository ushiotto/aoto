import { useCallback, useLayoutEffect, useState, type RefObject } from "react";
import { windowOf, type RowWindow } from "../logic/rowWindow";
import { useMore } from "./useMore";

interface Windowed<Box> {
  /** スクロールする一覧に付ける。 */
  box: { ref: RefObject<Box | null>; onScroll: () => void };
  rows: RowWindow;
}

/** まだ測れていないあいだの、枠の高さ (px)。 */
const ROOM = 400;

/** 高さ `heights` の行が並ぶ、スクロールする一覧。見えているところの行だけを描く (計算は src/logic/rowWindow.ts)。 */
export function useRowWindow<Box extends HTMLElement>(heights: readonly number[]): Windowed<Box> {
  const { ref, onScroll: mark, ...more } = useMore<Box>(heights.length);
  const [seen, setSeen] = useState({ top: 0, room: ROOM });
  const measure = useCallback(() => {
    mark();
    if (ref.current === null) return;
    const { scrollTop: top, clientHeight } = ref.current;
    const room = clientHeight === 0 ? ROOM : clientHeight;
    setSeen((last) => (last.top === top && last.room === room ? last : { top, room }));
  }, [mark, ref]);
  useLayoutEffect(() => {
    measure();
    const observer = new ResizeObserver(measure);
    if (ref.current !== null) observer.observe(ref.current);
    return () => {
      observer.disconnect();
    };
  }, [measure, ref]);
  return { box: { ref, onScroll: measure, ...more }, rows: windowOf(heights, seen.top, seen.room) };
}
