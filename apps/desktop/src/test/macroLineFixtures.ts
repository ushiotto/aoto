// マクロの線のテストの、ラックとトラック: フィルターの Cutoff と Resonance を回すマクロ「Push」。
import type { Override } from "../types";
import type { LaneTarget } from "../logic/laneScale";
import { drawn } from "./laneFixtures";
import { present } from "./present";
import { chainOfRack, macroOf, rackOf } from "./rackFixtures";

export const MACRO: LaneTarget = { type: "macro", macro: 80 };
export const RESONANCE: Override["target"] = { type: "device_param", device: 1004, param: "resonance" };
const targets = [
  { device: 1004, param: "cutoff_hz" as const, from: 200, to: 2000 },
  { device: 1004, param: "resonance" as const, from: 0, to: 1 },
];
export const RACKS = [
  { ...rackOf(70, chainOfRack(71, [1004])), macros: [macroOf(80, targets, { name: "Push", value: 0.5 })] },
];
export const named = (...all: LaneTarget[]) => all.map((target) => ({ target, sounds: true }));

/** 曲に線 `lines` のあるトラック。 */
export function song(...lines: LaneTarget[]) {
  const own = drawn([]);
  const [bass, ...rest] = own.tracks;
  const drawnLines = lines.map((target) => ({ at: 0, target, points: 1 }));
  return { ...own, tracks: [{ ...present(bass), racks: RACKS, lines: drawnLines }, ...rest] };
}
export const MACRO_NAME = "macro/id:10/id:80";
