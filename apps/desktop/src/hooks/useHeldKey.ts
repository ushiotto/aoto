import { useCallback, useRef } from "react";
import { fieldOf, type Seen } from "../logic/keyFocus";
import type { Verdict } from "../logic/pressInput";
import { isAnother, pressesButtons, repeats, type PressedOn } from "../logic/heldKey";
import { partNameOf, PRESS_INPUT } from "./usePresses";

/** ボタンを押すキーなら、いまその下にあるボタンと操作。 */
function pressedOn({ key, target }: KeyboardEvent): PressedOn<HTMLElement> | null {
  const button = target instanceof Element ? target.closest<HTMLElement>("button") : null;
  return button !== null && pressesButtons(key) ? { key, button, operation: button.dataset["operation"] } : null;
}

/**
 * 押したままのキーに、押し下げたときのボタンの、そのときの操作だけを押させる (決まりは src/logic/heldKey.ts)。割り当ての
 * 先の部品の上なら、だれのものかも、押し下げたときに決まる (src/logic/pressInput.ts)。返す関数は、キーが下がるたび (`path` は、フォーカスの
 * あるところ)・上がるたびに呼ぶ。`swallow` か false なら、ブラウザにもボタンを押させない。`taken` は、キーを登録簿の操作が使ったときに呼ぶ:
 * 押したままでも、放しても、ボタンは押さない。
 */
export function useHeldKey() {
  const held = useRef<PressedOn<HTMLElement> | null>(null);
  const down = useCallback((event: KeyboardEvent, path: readonly Seen[]): Verdict => {
    const field = fieldOf(path);
    const verdict = field === "text" ? "pass" : PRESS_INPUT.keyDown(event, partNameOf(event.target), field);
    const now = pressedOn(event);
    if (event.repeat) {
      const goesOn = now === null || (repeats(now.operation) && !isAnother(held.current, now));
      return goesOn ? verdict : "swallow";
    }
    held.current = now;
    return verdict;
  }, []);
  const up = useCallback((event: KeyboardEvent): boolean => {
    PRESS_INPUT.keyUp(event.key);
    const now = pressedOn(event);
    const same = now === null || !isAnother(held.current, now);
    held.current = null;
    return same;
  }, []);
  const taken = useCallback(() => {
    held.current = null;
  }, []);
  return { down, up, taken };
}
