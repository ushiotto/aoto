// レーンをポインターで動かす: どの点を掴んだか、どこへ動かしたか、離したら何を送るか。動かしているあいだは画面だけを変え、離したときに
// Command を 1 つだけ送る (はじめの 1 点でエンベロープができるときも、Undo の 1 段)。
import type { ParamValue } from "../types";
import type { Alone } from "./action";
import { sameLane, type Lane } from "./lane";
import { choose, pickedBy, type Choice } from "./laneChoice";
import { movePoints } from "./laneCommands";
import { PLOT, yOf } from "./laneDrawing";
import type { PickedPoints } from "./lanePicked";
import {
  added,
  lineAt,
  samePoints,
  shifted,
  shownCount,
  snapped,
  type Added,
  type Points,
  type PointSpan,
} from "./lanePoints";
import { DRAG_THRESHOLD } from "./rollMath";
import { placeAt, shareAt } from "./window";

interface At {
  x: number;
  y: number;
}
/** 描いた欄の、画面での位置と大きさ。 */
export interface Box extends At {
  width: number;
  height: number;
}

export interface LaneDrag extends PointSpan {
  /** 掴んだときのレーン。点か長さが変わったら、ドラッグは終わる。 */
  seen: Lane;
  /** 掴んだ点。点を足すドラッグなら null: まだどこにもない点は、番号では指せない。 */
  picked: PickedPoints | null;
  /** 押したあとの選択。 */
  choice: Choice | null;
  /** 動かすもとの並び: 点を足すドラッグなら、足した点が入っている。 */
  from: Points;
  /** 掴んだ 1 点の番号。 */
  grip: number;
  at: At;
  /** 押したところの拍。動かすあいだに拡大しても、掴んだ点はポインターの下にある。 */
  beat: number;
  moved: boolean;
  to: Points;
}

/** 点を掴める近さ (px)。 */
const REACH = 7;

/** 絵の高さ ({@link PLOT}) の中の縦の長さは、画面で何 px か。低い窓では、欄が低い (src/styles/lane.css)。 */
const inPixels = (height: number, box: Box) => (height * box.height) / PLOT.height;

/** 欄の中の位置。`y` は、絵の高さ ({@link PLOT}) の中で。 */
const inside = (at: At, box: Box): At => ({
  x: at.x - box.x,
  y: box.height > 0 ? ((at.y - box.y) * PLOT.height) / box.height : 0,
});
const beatAt = (x: number, box: Box, { sight }: Pick<Lane, "sight">) =>
  box.width > 0 ? placeAt(sight, x / box.width) : sight.start;
const heightAt = (y: number) => 1 - (y - PLOT.pad) / (PLOT.height - 2 * PLOT.pad);

/** 位置 `at` でいちばん近い、掴める点。なければ null。 */
function hit({ points, length, scale, sight }: Lane, at: At, box: Box): number | null {
  let best: { index: number; away: number } | null = null;
  for (const [index, point] of points.slice(0, shownCount(points, length)).entries()) {
    const dx = shareAt(sight, point.beat) * box.width - at.x;
    const dy = inPixels(yOf(scale.heightOf(point.value)) - at.y, box);
    const away = Math.hypot(dx, dy);
    if (Math.abs(dx) <= REACH && Math.abs(dy) <= REACH && away < (best?.away ?? Infinity)) best = { index, away };
  }
  return best?.index ?? null;
}

/** 位置の下の、拍と値。線のすぐ上なら、線の値 (そこに足しても、音は変わらない)。 */
export function under(lane: Lane, pointer: At, box: Box, fine: boolean): { beat: number; value: ParamValue } {
  const at = inside(pointer, box);
  const beat = snapped(beatAt(at.x, box, lane), lane.length, fine, lane.step);
  const line = lineAt(lane.points, beat, lane.scale, lane.length)?.value ?? lane.stored;
  const near = Math.abs(inPixels(yOf(lane.scale.heightOf(line)) - at.y, box)) <= REACH;
  return { beat, value: near ? line : lane.scale.valueAt(heightAt(at.y), fine) };
}

/**
 * 欄を押した。点の上なら、それを掴む (選んである点の 1 つなら、まとめて)。`shift` なら、選んである点からそこまでを掴む。
 * 点のないところなら、そこに足す点を掴む (`shift` なら、細かい格子で)。
 */
export function pressLane(lane: Lane, choice: Choice | null, pointer: At, box: Box, shift: boolean): LaneDrag | null {
  const { points, scale } = lane;
  const start = { seen: lane, at: pointer, beat: beatAt(inside(pointer, box).x, box, lane), moved: false };
  const place = under(lane, pointer, box, shift);
  const near = hit(lane, inside(pointer, box), box);
  // 格子の同じところに、もう点があれば、それを掴む (上に重ねて、値を替えてしまわない)。
  const grip = near ?? points.findIndex(({ beat }) => beat === place.beat);
  if (grip === -1) {
    const next = added(points, place.beat, place.value, scale);
    if (next === null) return null;
    const { index } = next;
    return {
      ...start,
      first: index,
      last: index,
      grip: index,
      picked: null,
      choice,
      from: next.points,
      to: next.points,
    };
  }
  const chosen = pickedBy(choice, lane);
  const within = chosen !== null && grip >= chosen.first && grip <= chosen.last;
  const anchor = shift && chosen !== null ? choice?.anchor : undefined;
  const next =
    within && !shift ? choice : choose(lane, grip, { from: choice, ...(anchor === undefined ? {} : { anchor }) });
  const picked = pickedBy(next, lane);
  return (
    picked && { ...start, first: picked.first, last: picked.last, grip, picked, choice: next, from: points, to: points }
  );
}

/** 続けられるか: 同じクリップの同じレーンが開いていて、点もクリップの長さも、掴んだときのまま。 */
export const liveLaneDrag = (drag: LaneDrag, lane: Lane): LaneDrag | null =>
  sameLane(drag.seen, lane) && drag.seen.length === lane.length && samePoints(drag.seen.points, lane.points)
    ? drag
    : null;

/** 動かした。時間は格子に合わせ (`fine` なら細かく)、少し動くまでは、上下にも動かない (選ぶだけの押しで、値を変えない)。`now` は、いま見えている範囲と格子。 */
export function dragLane(
  drag: LaneDrag,
  pointer: At,
  box: Box,
  fine: boolean,
  now: Pick<Lane, "sight" | "step"> = drag.seen,
): LaneDrag {
  const { scale, length } = drag.seen;
  const [dx, dy] = [pointer.x - drag.at.x, pointer.y - drag.at.y];
  const moved = drag.moved || Math.hypot(dx, dy) >= DRAG_THRESHOLD;
  if (!moved) return drag;
  const scaled = box.height > 0 ? (dy * PLOT.height) / box.height : 0;
  const by = {
    beats: beatAt(inside(pointer, box).x, box, now) - drag.beat,
    step: now.step,
    height: Math.abs(dy) < DRAG_THRESHOLD ? 0 : -scaled / (PLOT.height - 2 * PLOT.pad),
  };
  return { ...drag, moved, to: shifted(drag.from, drag, by, length, fine, scale) };
}

/** 点を足していたなら、足した並び。 */
export const addedBy = ({ picked, to, first }: LaneDrag): Added | null =>
  picked === null ? { points: to, index: first } : null;
/** 離したときに送る、点を動かす操作。押しただけ・何も変わらない・足していたなら null。 */
export const dropLane = ({ picked, to }: LaneDrag): Alone | null => picked && movePoints(picked, to);
