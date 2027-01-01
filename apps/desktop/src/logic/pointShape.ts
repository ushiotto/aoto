// 点から次の点までの動き方 (段・まっすぐな線・曲がった線)。形を見分けるのは、このファイルだけ (src/test/structure.test.ts): ほかで
// "linear" と比べると、曲がった線を段のように扱ってしまう。
//
// 式は Rust のもの (crates/aoto-core/src/curve.rs) が正で、`BENDS` の表と突き合わせる (pointShape.test.ts)。
import type { PointShape } from "../types";

/** 曲がりが 1 のときの、指数の速さ。 */
const STEEPEST = 8;

export const HOLD: PointShape = "hold";
export const LINE: PointShape = "linear";

export const isLine = (shape: PointShape | undefined): boolean => shape !== undefined && shape !== "hold";

/** 線の曲がり (-1 から 1。正は上へ)。まっすぐな線は 0 で、段なら null。 */
export function bendOf(shape: PointShape): number | null {
  if (shape === "hold") return null;
  return shape === "linear" ? 0 : shape.curve;
}

/** 曲がり `bend` の線。0 は、まっすぐな線。 */
export const curved = (bend: number): PointShape => (bend === 0 ? "linear" : { curve: bend });

export const sameShape = (a: PointShape, b: PointShape): boolean => bendOf(a) === bendOf(b);

/** 線を `share` (0 から 1) まで進んだところの高さ。頭が 0、終わりが 1。`rising` は、線が上がるか。 */
export function heightIn(shape: PointShape, rising: boolean, share: number): number {
  const rate = (bendOf(shape) ?? 0) * (rising ? -STEEPEST : STEEPEST);
  return Math.abs(rate) > 1e-15 ? Math.expm1(rate * share) / Math.expm1(rate) : share;
}

/** 線を `share` のところで切った、前と後ろ。同じ線を通り、曲がりを足すと、ちょうど元に戻る。段は、どちらも段。 */
export function split(shape: PointShape, share: number): readonly [PointShape, PointShape] {
  const bend = bendOf(shape);
  if (bend === null) return [shape, shape];
  const head = bend * Math.min(1, Math.max(0, share)) + bend - bend;
  return [curved(head), curved(bend - head)];
}

/** CLI での書き方: `hold`、`linear`、曲がりの数。 */
export const shapeWord = (shape: PointShape): string => (typeof shape === "string" ? shape : String(shape.curve));
