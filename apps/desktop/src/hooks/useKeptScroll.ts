import { useCallback, useRef } from "react";

/** スクロールする要素に付ける ref。付いたら前の位置へ戻し、返す関数 (外れるとき) が、位置を覚える。 */
export type KeepScroll = (element: HTMLElement) => () => void;

/** 画面を入れ替えても残す、スクロールの位置。入れ替わる画面の、外側の部品が持つ。 */
export function useKeptScroll(): KeepScroll {
  const place = useRef({ left: 0, top: 0 });
  return useCallback((element) => {
    element.scrollLeft = place.current.left;
    element.scrollTop = place.current.top;
    return () => {
      place.current = { left: element.scrollLeft, top: element.scrollTop };
    };
  }, []);
}
