// 曲の時間を入れる・抜くときの、拍子の変化: 動くものがあるか、消える数、見せたままか。DOM に依存しない。
import type { Project } from "../types";
import type { LoopSpan } from "./songRuler";
import { lineUnder } from "./songLines";
import { changesOf, sameChanges } from "./songSignature";
import { changing, signatureAtStart, stretchAt } from "./timed";

/**
 * 範囲 `start` から `end` の手前までを抜くと、消える変化の数。抜いたところの最後の拍子は、うしろのものの拍子として `start` に残る。ただし、
 * あってもなくても同じになったら、それも消える。アプリの数え方と同じ (答え合わせ: signatureLost.test.ts と、Rust が作った表)。
 */
export function lostChanges(project: Project, { start, end }: LoopSpan): number {
  const all = changesOf(project);
  const inside = all.filter(({ at }) => at >= start && at < end);
  const following = all.find(({ at }) => at === end);
  const governs = following ?? inside.at(-1);
  if (inside.length === 0 || governs === undefined) return 0;
  const before = all.filter(({ at }) => at < start).map(({ at, signature }) => ({ start: at, signature }));
  const meter = changing(signatureAtStart(project), before);
  const { numerator, denominator } = stretchAt(meter, start).signature;
  const { signature } = governs;
  const isIdle =
    start > 0 &&
    signature.numerator === numerator &&
    signature.denominator === denominator &&
    lineUnder({ meter, bars: 1 }, start) === start;
  const stays = isIdle ? 0 : 1;
  return inside.length + (following === undefined ? 0 : 1) - stays;
}

/** `start` かその後ろに、変化があるか。 */
export const hasChangesFrom = (project: Project, start: number): boolean =>
  changesOf(project).some(({ at }) => at >= start);

/** 変化の並びが、どちらの中身でも同じか。 */
export const sameSignatures = (a: Project, b: Project): boolean => sameChanges(changesOf(a), changesOf(b));
