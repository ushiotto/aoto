// LFO の形と、揺らした値。式は Rust のもの (crates/aoto-engine/src/lfo.rs) が正で、lfoWave.test.ts が、エンジンの答えの表
// (src/bindings/LFO_SWINGS.ts) と突き合わせる。DOM にも時計にも依存しない。
import { MIX_PARAMETERS } from "../parameters";
import type { Lfo } from "../types";
import { descriptor, numberRange } from "./chain";
import { gaugedOf, type LaneTarget } from "./laneScale";
import type { Moment } from "./playhead";

/** つまみの端から端までと、対数か。 */
export interface Travel {
  min: number;
  max: number;
  log: boolean;
}

/** つまみ 1 つを動かす LFO 1 つ。 */
export interface Pull {
  /** トラックの中の番号 (1 始まり)。 */
  number: number;
  lfo: Lfo;
  depth: number;
}

/** `target` の端から端まで。数でないもの (選択肢) は null。 */
export function travelOf(target: LaneTarget): Travel | null {
  const range = numberRange(gaugedOf(target));
  if (range === null) return null;
  const { min, max } = range;
  const own =
    target.type === "device_param"
      ? descriptor(target.param)
      : MIX_PARAMETERS[target.type === "track_mix" ? target.param : "volume_db"];
  return { min, max, log: own.scaling === "logarithmic" && min > 0 };
}

const inside = ({ min, max }: Travel, value: number) => value >= min && value <= max;

/** `base` から、端から端までの `share` (負なら下へ) だけ動いて、範囲に収めたところ。範囲の外 (オフ) からは、動かない。 */
export function shift(travel: Travel, base: number, share: number): number {
  if (share === 0 || !inside(travel, base)) return base;
  const { min, max, log } = travel;
  const to = log ? base * (max / min) ** share : base + share * (max - min);
  return Math.min(max, Math.max(min, to));
}

const U64 = (1n << 64n) - 1n;
/** 種と周から決まる、でたらめな値 (-1 から 1)。splitmix64。 */
function drawn(seed: number, cycle: number): number {
  let x = (BigInt(cycle) + (BigInt(seed) << 32n) + 0x9e3779b97f4a7c15n) & U64;
  x = ((x ^ (x >> 30n)) * 0xbf58476d1ce4e5b9n) & U64;
  x = ((x ^ (x >> 27n)) * 0x94d049bb133111ebn) & U64;
  x ^= x >> 31n;
  return (Number(x >> 32n) / 0xffffffff) * 2 - 1;
}

/** LFO の居どころを決めるもの: 曲の拍と、再生を始めてから鳴らした秒。 */
type Now = Pick<Moment, "beats" | "played">;

/** `now` での、形の値 (-1 から 1)。1 つに決まらなければ null: 秒の速さで、鳴らした長さが分からないか、ノートごとに違うとき。 */
export function levelAt({ shape, rate, start, phase: offset, seed }: Lfo, now: Now): number | null {
  if (start === "note") return null;
  if ("hz" in rate && now.played === null) return null;
  const gone = "beats" in rate ? now.beats / rate.beats : (now.played ?? 0) * rate.hz;
  const turns = gone + (offset % 1);
  const cycle = Math.floor(turns);
  const phase = turns - cycle;
  switch (shape) {
    case "sine":
      return Math.sin(phase * 2 * Math.PI);
    case "triangle":
      return 1 - 4 * Math.abs(((phase + 0.25) % 1) - 0.5);
    case "saw_up":
      return 2 * phase - 1;
    case "saw_down":
      return 1 - 2 * phase;
    case "square":
      return phase < 0.5 ? 1 : -1;
    case "sample_hold":
      return drawn(seed, cycle);
    default:
      return shape satisfies never;
  }
}

/** もとの値 `base` を、`now` のぶん揺らした値。どこにいるか分からない LFO が混じっていれば null。 */
export function swungAt(pulls: readonly Pull[], travel: Travel, base: number, now: Now): number | null {
  let sum = 0;
  for (const { lfo, depth } of pulls) {
    if (depth === 0) continue;
    const level = levelAt(lfo, now);
    if (level === null) return null;
    sum += depth * level;
  }
  return shift(travel, base, sum);
}

/** 揺れの届くところ: 量を全部足して、範囲に収めた下と上。 */
export function reachOf(pulls: readonly Pull[], travel: Travel, base: number): { low: number; high: number } {
  const sum = pulls.reduce((all, { depth }) => all + Math.abs(depth), 0);
  return { low: shift(travel, base, -sum), high: shift(travel, base, sum) };
}
