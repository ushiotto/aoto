// つまみ (と EQ のハンドル) を、ポインターで動かしているあいだの状態。DOM にも React にも依存しない。
//
// 動かしているあいだ、画面に出すのはここの値で、アプリの答えではない: 遅れて届いた答えで、つまみが戻らない。
// 送るのは、いつも絶対値 (「いくつ動かす」ではない) なので、送れなかった途中の値は、捨ててよい (src/logic/outbox.ts)。
import type { Device, DeviceId, ParamId, Track } from "../types";
import type { ScreenCommand } from "./action";
import { setParam, valueOf } from "./devices";
import { exact, positionOf, valueAt } from "./paramValue";

/** 動かしている向きごとのパラメータ。つまみは 1 つ、EQ のハンドルは 2 つ (横が周波数、縦がゲイン)。 */
export interface Axis {
  param: ParamId;
  /** 掴んだとき (細かさを変えたら、そのとき) の位置。 */
  from: number;
  value: number;
}

export interface Turn {
  /** このドラッグの名前。同じ名前で送ったものは、Undo の 1 段になる (src/logic/gesture.ts)。 */
  grip: string;
  device: DeviceId;
  axes: readonly Axis[];
  /** 掴んだときの値。やめたら、ここへ戻す。 */
  original: readonly number[];
  /** `from` を決めたときのポインターの位置と、いまの位置 (向きごと。つまみ 1 本ぶんの長さを 1 とする)。 */
  anchor: readonly number[];
  pointer: readonly number[];
  fine: boolean;
  /** 値が 1 度でも変わったか。 */
  moved: boolean;
  /** このドラッグが頼んだ値 (`signature`)。いまの値がこのどれでもなければ、ほかの誰かが変えている。 */
  asked: ReadonlySet<string>;
}

/** 動きの割合: 細かく動かすときは 1/10。 */
const scale = (fine: boolean) => (fine ? 0.1 : 1);

const signature = (values: readonly number[]) => values.map((value) => String(exact(value))).join(" ");
export const valuesOf = (turn: Turn): readonly number[] => turn.axes.map((axis) => axis.value);

/** `device` の、`params` のいまの値。どれかが数でなければ null。 */
function numbersOf(device: Device, params: readonly ParamId[]): number[] | null {
  const values = params.map((param) => valueOf(device, param)).filter((value) => typeof value === "number");
  return values.length === params.length ? values : null;
}

/**
 * つまみを掴む。`pointer` は向きごとの位置。
 * `previous` は、離したばかりで、まだ答えの届いていない前のドラッグ: 続きは、そのとき画面に出ていた値から始める。
 */
export function grab(
  grip: string,
  device: Device,
  params: readonly ParamId[],
  pointer: readonly number[],
  previous: Turn | null = null,
): Turn | null {
  const now = numbersOf(device, params);
  if (now === null) return null;
  const values = previous === null ? now : valuesOf(previous);
  return {
    grip,
    device: device.id,
    axes: params.map((param, at) => {
      const value = values[at] ?? 0;
      return { param, from: positionOf(param, value), value };
    }),
    original: values,
    anchor: pointer,
    pointer,
    fine: false,
    moved: false,
    asked: new Set([...(previous?.asked ?? []), signature(now), signature(values)]),
  };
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
  const next = { ...base, axes, pointer };
  if (signature(valuesOf(next)) === signature(valuesOf(turn))) return next;
  return { ...next, moved: true, asked: new Set([...turn.asked, signature(valuesOf(next))]) };
}

/** 掴む前の値に戻したもの (やめるとき)。 */
export const undone = (turn: Turn): Turn => ({
  ...turn,
  axes: turn.axes.map((axis, at) => ({ ...axis, value: turn.original[at] ?? axis.value })),
});

/** 2 つのあいだで、送る値が変わったか。 */
export const changed = (before: Turn, after: Turn): boolean =>
  signature(valuesOf(before)) !== signature(valuesOf(after));

/**
 * まだ続けられるか。`device` は、いまのプロジェクトの、そのデバイス。
 * 無くなっていたら・ほかの誰かが同じ値を変えていたら、null: そこで終わり、何も送らない。
 */
export function liveTurn(turn: Turn | null, device: Device | undefined): Turn | null {
  if (turn === null || device?.id !== turn.device) return null;
  const now = numbersOf(
    device,
    turn.axes.map((axis) => axis.param),
  );
  return now !== null && turn.asked.has(signature(now)) ? turn : null;
}

/** いまの値を送る Command: 動かしている向きの分だけ、すべて絶対値で。 */
export const turnCommands = (track: Track, device: Device, turn: Turn): ScreenCommand[] =>
  turn.axes.map((axis) => setParam(track, device, axis.param, axis.value));

/** 画面に出すデバイス: 動かしている値を、いまの値に重ねたもの。 */
export function withTurn<D extends Device>(device: D, turn: Turn | null): D {
  return turn === null
    ? device
    : { ...device, ...Object.fromEntries(turn.axes.map((axis) => [axis.param, axis.value])) };
}
