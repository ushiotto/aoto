import type { RefObject } from "react";
import type { Action } from "../logic/action";
import { leastOf, partAt, setPart, typedPart, type LfoPart } from "../logic/lfo";
import { useBound } from "./useBound";
import { useKeyTarget } from "./useKeyTarget";
import { useLanding } from "./useLanding";
import { usePointerHold, type HoldHandlers, type Pointer } from "./usePointerHold";

/** 端から端までドラッグする長さ (px)。ほかのつまみと同じ。 */
const TRAVEL = 200;

/** 掴んだつまみ: 掴んだときの値と、いまの手の位置。 */
interface Drag {
  from: number;
  x: number;
  raw: number;
  value: number;
}

export interface LfoDialHand {
  root: RefObject<HTMLDivElement | null>;
  /** 掴んでいるあいだの値。掴んでいなければ null。 */
  dragged: number | null;
  press: (e: Pointer) => void;
  handlers: HoldHandlers;
  edit: () => void;
  typing: { open: boolean; leave: () => void; cancel: () => void; commit: (typed: string) => void };
  target: ReturnType<typeof useKeyTarget>;
}

/**
 * LFO の値 1 つのつまみ。ドラッグは、離したときに 1 度だけ送る (Undo の 1 段)。掴んでいる・打っているあいだに、だれかが値を変えたら、
 * そこで捨てる。どの LFO のどの値かが替わったら、部品ごと作り直す (`key`)。
 */
export function useLfoDial(at: LfoPart, value: number, run: (action: Action) => void): LfoDialHand {
  const { root, land } = useLanding<HTMLDivElement, null>((dial) => dial);
  const [drag, setDrag] = useBound<Drag>((held) => (held.from === value ? held : null));
  const [typed, setTyped] = useBound<{ from: number }>((held) => (held.from === value ? held : null));
  const drop = () => {
    setDrag(null);
  };
  const send = (next: number) => {
    run({ alone: setPart(at, next) });
  };
  const { take, handlers } = usePointerHold(drag !== null, {
    move: (e) => {
      if (drag === null) return;
      const by = ((e.clientX - drag.x) / TRAVEL) * (1 - leastOf(at)) * (e.shiftKey ? 0.1 : 1);
      const raw = Math.min(1, Math.max(leastOf(at), drag.raw + by));
      setDrag({ ...drag, x: e.clientX, raw, value: by === 0 ? drag.value : partAt(at, raw, e.shiftKey) });
    },
    drop: () => {
      drop();
      if (drag !== null && drag.value !== drag.from) send(drag.value);
    },
    lost: drop,
    cancel: drop,
  });
  const edit = () => {
    setTyped({ from: value });
  };
  const leave = () => {
    setTyped(null);
  };
  const cancel = () => {
    leave();
    land(null);
  };
  return {
    root,
    dragged: drag?.value ?? null,
    press: (e) => {
      if (e.button === 0 && take(e)) setDrag({ from: value, x: e.clientX, raw: value, value });
    },
    handlers,
    edit,
    typing: {
      open: typed !== null,
      leave,
      cancel,
      commit: (text) => {
        cancel();
        const next = typedPart(text);
        if (typed !== null && next !== null) send(next);
      },
    },
    target: useKeyTarget({ edit, lfo: () => at }),
  };
}
