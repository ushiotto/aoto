// 点から次の点までの線を曲げる。曲がりは見た目のこと: 上へ引けば、上がる線でも下がる線でも、まっすぐより上を通る。
import type { Direction } from "./trackCommands";
import type { Points, PointSpan } from "./lanePoints";
import { percentEdit } from "./percent";
import { bendOf, curved, HOLD, isLine, LINE } from "./pointShape";
import { DRAG_THRESHOLD } from "./rollMath";

/** キー 1 回ぶんと、⇧ を押したとき。 */
const STEP = 0.05;
const FINE_STEP = 0.01;

/** 曲げられるか: 次の点があって、そこまでが線。段は、先に線にする。 */
export const canBend = (points: Points, index: number): boolean =>
  index + 1 < points.length && isLine(points[index]?.shape);

/** 端で止め、足し算の端数を落とす。 */
const clamped = (bend: number) => Math.min(1, Math.max(-1, Number(bend.toFixed(6))));

/**
 * `span` の線を、どれも、いまの曲がりから `by` (1 % 刻み) だけ曲げる。それぞれが、自分の端 (-1 と 1) で止まる。曲げられない点は、そのまま。
 */
export function bentBy(points: Points, { first, last }: PointSpan, by: number): Points {
  const turn = Number(by.toFixed(2));
  if (turn === 0) return points;
  return points.map((point, index) => {
    const bend = index >= first && index <= last && canBend(points, index) ? bendOf(point.shape) : null;
    return bend === null ? point : { ...point, shape: curved(clamped(bend + turn)) };
  });
}

/** キー 1 回ぶん、上 (1) か下 (-1) へ。 */
export const bentStep = (points: Points, span: PointSpan, direction: Direction, fine: boolean): Points =>
  bentBy(points, span, direction * (fine ? FINE_STEP : STEP));

/** `beat` を通る、曲げられる線の、はじめの点の番号。なければ null。 */
export function lineThrough(points: Points, beat: number): number | null {
  const after = points.findIndex((point) => point.beat > beat);
  return after > 0 && canBend(points, after - 1) ? after - 1 : null;
}

/** 曲がりの欄の文字。正は上へ。 */
export const bendEdit = (points: Points, index: number): string | null => {
  const bend = canBend(points, index) ? bendOf(points[index]?.shape ?? HOLD) : null;
  return bend === null ? null : percentEdit(bend);
};

/** `index` の点から先を、まっすぐに戻したもの。 */
export const straightened = (points: Points, index: number): Points =>
  points.map((point, at) => (at === index && canBend(points, at) ? { ...point, shape: LINE } : point));

/** ⌥ を押しながらの押し 1 回。 */
export interface BendPress {
  grip: number;
  x: number;
  y: number;
  /** ミリ秒。 */
  time: number;
}
const AGAIN_MS = 400;
/** 同じ線の、同じところを、続けて 2 度押したか (ダブルクリック)。 */
export const isAgain = (before: BendPress | null, now: BendPress): boolean =>
  before !== null &&
  before.grip === now.grip &&
  now.time - before.time <= AGAIN_MS &&
  Math.hypot(now.x - before.x, now.y - before.y) < DRAG_THRESHOLD;
