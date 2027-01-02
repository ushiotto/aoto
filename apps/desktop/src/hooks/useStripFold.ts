import { useMemo, useState, useSyncExternalStore } from "react";
import type { StripFold } from "../logic/session";

/** 帯のつまみを出したままでは、下の欄に、クリップの波形とつまみの入る高さが残らない窓。 */
const LOW_WINDOW = "(max-height: 779px)";

const isLow = () => matchMedia(LOW_WINDOW).matches;
function watch(changed: () => void): () => void {
  const query = matchMedia(LOW_WINDOW);
  query.addEventListener("change", changed);
  return () => {
    query.removeEventListener("change", changed);
  };
}

/** 窓が低いか。 */
export const useLowWindow = (): boolean => useSyncExternalStore(watch, isLow);

/**
 * 使う人が選ぶまでは、低い窓で、下の欄か、知らせの並ぶ設定の欄が開いている (`crowded`) あいだだけ、たたむ。1 度選んだら、そのまま (文書が替わるまで)。
 * 画面だけの状態で、プロジェクトには入れない。
 */
export function useStripFold(crowded: boolean): StripFold {
  const low = useLowWindow();
  const [chosen, choose] = useState<boolean | null>(null);
  const folded = chosen ?? (low && crowded);
  // 変わらなければ同じもの: マス目を描き直さない。
  return useMemo(
    () => ({
      folded,
      toggle: () => {
        choose(!folded);
      },
    }),
    [folded],
  );
}
