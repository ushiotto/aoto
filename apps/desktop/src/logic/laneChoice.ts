// レーンで選んでいる点: 続いた点の、始めの 1 つと、いま動かしている端。画面だけの状態。自分の操作で動いた点は選んだままで、ほかの
// だれかが並びを変えたら、点の数が同じでも、選んでいないことにする (src/logic/lanePicked.ts)。
import type { Lane } from "./lane";
import { putPoint } from "./laneCommands";
import { samePoints, shownCount, type Added, type Points } from "./lanePoints";
import { PickedPoints, trailFrom, type Trail } from "./lanePicked";
import type { Direction } from "./trackCommands";

export interface Choice {
  key: string;
  clip: number;
  anchor: number;
  head: number;
  trail: Trail;
  /** 足したばかりで、まだ届いていないなら、足す前の並び。届くまでは、何も選んでいない。 */
  awaited?: Points;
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

/** 点を足す Command と、届いたらその点を選ぶための、待っている選択。足せなければ null。 */
export function adding(choice: Choice | null, lane: Lane, next: Added | null) {
  // ダブルクリックの 2 度めは、同じ点を足す: 1 度めが、もう向かっている。
  if (next === null || (choice?.awaited !== undefined && choice.trail.knows(next.points))) return null;
  const command = putPoint(lane, next);
  if (command === null) return null;
  const { index, points } = next;
  const { key, at, points: awaited } = lane;
  const waiting: Choice = { key, clip: at.clip, anchor: index, head: index, trail: trailFrom(points), awaited };
  return { command, waiting };
}

/** 選んだものが、まだそこにあるか。足した点が届いたら、ふつうに選んだものになる。別のレーン・知らない並び・隠れたなら null。 */
export function liveChoice(choice: Choice, { key, at, points, length }: Here): Choice | null {
  const { awaited, anchor, head, trail } = choice;
  if (choice.key !== key || choice.clip !== at.clip) return null;
  if (trail.knows(points)) {
    if (Math.max(anchor, head) >= shownCount(points, length)) return null;
    return awaited === undefined ? choice : { key, clip: at.clip, anchor, head, trail };
  }
  return awaited !== undefined && samePoints(awaited, points) ? choice : null;
}

/** 選んでいる点。なければ null。 */
export function pickedBy(choice: Choice | null, lane: Lane): PickedPoints | null {
  if (choice === null || choice.awaited !== undefined) return null;
  const { anchor, head, trail } = choice;
  return PickedPoints.in(lane, { first: Math.min(anchor, head), last: Math.max(anchor, head) }, trail, choice);
}

/** 隣の点へ移る (`extend` なら、始めの点から、そこまでを選ぶ)。何も選んでいなければ、端の点から。 */
export function neighbour(choice: Choice | null, lane: Here, direction: Direction, extend: boolean): Choice | null {
  const last = shownCount(lane.points, lane.length) - 1;
  if (last < 0) return null;
  if (choice === null || choice.awaited !== undefined) return choose(lane, direction === 1 ? 0 : last, { from: null });
  const head = Math.min(last, Math.max(0, choice.head + direction));
  return choose(lane, head, { anchor: extend ? choice.anchor : head, from: choice });
}

/** クリップの中の点を、すべて選ぶ。 */
export function everything(choice: Choice | null, lane: Here): Choice | null {
  const shown = shownCount(lane.points, lane.length);
  return shown === 0 ? null : choose(lane, shown - 1, { anchor: 0, from: choice });
}
