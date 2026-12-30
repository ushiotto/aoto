// フォローアクションの、クリップ (src/logic/follow.ts) とシーン (src/logic/sceneFollow.ts) に共通の読み方。DOM に依存しない。
import type { ClipId, FollowDeed } from "../types";
import type { Direction } from "./trackCommands";

/** 名指しのほかの、すること。 */
export type Plain = Exclude<FollowDeed<ClipId>["type"], "clip">;

export const PLAIN_LABELS: Readonly<Record<Plain, string>> = {
  nothing: "続ける",
  again: "頭から",
  stop: "止める",
  next: "次へ",
  previous: "前へ",
  first: "最初へ",
  last: "最後へ",
  any: "どれか",
  other: "ほかのどれか",
};
export const PLAINS = ["nothing", "again", "stop", "next", "previous", "first", "last", "any", "other"] as const;

/** A と B の重み。 */
interface Chances {
  chance_a: number;
  chance_b: number;
}

/** A になる割合 (%)。 */
export const chanceOf = ({ chance_a: a, chance_b: b }: Chances): number => Math.round((100 * a) / (a + b));

/** 割合の 1 段 (%)。 */
const CHANCE_STEP = 10;

/** A になる割合を 1 段動かした重み (合わせて 100)。端の外へは動かない (null)。 */
export function movedChance(now: Chances, direction: Direction): Chances | null {
  const from = chanceOf(now) / CHANCE_STEP;
  // 10 の倍数でなければ、まず動かす向きの、隣の倍数へ。
  const to = (direction > 0 ? Math.floor(from) + 1 : Math.ceil(from) - 1) * CHANCE_STEP;
  return to < 0 || to > 100 ? null : { chance_a: to, chance_b: 100 - to };
}

/** 「4 小節ごとに 次へ 70% / 止める 30%」。`names` は、A と B の名前。起きないほうは言わない。 */
export function wordsOf<U extends string>(
  follow: Chances & { count: number; unit: U },
  units: Readonly<Record<U, string>>,
  [a, b]: readonly [string, string],
): string {
  const chance = chanceOf(follow);
  const deeds = [
    ...(chance > 0 ? [`${a}${chance < 100 ? ` ${chance}%` : ""}`] : []),
    ...(chance < 100 ? [`${b}${chance > 0 ? ` ${100 - chance}%` : ""}`] : []),
  ];
  return `${follow.count} ${units[follow.unit]}ごとに ${deeds.join(" / ")}`;
}
