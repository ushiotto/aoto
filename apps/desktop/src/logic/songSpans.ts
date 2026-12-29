// 曲の並びが、見ていたままか。DOM に依存しない。
import type { ClipId, Track } from "../types";

const sameId = (a: ClipId, b: ClipId) => a === b || Math.min(a, b) < 0;

/** 同じところに、同じ配置が並んでいるか。答えを待つあいだの仮の番号 (0 より小さい) は、問わない。 */
export function sameSpans(one: Track | undefined, other: Track | undefined): boolean {
  if (one === other) return true;
  const [mine, own] = [one?.song?.placements, other?.song?.placements];
  if (!mine || !own || mine.length !== own.length) return false;
  return mine.every((a, at) => {
    const b = own[at];
    return b !== undefined && a.start === b.start && a.end === b.end && sameId(a.clip.id, b.clip.id);
  });
}
