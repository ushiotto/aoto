import { useState, useSyncExternalStore } from "react";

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

/** 帯の音作りのつまみを、たたんでいるか。すべてのトラックで 1 つ (ミキサーの行を、どの列でも同じ高さに並べる)。 */
export interface StripFold {
  folded: boolean;
  toggle: () => void;
}

/**
 * 使う人が選ぶまでは、低い窓で下の欄が開いている (`crowded`) あいだだけ、たたむ。1 度選んだら、そのまま (文書が替わるまで)。
 * 画面だけの状態で、プロジェクトには入れない。
 */
export function useStripFold(crowded: boolean): StripFold {
  const low = useSyncExternalStore(watch, isLow);
  const [chosen, choose] = useState<boolean | null>(null);
  const folded = chosen ?? (low && crowded);
  return {
    folded,
    toggle: () => {
      choose(!folded);
    },
  };
}
