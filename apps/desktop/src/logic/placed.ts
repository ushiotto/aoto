// 曲に置いたもののうち、ある拍で鳴るものと、それが動かす値。DOM に依存しない。
import type { PlacedClipSummary, PlacementSummary } from "../types";
import { laneKey } from "./laneValues";

/** 拍 `beat` で鳴る配置。`placements` は、始まりの順で、重ならない。すき間なら null。 */
export function placementAt(placements: readonly PlacementSummary[], beat: number): PlacementSummary | null {
  let [from, to] = [0, placements.length];
  while (from < to) {
    const middle = Math.floor((from + to) / 2);
    if ((placements[middle]?.start ?? Infinity) <= beat) from = middle + 1;
    else to = middle;
  }
  const own = placements[from - 1];
  return own !== undefined && beat < own.end ? own : null;
}

/** 配置の中の線。鳴る範囲に点のない線 (`silent`) は、何も動かさない (`sounds` が偽)。 */
export function placedLines({ lines = [], silent = [] }: PlacedClipSummary) {
  const still = new Set(silent.map((target) => laneKey(target)));
  return lines.map((target) => ({ target, sounds: !still.has(laneKey(target)) }));
}
