import { useCallback, useRef } from "react";
import { isAnother, pressesButtons, repeats, type PressedOn } from "../logic/heldKey";

/** ボタンを押すキーなら、いまその下にあるボタンと操作。 */
function pressedOn({ key, target }: KeyboardEvent): PressedOn<HTMLElement> | null {
  const button = target instanceof Element ? target.closest<HTMLElement>("button") : null;
  return button !== null && pressesButtons(key) ? { key, button, operation: button.dataset["operation"] } : null;
}

/**
 * 押したままのキーに、押し下げたときのボタンの、そのときの操作だけを押させる (決まりは src/logic/heldKey.ts)。返す関数は、キーが
 * 下がるたび・上がるたびに呼び、false なら、ブラウザにもボタンを押させない。
 */
export function useHeldKey() {
  const held = useRef<PressedOn<HTMLElement> | null>(null);
  const down = useCallback((event: KeyboardEvent): boolean => {
    const now = pressedOn(event);
    if (event.repeat) return now === null || (repeats(now.operation) && !isAnother(held.current, now));
    held.current = now;
    return true;
  }, []);
  const up = useCallback((event: KeyboardEvent): boolean => {
    const now = pressedOn(event);
    const same = now === null || !isAnother(held.current, now);
    held.current = null;
    return same;
  }, []);
  return { down, up };
}
