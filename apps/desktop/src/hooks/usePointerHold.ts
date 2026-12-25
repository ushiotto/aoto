import { useCallback, useEffect, useEffectEvent, useRef, type PointerEvent } from "react";

type Pointer = PointerEvent<HTMLElement>;

/** つかんでいる要素とポインター。 */
export interface PointerHold {
  /** 押された要素で、そのポインターをつかむ。 */
  take: (e: Pointer) => void;
  /** つかんでいれば、放す。 */
  release: () => void;
  /** つかんでいるポインターのイベントか。 */
  ours: (e: Pointer) => boolean;
}

/**
 * ドラッグのあいだ、ポインターを 1 つつかんでおく。部品が消えたら (デバイスが抜かれた、欄を閉じた) 放す。
 * 窓がうしろに回ったら放して、`onLost` を呼ぶ: うしろにいるあいだに離されたかを、もう知ることができない。
 */
export function usePointerHold(onLost: () => void): PointerHold {
  const held = useRef<{ element: Element; pointerId: number } | null>(null);
  const release = useCallback(() => {
    const taken = held.current;
    held.current = null;
    if (taken?.element.hasPointerCapture(taken.pointerId) === true)
      taken.element.releasePointerCapture(taken.pointerId);
  }, []);
  const take = useCallback((e: Pointer) => {
    e.currentTarget.setPointerCapture(e.pointerId);
    held.current = { element: e.currentTarget, pointerId: e.pointerId };
  }, []);
  const ours = useCallback((e: Pointer) => held.current?.pointerId === e.pointerId, []);
  const blurred = useEffectEvent(() => {
    if (held.current === null) return;
    release();
    onLost();
  });
  useEffect(() => {
    window.addEventListener("blur", blurred);
    return () => {
      window.removeEventListener("blur", blurred);
    };
  }, []);
  useEffect(() => release, [release]);
  return { take, release, ours };
}
