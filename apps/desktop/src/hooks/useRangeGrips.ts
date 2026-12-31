import type { CutChoices } from "../logic/tableCut";
import { dragged, stepped, type CutRange, type RangeSide } from "../logic/tableRange";
import { useKeyTarget } from "./useKeyTarget";
import { useLineDrag, type LineDrag, type Pointer } from "./useLineDrag";

interface Drag {
  side: RangeSide;
  /** 掴んだときの範囲。 */
  from: CutRange;
  x: number;
  to: Partial<CutChoices>;
}

export interface RangeGrips {
  /** 掴んでいる端。 */
  holding: RangeSide | null;
  /** 離すまでの、途中の姿。 */
  moving: Partial<CutChoices> | null;
  grab: (e: Pointer, side: RangeSide) => void;
  handlers: LineDrag<Drag>["handlers"];
}

/** 波形の枠。掴んだつまみは、枠の中にある。 */
const plotOf = (e: Pointer): DOMRect => (e.currentTarget.parentElement ?? e.currentTarget).getBoundingClientRect();

/** 範囲の両端のドラッグ。離したときにだけ `choose` を呼ぶ。範囲が替わったら、途中のドラッグは終わる。 */
export function useRangeGrips(range: CutRange, inset: number, choose: (to: Partial<CutChoices>) => void): RangeGrips {
  const isHeld = ({ from }: Drag) =>
    from.start === range.start && from.end === range.end && from.frames === range.frames;
  const { drag, grab, handlers } = useLineDrag<Partial<CutChoices>, Drag, null>({
    way: { send: choose },
    area: plotOf,
    live: (held) => (isHeld(held) ? held : null),
    to: (held, e, box) => ({
      ...held,
      to: dragged(held.from, held.side, e.clientX - held.x, box.width - 2 * inset),
    }),
    // 押しただけなら、選び直さない。
    drop: (last) => (Object.keys(last.to).length === 0 ? null : { to: last.to, action: null }),
  });
  return {
    holding: drag?.side ?? null,
    moving: drag?.to ?? null,
    grab: (e, side) => {
      if (e.button === 0) grab(e, { side, from: range, x: e.clientX, to: {} });
    },
    handlers,
  };
}

/** フォーカスのある端を、矢印で動かす。 */
export function useRangeKeys(range: CutRange, side: RangeSide, choose: (to: Partial<CutChoices>) => void) {
  const step = (direction: 1 | -1, fine: boolean) => () => {
    choose(stepped(range, side, direction, fine));
  };
  return useKeyTarget({
    move_next: step(1, false),
    move_back: step(-1, false),
    fine_next: step(1, true),
    fine_back: step(-1, true),
  });
}
