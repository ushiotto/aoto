// ノートを格子にそろえる操作 (ピアノロールの Quant… の欄と ⌘U)。どこへ寄せるかはアプリが決める。ここは、することがあるかだけを見る。DOM に依存しない。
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

/** 格子の間隔 (拍)。 */
const STEPS: Readonly<Record<QuantizeGrid, number>> = {
  "1/1": 4,
  "1/2": 2,
  "1/4": 1,
  "1/8": 1 / 2,
  "1/16": 1 / 4,
  "1/32": 1 / 8,
  "1/2t": 4 / 3,
  "1/4t": 2 / 3,
  "1/8t": 1 / 3,
  "1/16t": 1 / 6,
  "1/32t": 1 / 12,
};
export const GRIDS: readonly QuantizeGrid[] = [
  "1/1",
  "1/2",
  "1/4",
  "1/8",
  "1/16",
  "1/32",
  "1/2t",
  "1/4t",
  "1/8t",
  "1/16t",
  "1/32t",
];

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
  const step = STEPS[grid];
  const stays = notes.every(({ start, length }) => isOn(start, step) && (!ends || isOn(start + length, step)));
  return percent === 0 || stays
    ? null
    : { type: "notes_quantize", ...refs(target), notes: named(notes), grid, amount: percent / 100, ends };
}
