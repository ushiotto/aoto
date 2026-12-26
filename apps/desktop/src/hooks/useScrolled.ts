import { useEffect, useEffectEvent } from "react";

/** 窓の中のどこかのスクロールを聞く。戻り値を呼ぶと、やめる。 */
function listen(onScroll: () => void): () => void {
  // スクロールの知らせは窓まで上がってこないので、下りる途中で受け取る。
  window.addEventListener("scroll", onScroll, true);
  return () => {
    window.removeEventListener("scroll", onScroll, true);
  };
}

/**
 * どこかがスクロールしたことを、`active` のあいだだけ知らせる: ポインターを止めたままでも、その下のものが変わる。
 * ポインターの動きは `usePointerHold` が知らせる。
 */
export function useScrolled(active: boolean, scrolled: () => void): void {
  const onScroll = useEffectEvent(scrolled);
  useEffect(() => (active ? listen(onScroll) : undefined), [active]);
}
