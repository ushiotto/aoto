import { useEffect, useEffectEvent, useId, useRef } from "react";
import type { KnobParam } from "../logic/chain";
import type { TurnEvent } from "../logic/hand";
import { holding, type Held } from "../logic/held";
import type { Project } from "../types";
import type { Turn } from "../logic/turn";
import { usePointerHold, type HoldHandlers, type Pointer } from "./usePointerHold";

/** ポインターの位置を、向きごとの、つまみ 1 本ぶんの長さを 1 とする数にする。 */
type Reading = (e: Pointer) => readonly number[];

/** 掴んで動かしているもの (画面全体で 1 つ) と、ポインターの出来事を渡す口。中身は src/logic/hand.ts。 */
export interface Grasp {
  drag: Turn | null;
  turn: (event: TurnEvent) => void;
}

export interface Turning {
  /** 何のつまみか。値を決める操作 (src/logic/knobs.ts) にも、これを渡す。 */
  held: Held;
  /** いま掴んでいるパラメータ。掴んでいなければ空。 */
  holding: readonly KnobParam[];
  /** `params` を掴む。`onPointerDown` から呼ぶ。 */
  begin: (e: Pointer, params: readonly KnobParam[], reading: Reading) => void;
  /** 掴める要素すべてに広げて渡す。 */
  handlers: HoldHandlers;
}

/**
 * デバイスかセンド 1 つのつまみ (と EQ のハンドル) の、ポインターの出来事を集める。値も、続けてよいかも持たない:
 * 掴む・動かす・放すを {@link Grasp} に伝え、そこでドラッグが終わったら、ポインターを放すだけ。
 */
export function useTurn(held: Held, { drag, turn }: Grasp): Turning {
  const id = useId();
  const grips = useRef(0);
  const reading = useRef<Reading>(() => []);
  const grip = () => `${id}${grips.current}`;

  const leave = () => {
    turn({ kind: "release", grip: grip() });
  };
  const dragging = drag?.held.owner === held.owner;
  const { take, handlers } = usePointerHold(dragging, {
    move: (e) => {
      turn({ kind: "move", grip: grip(), pointer: reading.current(e), fine: e.shiftKey });
    },
    drop: leave,
    lost: leave,
    removed: () => {
      turn({ kind: "gone", grip: grip() });
    },
    cancel: () => {
      turn({ kind: "cancel", grip: grip() });
    },
  });

  // 部品が消えたら、ドラッグも終える。
  const ended = useEffectEvent((last: string) => {
    turn({ kind: "gone", grip: last });
  });
  const gripped = dragging ? drag.grip : null;
  useEffect(
    () =>
      gripped === null
        ? undefined
        : () => {
            ended(gripped);
          },
    [gripped],
  );

  return {
    held,
    holding: dragging ? drag.axes.map((axis) => axis.param) : [],
    begin: (e, params, read) => {
      if (e.button !== 0 || drag !== null || !take(e)) return;
      grips.current += 1;
      reading.current = read;
      turn({ kind: "press", grip: grip(), held, params, pointer: read(e) });
    },
    handlers,
  };
}

/** `project` の、持ち主 `owner` のつまみを掴むところ。 */
export const useTurnOf = (project: Project, owner: Held["owner"], grasp: Grasp): Turning =>
  useTurn(holding(project, owner), grasp);
