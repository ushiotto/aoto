// アプリの答えの表 (曲がった線の高さ) と、画面の式の答えを並べる。それと、曲がった線の絵を読む。答え合わせだけに使い、アプリには入れない。
import { BENDS } from "../bindings/BENDS";
import type { Lane } from "../logic/lane";
import { lanePath, PLOT, yOf } from "../logic/laneDrawing";
import { added, lineAt, type Points } from "../logic/lanePoints";
import { bendOf, heightIn, split } from "../logic/pointShape";
import type { PointShape } from "../types";

type Scale = Lane["scale"];
export const curve = (bend: number): PointShape => ({ curve: bend });
/** 曲がり。段は、数えない。 */
const bendIn = (shape: PointShape) => bendOf(shape) ?? 0;

/** `gap` は、切った前と後ろの線を、どちらも 0.4 まで進んだところの、もとの線との差。 */
export const HEIGHTS = BENDS.map(([bend, rising, share, app]) => {
  const whole = curve(bend);
  const [head, tail] = split(whole, share);
  const middle = heightIn(whole, rising, share);
  return {
    name: `${bend} ${rising ? "up" : "down"} ${share}`,
    bend,
    app,
    window: middle,
    sum: bendIn(head) + bendIn(tail),
    gap: Math.max(
      Math.abs(middle * heightIn(head, rising, 0.4) - heightIn(whole, rising, share * 0.4)),
      Math.abs(
        middle + (1 - middle) * heightIn(tail, rising, 0.4) - heightIn(whole, rising, share + (1 - share) * 0.4),
      ),
    ),
  };
});

/** 線の、`beat` での高さ (0 が下)。線がなければ NaN。 */
export function heightOn(points: Points, beat: number, scale: Scale): number {
  const own = lineAt(points, beat, scale, beat + 1);
  return own === null ? Number.NaN : scale.heightOf(own.value);
}

/** 線の上の `beat` に、点を足したもの。 */
export function cutAt(points: Points, beat: number, scale: Scale) {
  const own = lineAt(points, beat, scale, beat + 1);
  const cut = own && added(points, beat, own.value, scale);
  if (own === null || cut === null) throw new Error(`no room at ${beat}`);
  return { ...cut, rest: own.shape, bends: cut.points.slice(0, -1).map(({ shape }) => bendIn(shape)) };
}

/** 長さ 4 拍の線の絵の角と、そこで鳴る値の縦の位置。 */
export function drawn(points: Points, scale: Scale, sight: Lane["sight"]) {
  const path = lanePath(points, 4, scale, sight);
  return Array.from(path.matchAll(/([\d.]+) ([\d.]+)/gu), ([, across, down]) => {
    const beat = sight.start + (Number(across) / PLOT.width) * (sight.end - sight.start);
    return { across: Number(across), down: Number(down), heard: yOf(heightOn(points, beat, scale)) };
  });
}
