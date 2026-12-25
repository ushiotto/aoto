// ホイールの動きを、つまみの刻みに数える。DOM に依存しない。
import { GESTURE_WINDOW_MS } from "./gesture";
import type { Direction } from "./trackCommands";

/** 1 刻みに要るホイールの動き (px)。トラックパッドは、少しずつ何度も届くので、たまるまで待つ。 */
const NOTCH = 24;

/** 1 刻みに足りずに残った動きと、それが届いた時刻 (ミリ秒)。 */
export interface WheelRest {
  px: number;
  at: number;
}

export const NO_REST: WheelRest = { px: 0, at: 0 };

/**
 * 時刻 `at` の動き `delta` (下が正) を、これまでの余りに足して、進む刻み (上が正) と、残りを返す。1 度に進むのは 1 刻みまで。
 * 余りは、ジェスチャーと一緒に終わる: 間が空いたら ({@link GESTURE_WINDOW_MS})、前の動きの余りは捨てる。
 */
export function wheelStep(rest: WheelRest, delta: number, at: number): { step: Direction | null; rest: WheelRest } {
  // 向きを変えたら、反対向きにたまっていた分は捨てる。
  const continues = Math.sign(rest.px) === Math.sign(delta) && at - rest.at <= GESTURE_WINDOW_MS;
  const total = continues ? rest.px + delta : delta;
  if (Math.abs(total) < NOTCH) return { step: null, rest: { px: total, at } };
  return { step: total < 0 ? 1 : -1, rest: { px: 0, at } };
}
