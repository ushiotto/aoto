import { useLayoutEffect, useRef, type FocusEvent, type RefObject } from "react";
import { heirIn } from "../logic/heir";
import { PART_ATTRIBUTE } from "../logic/lfo";
import { PRESS_INPUT } from "./usePresses";

export interface Heir<Root> {
  ref: RefObject<Root | null>;
  onFocus: (e: FocusEvent) => void;
  onBlur: () => void;
}

/**
 * 並んだ部品 `parts` (上から順) のどれかが、フォーカスを持ったまま消えたら (ボタンでも、キーでも、CLI でも)、その隣へ移す。
 * 同じ名前の部品が別のものに替わったときは、替わったほうへ移す。消えたのではなく、使う人が外したフォーカスは、呼び戻さない。押したままのキーは、放すまで、継いだ隣には効かない。
 */
export function useHeir<Root extends HTMLElement>(parts: readonly string[]): Heir<Root> {
  const ref = useRef<Root>(null);
  const held = useRef<string | null>(null);
  const before = useRef(parts);
  useLayoutEffect(() => {
    const was = before.current;
    before.current = parts;
    if (held.current === null || (document.activeElement !== null && document.activeElement !== document.body)) return;
    const next = parts.includes(held.current) ? held.current : heirIn(was, parts, held.current);
    held.current = null;
    PRESS_INPUT.handedOn();
    const box = ref.current?.querySelector(`[${PART_ATTRIBUTE}="${next}"]`);
    box?.querySelector<HTMLElement>('[role="slider"], button:not(:disabled), select')?.focus();
  });
  return {
    ref,
    onFocus: ({ target }) => {
      held.current = target.closest(`[${PART_ATTRIBUTE}]`)?.getAttribute(PART_ATTRIBUTE) ?? null;
    },
    onBlur: () => {
      held.current = null;
    },
  };
}
