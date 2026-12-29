// エンジンの答えの表 (LFO が揺らした値) を、テストで使う形にする。画面の式の答え合わせだけに使い、アプリには入れない。
import { LFO_SWINGS } from "../bindings/LFO_SWINGS";
import { laneKey } from "../logic/laneValues";
import type { LaneTarget } from "../logic/laneScale";
import { travelOf, type Pull, type Travel } from "../logic/lfoWave";

export function travel(target: LaneTarget): Travel {
  const found = travelOf(target);
  if (found === null) throw new Error("数の先ではありません");
  return found;
}

/** 答え 1 組。`pulls` は、その先を動かす LFO だけ。 */
export const SWINGS = LFO_SWINGS.map((row) => ({
  name: row.name,
  base: row.base,
  lfos: row.lfos,
  points: row.points,
  own: travel(row.target),
  pulls: row.lfos.flatMap((lfo, at) =>
    lfo.targets
      .filter(({ target }) => laneKey(target) === laneKey(row.target))
      .map(({ depth }): Pull => ({ number: at + 1, lfo, depth })),
  ),
}));

/** 32-bit に丸めた値と、級数で求めたサインの分だけ許す。 */
export const near = (found: number | null, value: number): boolean =>
  found !== null && Math.abs(found - value) <= 1e-6 * Math.max(1, Math.abs(value));
