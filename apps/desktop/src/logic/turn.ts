// つまみ (と EQ のハンドル) を掴んで動かすときの、ポインターの位置と値の計算。DOM にも React にも依存しない。
// いつ始まり・終わり・送るかは、src/logic/hand.ts が決める。
//
// 出すのは、いつも絶対値 (「いくつ動かす」ではない) なので、送れなかった途中の値は、捨ててよい (src/logic/outbox.ts)。
import type { KnobParam } from "./chain";
import type { Held } from "./held";
import type { Knobs } from "./knobs";
import { exact, positionOf, valueAt } from "./paramValue";

/** 動かしている向きごとのパラメータ。つまみは 1 つ、EQ のハンドルは 2 つ (横が周波数、縦がゲイン)。 */
export interface Axis {
  param: KnobParam;
  /** 掴んだとき (細かさを変えたら、そのとき) の位置。 */
  from: number;
  value: number;
}

export interface Turn {
  /** このドラッグの名前。同じ名前で送ったものは、Undo の 1 段になる (src/logic/gesture.ts)。 */
  grip: string;
  /** 何を掴んでいるか。 */
  held: Held;
  axes: readonly Axis[];
  /** 掴んだときの値。やめたら、ここへ戻す。 */
  original: readonly number[];
  /** `from` を決めたときのポインターの位置と、いまの位置 (向きごと。つまみ 1 本ぶんの長さを 1 とする)。 */
  anchor: readonly number[];
  pointer: readonly number[];
  fine: boolean;
  /**
   * 離すまで送らないか: 動かすと、ほかの端まで直してしまうもの ({@link Knobs.mends})。直したあとでは、やめても元の値を書けない
   * (アプリが断る) ので、離すまでは画面の中だけで見せ、やめたら捨てる。
   */
  deferred: boolean;
}

/** 動きの割合: 細かく動かすときは 1/10。 */
const scale = (fine: boolean) => (fine ? 0.1 : 1);

export const valuesOf = (turn: Turn): readonly number[] => turn.axes.map((axis) => axis.value);
const signature = (turn: Turn) =>
  valuesOf(turn)
    .map((value) => String(exact(value)))
    .join(" ");

/** つまみを掴む。`knobs` は画面に出ている値、`pointer` は向きごとの位置。数でないパラメータがあれば null。 */
export function grab(
  grip: string,
  held: Held,
  knobs: Pick<Knobs, "read" | "mends">,
  params: readonly KnobParam[],
  pointer: readonly number[],
): Turn | null {
  const axes = params.flatMap((param) => {
    const value = knobs.read(param);
    return value === undefined ? [] : [{ param, from: positionOf(param, value), value }];
  });
  if (axes.length !== params.length) return null;
  const original = axes.map((axis) => axis.value);
  const deferred = params.some((param) => knobs.mends?.(param) === true);
  return { grip, held, axes, original, anchor: pointer, pointer, fine: false, deferred };
}

/** ポインターが動いた。細かさが変わったら、そこを新しい起点にする (値は跳ばない)。 */
export function turned(turn: Turn, pointer: readonly number[], fine: boolean): Turn {
  const at = (axis: Axis, index: number, to: readonly number[], how: boolean) =>
    axis.from + ((to[index] ?? 0) - (turn.anchor[index] ?? 0)) * scale(how);
  const base =
    fine === turn.fine
      ? turn
      : {
          ...turn,
          fine,
          anchor: turn.pointer,
          axes: turn.axes.map((axis, index) => {
            const reached = at(axis, index, turn.pointer, turn.fine);
            return { ...axis, from: Math.min(1, Math.max(0, reached)) };
          }),
        };
  const axes = base.axes.map((axis, index) => {
    const by = ((pointer[index] ?? 0) - (base.anchor[index] ?? 0)) * scale(fine);
    // 動かしていない向きの値は、丸め直さない。
    if (pointer[index] === base.pointer[index]) return axis;
    return { ...axis, value: valueAt(axis.param, axis.from + by, fine) };
  });
  return { ...base, axes, pointer };
}

/** 掴む前の値に戻したもの (やめるとき)。 */
export const undone = (turn: Turn): Turn => ({
  ...turn,
  axes: turn.axes.map((axis, at) => ({ ...axis, value: turn.original[at] ?? axis.value })),
});

/** 2 つのあいだで、送る値が変わったか。 */
export const changed = (before: Turn, after: Turn): boolean => signature(before) !== signature(after);
