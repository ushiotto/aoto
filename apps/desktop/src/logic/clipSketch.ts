// スロットの中の、音の小さい絵。DOM に依存しない。
import { outlinePath } from "./waveform";

type Points = Parameters<typeof outlinePath>[0];

/** スロットの中の小さい絵の、横の区切りの数。 */
const COLUMNS = 64;

/**
 * スロットに描く、音の `from` から `to` (長さを 1 とする) の輪郭。区切りごとに、いちばん高いところと低いところを残す (短い打音も消えない)。
 * スロットは 512 個あってもよいので、どの長さの音でも、絵の細かさは同じ。
 */
export function sketchPath(points: Points, from: number, to: number): string {
  const [first, last] = [Math.floor(from * points.length), Math.ceil(to * points.length)];
  const part = to > from ? points.slice(first, last) : [];
  const columns = Math.min(COLUMNS, part.length);
  const reduced = Array.from({ length: columns }, (_, column): [number, number] => {
    const inside = part.slice(
      Math.floor((column * part.length) / columns),
      Math.max(1, Math.ceil(((column + 1) * part.length) / columns)),
    );
    return [Math.min(...inside.map(([low]) => low)), Math.max(...inside.map(([, high]) => high))];
  });
  return outlinePath(reduced);
}
