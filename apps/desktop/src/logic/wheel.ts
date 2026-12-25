// ホイールの動きを、つまみの刻みに数える。DOM に依存しない。
import type { Direction } from "./trackCommands";

/** 1 刻みに要るホイールの動き (px)。トラックパッドは、少しずつ何度も届くので、たまるまで待つ。 */
const NOTCH = 24;

/** これまでの余り `rest` に `delta` (下が正) を足して、進む刻み (上が正) と、残りを返す。1 度に進むのは 1 刻みまで。 */
export function wheelStep(rest: number, delta: number): { step: Direction | null; rest: number } {
  // 向きを変えたら、反対向きにたまっていた分は捨てる。
  const total = Math.sign(rest) === Math.sign(delta) ? rest + delta : delta;
  if (Math.abs(total) < NOTCH) return { step: null, rest: total };
  return { step: total < 0 ? 1 : -1, rest: 0 };
}
