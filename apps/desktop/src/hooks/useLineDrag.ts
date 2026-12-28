import type { Alone } from "../logic/action";
import { useBound } from "./useBound";
import type { Way } from "./useOnWay";
import { usePointerHold, type HoldHandlers, type Pointer } from "./usePointerHold";

export type { Pointer } from "./usePointerHold";

/** 掴める欄の、画面での位置と大きさ。 */
export const boxOf = (e: Pointer): DOMRect => e.currentTarget.getBoundingClientRect();
const sameBox = (a: DOMRect, b: DOMRect) => a.x === b.x && a.width === b.width && a.height === b.height;

interface Held<Drag> {
  drag: Drag;
  /** 掴んだときの欄。 */
  box: DOMRect;
}

interface Moves<Line, Drag> {
  way: Pick<Way<Line>, "send">;
  /** 掴んでいるものが、まだ掴んだときのままか。違えば null。 */
  live: (drag: Drag) => Drag | null;
  /** ポインターのところまで動かした姿。 */
  to: (drag: Drag, e: Pointer, box: DOMRect) => Drag;
  /** `last` で離した。並びが替わるなら、替わったあとの並びと、送るもの。 */
  drop: (last: Drag) => { line: Line; action: Alone } | null;
  hover?: (e: Pointer | null) => void;
}

export interface LineDrag<Drag> {
  /** 動かしているところ。離すまで、アプリには何も送らない。 */
  drag: Drag | null;
  /** 掴む。ほかのポインターが掴んでいれば、何もせずに false。 */
  grab: (e: Pointer, drag: Drag) => boolean;
  handlers: HoldHandlers;
}

/**
 * 並びの中のもの (点、マーカー) のドラッグ: 掴む → 離す → 答えを待つ。途中の姿は画面だけのもので、離したときに 1 つだけ送り、答えが来るまで、
 * 離した姿のまま描く (src/logic/onWay.ts)。並びが変わる・欄の場所か大きさが変わる (同じポインターの位置が、見せていたのとは別の場所になる)・
 * Escape・窓がうしろに回ると、何も送らずに終わる。
 */
export function useLineDrag<Line, Drag>({ way, live, to, drop, hover }: Moves<Line, Drag>): LineDrag<Drag> {
  const [held, setHeld] = useBound<Held<Drag>>((own) => (live(own.drag) === null ? null : own));
  const cancel = () => {
    setHeld(null);
  };
  const moved = (e: Pointer): Held<Drag> | null => {
    const box = boxOf(e);
    return held !== null && sameBox(held.box, box) ? { ...held, drag: to(held.drag, e, box) } : null;
  };
  const { take, handlers } = usePointerHold(held !== null, {
    move: (e) => {
      setHeld(moved(e));
    },
    drop: (e) => {
      cancel();
      // 離した位置と修飾キーで決める: 最後に動いた知らせのあとで、変わっているかもしれない。
      const last = moved(e);
      const dropped = last && drop(last.drag);
      if (dropped !== null) way.send(dropped.line, dropped.action);
    },
    lost: cancel,
    cancel,
    ...(hover === undefined ? {} : { hover }),
  });
  return {
    drag: held?.drag ?? null,
    grab: (e, drag) => {
      const taken = take(e);
      if (taken) setHeld({ drag, box: boxOf(e) });
      return taken;
    },
    handlers,
  };
}
