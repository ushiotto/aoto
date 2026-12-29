import { useState } from "react";
import type { LanePick } from "../logic/lane";
import { QUANTIZING, type QuantizeHand } from "../logic/quantize";

/** クリップの欄が覚えておくもの。クリップを替えても、欄がしばらく曲の線の欄に替わっても、同じ。 */
export interface RollMemory {
  /** 見せているエンベロープの先。同じ先がそのトラックにあれば、続けて見せる。 */
  lanes: LanePick;
  /** ノートのそろえ方。 */
  quantize: QuantizeHand;
}

export function useRollMemory(): RollMemory {
  const [shown, show] = useState<string | null>(null);
  const [values, change] = useState(QUANTIZING);
  return { lanes: { shown, show }, quantize: { values, change } };
}
