import { useCallback, useLayoutEffect, useState, type RefObject } from "react";
import { evenWindow, windowOf, type RowWindow } from "../logic/rowWindow";
import { useMore } from "./useMore";

interface Windowed<Box> {
  /** スクロールする一覧に付ける。 */
  box: { ref: RefObject<Box | null>; onScroll: () => void };
  rows: RowWindow;
}

/** まだ測れていないあいだの、枠の高さ (px)。 */
const ROOM = 400;

/** `count` 行が並ぶ、スクロールする一覧。見えているところの行だけを描く。どの行かは `find` が決める。 */
function useWindow<Box extends HTMLElement>(
  count: number,
  find: (top: number, room: number) => RowWindow,
): Windowed<Box> {
  const { ref, onScroll: mark, ...more } = useMore<Box>(count);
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
  return { box: { ref, onScroll: measure, ...more }, rows: find(seen.top, seen.room) };
}

/** 高さ `heights` の行 (計算は src/logic/rowWindow.ts)。 */
export const useRowWindow = <Box extends HTMLElement>(heights: readonly number[]): Windowed<Box> =>
  useWindow(heights.length, (top, room) => windowOf(heights, top, room));

/** 高さがどれも `height` の、`count` 行。 */
export const useEvenWindow = <Box extends HTMLElement>(count: number, height: number): Windowed<Box> =>
  useWindow(count, (top, room) => evenWindow(count, height, top, room));
