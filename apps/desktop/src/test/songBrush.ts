// 曲の配置が切られるところを、画面の計算を使わずに、塗って数える。
import type { Sight } from "../logic/window";

/** 1/32 拍ずつ塗って数えた、`own` のうち `holes` に掛からない、続いたところ。 */
export function painted(own: Sight, holes: readonly Sight[]): Sight[] {
  const runs: Sight[] = [];
  for (let beat = own.start; beat < own.end; beat += 1 / 32) {
    if (holes.some(({ start, end }) => start <= beat && beat < end)) continue;
    const last = runs.at(-1);
    if (last?.end === beat) last.end = beat + 1 / 32;
    else runs.push({ start: beat, end: beat + 1 / 32 });
  }
  return runs.filter(({ start, end }) => end - start >= 1 / 16);
}

/** `own` が、`holes` のどれかに掛かるか。 */
export const touches = (own: Sight, holes: readonly Sight[]): boolean =>
  holes.some(({ start, end }) => start < own.end && end > own.start);
