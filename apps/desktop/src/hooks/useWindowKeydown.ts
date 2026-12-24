import { useEffect, useEffectEvent } from "react";

/** ウィンドウ全体のキー入力を受け取る (ショートカット用)。 */
export function useWindowKeydown(handler: (event: KeyboardEvent) => void): void {
  const onKey = useEffectEvent(handler);
  useEffect(() => {
    window.addEventListener("keydown", onKey);
    return () => {
      window.removeEventListener("keydown", onKey);
    };
  }, []);
}
