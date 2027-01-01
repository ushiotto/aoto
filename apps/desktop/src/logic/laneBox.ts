// 画面の位置と、レーンの絵の中の拍・値・点との行き来。
import type { ParamValue } from "../types";
import type { Lane } from "./lane";
import { PLOT, yOf } from "./laneDrawing";
import { lineAt, shownCount, snapped } from "./lanePoints";
import { placeAt, shareAt } from "./window";

export interface At {
  x: number;
  y: number;
}
/** 描いた欄の、画面での位置と大きさ。 */
export interface Box extends At {
  width: number;
  height: number;
}

/** 点を掴める近さ (px)。 */
const REACH = 7;

/** 絵の高さ ({@link PLOT}) の中の縦の長さは、画面で何 px か。低い窓では、欄が低い (src/styles/lane.css)。 */
const inPixels = (height: number, box: Box) => (height * box.height) / PLOT.height;

/** 欄の中の位置。`y` は、絵の高さ ({@link PLOT}) の中で。 */
export const inside = (at: At, box: Box): At => ({
  x: at.x - box.x,
  y: box.height > 0 ? ((at.y - box.y) * PLOT.height) / box.height : 0,
});
export const beatAt = (x: number, box: Box, { sight }: Pick<Lane, "sight">) =>
  box.width > 0 ? placeAt(sight, x / box.width) : sight.start;
const heightAt = (y: number) => 1 - (y - PLOT.pad) / (PLOT.height - 2 * PLOT.pad);

/** 位置 `at` でいちばん近い、掴める点。なければ null。 */
export function hit({ points, length, scale, sight }: Lane, at: At, box: Box): number | null {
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
