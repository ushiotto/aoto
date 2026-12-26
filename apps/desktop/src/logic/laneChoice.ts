// レーンで選んでいる点: 続いた点の、始めの 1 つと、いま動かしている端。画面だけの状態。点に ID はないので、番号と、そのときの点の数で
// 持つ: 数が変わったら (だれかが足した・消した、Undo した)、番号は別の点を指すので、選んでいないことにする。
import type { Lane } from "./lane";
import { shownCount, type PointSpan } from "./lanePoints";
import type { Direction } from "./trackCommands";

export interface Choice {
  key: string;
  count: number;
  anchor: number;
  head: number;
  /** 足したばかりで、まだ届いていない点の拍。届くまでは、何も選んでいない。 */
  awaited?: number;
}

/** エンベロープの欄で選んでいる点: どの先の、何番めから何番めか (0 始まり)。`count` は、そのときの点の数。 */
export interface PickedPoints {
  lane: string;
  first: number;
  last: number;
  count: number;
}

type Here = Pick<Lane, "key" | "points" | "length">;

export const choose = ({ key, points }: Here, head: number, anchor = head): Choice => ({
  key,
  count: points.length,
  anchor,
  head,
});
/** 足した点が届いたら、それを選ぶ。 */
export const awaiting = ({ key, points }: Here, index: number, beat: number): Choice => ({
  key,
  count: points.length + 1,
  anchor: index,
  head: index,
  awaited: beat,
});

/** 選んだものが、まだそこにあるか。別のレーンを開いた・点の数が変わった・隠れたなら null。 */
export function liveChoice(choice: Choice, { key, points, length }: Here): Choice | null {
  const { awaited, count, anchor, head } = choice;
  if (choice.key !== key) return null;
  if (awaited !== undefined) {
    if (points.length === count - 1) return choice;
    if (points.length !== count || points[head]?.beat !== awaited) return null;
    return { key, count, anchor, head };
  }
  return points.length === count && Math.max(anchor, head) < shownCount(points, length) ? choice : null;
}

/** 選んでいる点。なければ null。 */
export const spanOf = (choice: Choice | null): PointSpan | null =>
  choice === null || choice.awaited !== undefined
    ? null
    : { first: Math.min(choice.anchor, choice.head), last: Math.max(choice.anchor, choice.head) };

/** 隣の点へ移る (`extend` なら、始めの点から、そこまでを選ぶ)。何も選んでいなければ、端の点から。 */
export function neighbour(choice: Choice | null, lane: Here, direction: Direction, extend: boolean): Choice | null {
  const last = shownCount(lane.points, lane.length) - 1;
  if (last < 0) return null;
  if (spanOf(choice) === null || choice === null) return choose(lane, direction === 1 ? 0 : last);
  const head = Math.min(last, Math.max(0, choice.head + direction));
  return choose(lane, head, extend ? choice.anchor : head);
}

/** クリップの中の点を、すべて選ぶ。 */
export function everything(lane: Here): Choice | null {
  const shown = shownCount(lane.points, lane.length);
  return shown === 0 ? null : choose(lane, shown - 1, 0);
}
