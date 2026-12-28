import type { RefObject } from "react";
import type { Action } from "../logic/action";
import { leastOf, partAt, samePart, setPart, turnPart, typedPart, type LfoPart } from "../logic/lfo";
import { whole } from "../logic/onWay";
import { useBound } from "./useBound";
import { useKeyTarget } from "./useKeyTarget";
import { useLanding } from "./useLanding";
import { useLineDrag, type Pointer } from "./useLineDrag";
import { useOnWay } from "./useOnWay";
import type { HoldHandlers } from "./usePointerHold";

const VALUE = whole(samePart);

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
  /** 描く値: 掴んでいるか、離して答えを待っているなら、その値。 */
  value: number;
  dragging: boolean;
  press: (e: Pointer) => void;
  handlers: HoldHandlers;
  edit: () => void;
  typing: { open: boolean; leave: () => void; cancel: () => void; commit: (typed: string) => void };
  target: ReturnType<typeof useKeyTarget>;
}

/**
 * LFO の値 1 つのつまみ。ドラッグは、離したときに 1 度だけ送り (Undo の 1 段)、答えが来るまで、離した値を描く。掴んでいる・打っている
 * あいだに、だれかが値を変えたら、そこで捨てる。どの LFO のどの値かが替わったら、部品ごと作り直す (`key`)。
 */
export function useLfoDial(at: LfoPart, known: number, run: (action: Action) => void): LfoDialHand {
  const { root, land } = useLanding<HTMLDivElement, null>((dial) => dial);
  const way = useOnWay("", known, VALUE, run);
  const value = way.line;
  const { drag, grab, handlers } = useLineDrag<number, Drag>({
    way,
    live: (held) => (samePart(held.from, value) ? held : null),
    to: (held, e) => {
      const by = ((e.clientX - held.x) / TRAVEL) * (1 - leastOf(at)) * (e.shiftKey ? 0.1 : 1);
      const raw = Math.min(1, Math.max(leastOf(at), held.raw + by));
      return { ...held, x: e.clientX, raw, value: by === 0 ? held.value : partAt(at, raw, e.shiftKey) };
    },
    drop: (last) =>
      samePart(last.value, last.from)
        ? null
        : { to: last.value, action: { alone: turnPart(at, last.from, last.value) } },
  });
  const [typed, setTyped] = useBound<{ from: number }>((held) => (samePart(held.from, value) ? held : null));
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
    value: drag?.value ?? value,
    dragging: drag !== null,
    press: (e) => {
      if (e.button === 0) grab(e, { from: value, x: e.clientX, raw: value, value });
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
        if (typed !== null && next !== null) run({ alone: setPart(at, next) });
      },
    },
    target: useKeyTarget({ edit, lfo: () => at }),
  };
}
