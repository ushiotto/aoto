import { useState } from "react";
import type { LanePick } from "../logic/lane";
import type { NoteGrid } from "../logic/noting";
import { QUANTIZING, type QuantizeHand } from "../logic/quantize";

/** クリップの欄が覚えておくもの。クリップを替えても、欄がしばらく曲の線の欄に替わっても、同じ。 */
export interface RollMemory {
  /** 見せているエンベロープの先。同じ先がそのトラックにあれば、続けて見せる。 */
  lanes: LanePick;
  /** ノートのそろえ方。 */
  quantize: QuantizeHand;
  /** 弾いた音を録るときに、寄せる格子。 */
  noteGrid: { value: NoteGrid; change: (grid: NoteGrid) => void };
}

export function useRollMemory(): RollMemory {
  const [shown, show] = useState<string | null>(null);
  const [values, change] = useState(QUANTIZING);
  const [grid, changeGrid] = useState<NoteGrid>("none");
  return {
    lanes: { shown, show },
    quantize: { values, change },
    noteGrid: { value: grid, change: changeGrid },
  };
}
