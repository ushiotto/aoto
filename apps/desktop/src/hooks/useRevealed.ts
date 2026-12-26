import { useEffect, useRef, type RefObject } from "react";

/**
 * 選ばれたら (`selected`)、見えるところまでスクロールする要素の ref。もう見えていれば、何も動かない。矢印で選ぶときは
 * フォーカスが動かないので、ブラウザは送ってくれない。
 */
export function useRevealed<T extends HTMLElement>(selected: boolean): RefObject<T | null> {
  const ref = useRef<T>(null);
  useEffect(() => {
    if (selected) ref.current?.scrollIntoView({ block: "nearest", inline: "nearest" });
  }, [selected]);
  return ref;
}
