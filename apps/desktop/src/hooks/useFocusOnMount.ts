import { useEffect, useRef, type RefObject } from "react";

/** 現れたときにフォーカスを移す要素の ref。入力欄なら中身をすべて選ぶ (そのまま打てば置き換わる)。 */
export function useFocusOnMount<T extends HTMLElement>(): RefObject<T | null> {
  const ref = useRef<T>(null);
  useEffect(() => {
    const element = ref.current;
    element?.focus();
    if (element instanceof HTMLInputElement) element.select();
  }, []);
  return ref;
}
