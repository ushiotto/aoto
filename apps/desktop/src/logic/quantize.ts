// ノートを格子にそろえる操作 (ピアノロールの Quant… の欄と ⌘U)。どこへ寄せるかはアプリが決める。ここは、することがあるかだけを見る。DOM に依存しない。
import { QUANTIZE_GRIDS } from "../parameters";
import type { Note, QuantizeGrid } from "../types";
import type { ScreenCommand } from "./action";
import { named, refs, type ClipTarget } from "./rollDrag";
import type { Direction } from "./trackCommands";

/** そろえ方。この窓が覚えているだけで、プロジェクトには入らない。 */
export interface Quantizing {
  grid: QuantizeGrid;
  /** どれだけ寄せるか (%)。 */
  percent: number;
  /** 終わりも寄せる。 */
  ends: boolean;
}
/** いまのそろえ方と、それを替える口。 */
export interface QuantizeHand {
  values: Quantizing;
  change: (values: Quantizing) => void;
}
export const QUANTIZING: Quantizing = { grid: "1/16", percent: 100, ends: false };

/** 選べる格子。並びと間隔は、アプリの表のまま。 */
export const GRIDS: readonly QuantizeGrid[] = QUANTIZE_GRIDS.map(({ grid }) => grid);

const PERCENT_STEP = 10;
/** 寄せる量を、1 つ上げる・下げる。 */
export const steppedPercent = (now: Quantizing, direction: Direction): Quantizing => ({
  ...now,
  percent: Math.max(0, Math.min(100, now.percent + direction * PERCENT_STEP)),
});

/** 格子の上か。丸めでしかない差は、ずれに数えない。 */
const isOn = (beat: number, step: number): boolean => Math.abs(beat / step - Math.round(beat / step)) < 1e-9;

/**
 * `notes` を格子に寄せる。どれも動かないなら null: 何も変えない依頼も、アプリは Undo の 1 段に数えるので、送らない。
 */
export function quantizeCommand(
  target: ClipTarget,
  notes: readonly Note[],
  { grid, percent, ends }: Quantizing,
): ScreenCommand | null {
  // 表に無い格子 (無いはず) なら、乗っているとは言えないので、送る。
  const step = QUANTIZE_GRIDS.find((one) => one.grid === grid)?.beats ?? Number.NaN;
  const stays = notes.every(({ start, length }) => isOn(start, step) && (!ends || isOn(start + length, step)));
  return percent === 0 || stays
    ? null
    : { type: "notes_quantize", ...refs(target), notes: named(notes), grid, amount: percent / 100, ends };
}
