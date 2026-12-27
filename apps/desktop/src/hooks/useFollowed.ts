import { useEffect, useEffectEvent, useRef, type RefObject } from "react";

export interface Followed<T> {
  ref: RefObject<T | null>;
  onFocus: () => void;
  onBlur: () => void;
}

/**
 * フォーカスがその要素に移ったとき・フォーカスのあるまま場所 `at` が替わったときに、`reveal` を呼ぶ。窓を離れて戻ったときは、呼ばない:
 * フォーカスは移っていないので、見ているところを動かさない。
 */
export function useFollowed<T extends HTMLElement>(at: number, reveal: (at: number) => void): Followed<T> {
  const ref = useRef<T>(null);
  const windowLeft = useRef(false);
  const isFocused = () => ref.current !== null && ref.current === document.activeElement;
  const moved = useEffectEvent((to: number) => {
    if (isFocused()) reveal(to);
  });
  useEffect(() => {
    moved(at);
  }, [at]);
  return {
    ref,
    onFocus: () => {
      if (!windowLeft.current) reveal(at);
      windowLeft.current = false;
    },
    onBlur: () => {
      windowLeft.current = isFocused();
    },
  };
}

/** 選んでいるものの場所が替わったとき (選び直した・動いた) に、`reveal` を呼ぶ。 */
export function useFollowedChoice(at: number | null, reveal: (at: number) => void): void {
  const moved = useEffectEvent(reveal);
  useEffect(() => {
    if (at !== null) moved(at);
  }, [at]);
}
