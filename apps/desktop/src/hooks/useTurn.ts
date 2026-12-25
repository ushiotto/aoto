import { useEffect, useEffectEvent, useId, useRef, type PointerEvent } from "react";
import type { TurnEvent } from "../logic/hand";
import type { Turn } from "../logic/turn";
import type { DeviceId, ParamId } from "../types";
import { useKeyTarget } from "./useKeyTarget";
import { usePointerHold } from "./usePointerHold";

type Pointer = PointerEvent<HTMLElement>;
/** ポインターの位置を、向きごとの、つまみ 1 本ぶんの長さを 1 とする数にする。 */
type Reading = (e: Pointer) => readonly number[];

/** 掴んで動かしているもの (画面全体で 1 つ) と、ポインターの出来事を渡す口。中身は src/logic/hand.ts。 */
export interface Grasp {
  drag: Turn | null;
  turn: (event: TurnEvent) => void;
}

export interface Turning {
  /** いま掴んでいるパラメータ。掴んでいなければ空。 */
  holding: readonly ParamId[];
  /** `params` を掴む。`onPointerDown` から呼ぶ。 */
  begin: (e: Pointer, params: readonly ParamId[], reading: Reading) => void;
  /** 掴める要素すべてに広げて渡す。 */
  handlers: {
    onPointerMove: (e: Pointer) => void;
    onPointerUp: (e: Pointer) => void;
    onPointerCancel: () => void;
    onLostPointerCapture: () => void;
  };
}

/**
 * デバイス 1 つのつまみ (と EQ のハンドル) の、ポインターの出来事を集める。値も、続けてよいかも持たない:
 * 掴む・動かす・放すを {@link Grasp} に伝え、そこでドラッグが終わったら、ポインターを放すだけ。
 */
export function useTurn(device: DeviceId, { drag, turn }: Grasp): Turning {
  const id = useId();
  const grips = useRef(0);
  const reading = useRef<Reading>(() => []);
  const grip = () => `${id}${grips.current}`;

  const leave = () => {
    turn({ kind: "release", grip: grip() });
  };
  const { take, release, ours } = usePointerHold(leave);
  const end = () => {
    leave();
    release();
  };
  const cancel = () => {
    turn({ kind: "cancel", grip: grip() });
    release();
  };

  const dragging = drag?.device === device;
  useKeyTarget({ cancel, interrupted: end }, { active: dragging });

  // ドラッグが終わったら (状態機械が終えたときも) ポインターを放し、部品が消えたらドラッグも終える。
  const ended = useEffectEvent((held: string) => {
    release();
    turn({ kind: "release", grip: held });
  });
  const held = dragging ? drag.grip : null;
  useEffect(
    () =>
      held === null
        ? undefined
        : () => {
            ended(held);
          },
    [held],
  );

  return {
    holding: dragging ? drag.axes.map((axis) => axis.param) : [],
    begin: (e, params, read) => {
      if (e.button !== 0 || drag !== null) return;
      grips.current += 1;
      reading.current = read;
      take(e);
      turn({ kind: "press", grip: grip(), device, params, pointer: read(e) });
    },
    handlers: {
      onPointerMove: (e) => {
        if (ours(e)) turn({ kind: "move", grip: grip(), pointer: reading.current(e), fine: e.shiftKey });
      },
      onPointerUp: (e) => {
        if (ours(e)) end();
      },
      onPointerCancel: end,
      onLostPointerCapture: end,
    },
  };
}
