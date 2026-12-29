import type { Alone } from "../logic/action";
import { useBound } from "./useBound";
import { useEdgeScroll } from "./useEdgeScroll";
import { useKeyTarget } from "./useKeyTarget";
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

interface Moves<Part, Drag, Sent> {
  way: { send: (to: Part, action: Sent) => void };
  /** 位置を測る欄。言わなければ、掴んだ要素。 */
  area?: (e: Pointer) => DOMRect;
  /** 掴んでいるものが、まだ掴んだときのままか。違えば null。 */
  live: (drag: Drag) => Drag | null;
  /** ポインターのところまで動かした姿。 */
  to: (drag: Drag, e: Pointer, box: DOMRect) => Drag;
  /** `last` で離した。替わるなら、替わったあとの姿と、送るもの。 */
  drop: (last: Drag) => { to: Part; action: Sent } | null;
  /** Option を押した・放した (ポインターが止まっていても)。 */
  option?: (drag: Drag, held: boolean) => Drag;
  hover?: (e: Pointer | null) => void;
  /** 端でスクロールする一覧と、一覧が動いて、止まったままのポインターの下が替わったときの姿。言わなければ、スクロールしない。 */
  scroll?: { list: (e: Pointer) => Element | null; seen: (drag: Drag, y: number) => Drag };
}

export interface LineDrag<Drag> {
  /** 動かしているところ。離すまで、アプリには何も送らない。 */
  drag: Drag | null;
  /** 掴む。ほかのポインターが掴んでいれば、何もせずに false。 */
  grab: (e: Pointer, drag: Drag) => boolean;
  handlers: HoldHandlers;
}

/**
 * 並びの中のもの (点、マーカー、ノート) と LFO の値のドラッグ: 掴む → 離す → 答えを待つ。途中の姿は画面だけのもので、離したときに 1 つだけ送り、答えが来るまで、
 * 離した姿のまま描く (src/logic/onWay.ts)。並びが変わる・欄の場所か大きさが変わる (同じポインターの位置が、見せていたのとは別の場所になる)・
 * Escape・窓がうしろに回ると、何も送らずに終わる。
 *
 * 画面だけのもの (切る前の切れ目) も、ここを通る: 離したら、`way` がその場で替える。
 */
export function useLineDrag<Part, Drag, Sent = Alone>({
  way,
  area = boxOf,
  live,
  to,
  drop,
  option,
  hover,
  scroll,
}: Moves<Part, Drag, Sent>): LineDrag<Drag> {
  const [held, setHeld] = useBound<Held<Drag>>((own) => (live(own.drag) === null ? null : own));
  const edge = useEdgeScroll(held !== null && scroll !== undefined, (y) => {
    setHeld((own) => (own && scroll ? { ...own, drag: scroll.seen(own.drag, y) } : own));
  });
  const cancel = () => {
    setHeld(null);
  };
  const moved = (e: Pointer): Held<Drag> | null => {
    const box = area(e);
    return held !== null && sameBox(held.box, box) ? { ...held, drag: to(held.drag, e, box) } : null;
  };
  const { take, handlers } = usePointerHold(held !== null, {
    move: (e) => {
      edge.follow(e.clientY);
      setHeld(moved(e));
    },
    drop: (e) => {
      cancel();
      // 離した位置と修飾キーで決める: 最後に動いた知らせのあとで、変わっているかもしれない。
      const last = moved(e);
      const dropped = last && drop(last.drag);
      if (dropped !== null) way.send(dropped.to, dropped.action);
    },
    lost: cancel,
    cancel,
    ...(hover === undefined ? {} : { hover }),
  });
  useKeyTarget(
    {
      option: (pressed) => {
        setHeld((own) => (own && option ? { ...own, drag: option(own.drag, pressed) } : own));
      },
    },
    { active: held !== null && option !== undefined },
  );
  return {
    drag: held?.drag ?? null,
    grab: (e, drag) => {
      const taken = take(e);
      if (taken) {
        edge.start(scroll?.list(e) ?? null, e.clientY);
        setHeld({ drag, box: area(e) });
      }
      return taken;
    },
    handlers,
  };
}
