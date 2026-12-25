import { useEffect, useEffectEvent, useRef, type RefObject } from "react";

/**
 * 現れたときにフォーカスを移す要素の ref。入力欄なら中身をすべて選ぶ (そのまま打てば置き換わる)。
 * `active` が false で現れたら、移さない。
 */
export function useFocusOnMount<T extends HTMLElement>(active = true): RefObject<T | null> {
  const ref = useRef<T>(null);
  const focus = useEffectEvent(() => {
    if (!active) return;
    const element = ref.current;
    element?.focus();
    if (element instanceof HTMLInputElement) element.select();
  });
  useEffect(() => {
    focus();
  }, []);
  return ref;
}
