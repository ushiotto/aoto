// 点を、拍子の変わる曲の線に沿って動かす量。線の間が場所で違うので、「1 刻みの何倍」では、変わるところをまたぐと線から外れる。
import type { PointSpan, Points } from "./lanePoints";
import { lineAfter, lineBefore, lineNear, lineUnder, type Lines } from "./songLines";

/** 近い線へ動かす量 (拍) か、線 1 本ぶんの向き。 */
export type Pull = { beats: number } | { direction: 1 | -1 };

/**
 * `span` を動かす量。はじめの点の、すぐ手前の線からのずれを保ったまま、別の線へ移る。隣の点と、曲の頭と `length` は越えない:
 * 越えるなら、手前の線まで。動けなければ 0。
 */
export function alongLines(
  points: Points,
  { first, last }: PointSpan,
  pull: Pull,
  length: number,
  lines: Lines,
): number {
  const [start, end] = [points[first]?.beat ?? 0, points[last]?.beat ?? 0];
  const [before, after] = [points[first - 1]?.beat, points[last + 1]?.beat];
  const home = lineUnder(lines, start);
  const fits = (line: number) => {
    const by = line - home;
    const hasRoom = before === undefined ? start + by >= 0 : start + by > before;
    return hasRoom && (after === undefined ? end + by <= length : end + by < after);
  };
  if ("direction" in pull) {
    const line = pull.direction === 1 ? lineAfter(lines, home) : lineBefore(lines, home);
    return fits(line) ? line - home : 0;
  }
  // 行けるところに収めてから、いちばん近い線へ。それでも越えるなら、もとの側へ 1 本ずつ戻る (越えるのは、多くても 2 本)。
  const most = (after ?? length) - (end - start);
  const near = lineNear(lines, home + Math.min(most - start, Math.max((before ?? 0) - start, pull.beats)));
  const back = (line: number) => (line > home ? lineBefore(lines, line) : lineAfter(lines, line));
  const line = [near, back(near), back(back(near))].find((one) => fits(one));
  // もとの線を通り越して戻ったのなら、動けない。
  return line === undefined || Math.sign(line - home) !== Math.sign(near - home) ? 0 : line - home;
}
