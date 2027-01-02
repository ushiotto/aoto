import { useState } from "react";
import type { ScreenTarget } from "../logic/mapTargets";
import { useMoved } from "./useMoving";

interface Now {
  /** しまってある値 (掴んでいれば、掴んでいる値)。 */
  value: number;
  /** 手が値を持っているか: 掴んでいるか、エンベロープを上書きしている。しまってある値が、鳴っている値。 */
  byHand: boolean;
}

/**
 * 数のつまみが見せる値: 線が動かしていれば、いま鳴っている値。しまってある値は、`stored` にある (動かしていなければ null)。
 *
 * 読み上げ (`said`) は、フォーカスのあるあいだ、来たときの値のまま: 曲が進むたびに、言い直さない。
 */
export function useShownValue(map: ScreenTarget | undefined, { value, byHand }: Now) {
  const moved = useMoved(map);
  const [met, setMet] = useState<number | null>(null);
  const heard = byHand || typeof moved !== "number" ? null : moved;
  return {
    shown: heard ?? value,
    stored: heard === null ? null : value,
    said: heard === null ? value : (met ?? heard),
    focus: {
      onFocus: () => {
        setMet(heard);
      },
      onBlur: () => {
        setMet(null);
      },
    },
  };
}
