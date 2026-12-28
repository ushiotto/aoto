// レーンで選んでいる点: 続いた点の、始めの 1 つと、いま動かしている端。画面だけの状態。自分の操作で動いた点は選んだままで、ほかの
// だれかが並びを変えたら、点の数が同じでも、選んでいないことにする (src/logic/lanePicked.ts)。
import type { Lane } from "./lane";
import type { Alone } from "./action";
import { putPoint } from "./laneCommands";
import { shownCount, type Added, type Points } from "./lanePoints";
import { PickedPoints, trailFrom, type Trail } from "./lanePicked";
import type { Direction } from "./trackCommands";

export interface Choice {
  key: string;
  clip: number;
  anchor: number;
  head: number;
  trail: Trail;
}

type Here = Pick<Lane, "key" | "at" | "points" | "length">;

/** `head` までを選ぶ。前の選択 `from` のあいだに送った操作は、これからも自分のもの (答えは、まだ届いていないかもしれない)。 */
export const choose = (
  { key, at, points }: Here,
  head: number,
  { anchor = head, from }: { anchor?: number; from: Choice | null },
): Choice => ({
  key,
  clip: at.clip,
  anchor,
  head,
  trail: from?.trail.knows(points) === true ? from.trail : trailFrom(points),
});

/** 点を足す操作と、足したあとの並びと、そこで選んでいるもの。通らなければ、選んだものは、なくなる。足せなければ null。 */
export function adding(lane: Lane, next: Added | null): { line: Points; action: Alone; choice: Choice } | null {
  if (next === null) return null;
  const { index, points } = next;
  const { key, at } = lane;
  const trail = trailFrom();
  const { passed, refused } = trail.send(points);
  return {
    line: points,
    action: { alone: putPoint(lane, next), passed, refused },
    choice: { key, clip: at.clip, anchor: index, head: index, trail },
  };
}

/** 選んだものが、まだそこにあるか。別のレーン・知らない並び・隠れたなら null。 */
export function liveChoice(choice: Choice, { key, at, points, length }: Here): Choice | null {
  const { anchor, head, trail } = choice;
  const isHere = choice.key === key && choice.clip === at.clip && Math.max(anchor, head) < shownCount(points, length);
  return isHere && trail.knows(points) ? choice : null;
}

/** 選んでいる点。なければ null。 */
export function pickedBy(choice: Choice | null, lane: Lane): PickedPoints | null {
  if (choice === null) return null;
  const { anchor, head, trail } = choice;
  return PickedPoints.in(lane, { first: Math.min(anchor, head), last: Math.max(anchor, head) }, trail, choice);
}

/** 隣の点へ移る (`extend` なら、始めの点から、そこまでを選ぶ)。何も選んでいなければ、端の点から。 */
export function neighbour(choice: Choice | null, lane: Here, direction: Direction, extend: boolean): Choice | null {
  const last = shownCount(lane.points, lane.length) - 1;
  if (last < 0) return null;
  if (choice === null) return choose(lane, direction === 1 ? 0 : last, { from: null });
  const head = Math.min(last, Math.max(0, choice.head + direction));
  return choose(lane, head, { anchor: extend ? choice.anchor : head, from: choice });
}

/** クリップの中の点を、すべて選ぶ。 */
export function everything(choice: Choice | null, lane: Here): Choice | null {
  const shown = shownCount(lane.points, lane.length);
  return shown === 0 ? null : choose(lane, shown - 1, { anchor: 0, from: choice });
}
