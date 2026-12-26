import { useEffect, useRef, type FocusEvent, type RefObject } from "react";

export interface Heir {
  /** 入れ替わる欄を包む要素に付ける。 */
  ref: RefObject<HTMLDivElement | null>;
  onFocus: () => void;
  onBlur: (e: FocusEvent) => void;
}

/**
 * フォーカスのあった欄が、別の欄に替わった (`key` が変わった) とき、フォーカスを行き場のないままにしない: 替わりの欄に、欄が受け取れ
 * なければマス目に置く。フォーカスが欄の中になかったら、動かさない (マス目を矢印で動いているあいだは、マス目のまま)。
 */
export function useHeir(key: string): Heir {
  const ref = useRef<HTMLDivElement>(null);
  const inside = useRef(false);
  const shown = useRef(key);
  useEffect(() => {
    if (shown.current === key) return;
    shown.current = key;
    if (!inside.current || document.activeElement !== document.body) return;
    inside.current = false;
    const next = ref.current?.querySelector<HTMLElement>("section[tabindex]");
    (next ?? document.querySelector<HTMLElement>("main"))?.focus();
  }, [key]);
  return {
    ref,
    onFocus: () => {
      inside.current = true;
    },
    // 欄ごと消えたときは、ここへは来ない (React は、描き替えのあいだの blur を知らせない)。
    onBlur: ({ currentTarget, relatedTarget }) => {
      inside.current = relatedTarget instanceof Node && currentTarget.contains(relatedTarget);
    },
  };
}
