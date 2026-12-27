import type { WarpMarker } from "../types";
import { dragMarker, grabMarker, liveMarkerDrag, type MarkerDrag } from "../logic/markerDrag";
import { sameMarker } from "../logic/warpCommands";
import type { MarkerRow } from "../logic/warpMarkers";
import { useBound } from "./useBound";
import { usePointerHold, type HoldHandlers, type Pointer } from "./usePointerHold";

/** 帯の、画面での位置と幅。 */
export const stripOf = (e: Pointer) => {
  const { left, width } = e.currentTarget.getBoundingClientRect();
  return { x: left, width };
};

export interface MarkerGrip {
  /** 動かしているところ。離すまで、アプリには何も送らない。 */
  drag: MarkerDrag | null;
  /** マーカーを掴む。ほかのポインターが掴んでいれば、何もしない。 */
  grab: (e: Pointer, marker: WarpMarker) => void;
  handlers: HoldHandlers;
}

/**
 * マーカーのドラッグ。途中の姿は画面だけのもので、離した場所が違うときにだけ `moved` を 1 度呼ぶ。マーカーが 1 つでも変わる・クリップか音が
 * 替わる・Escape・窓がうしろに回ると、何も送らずに終わる。
 */
export function useMarkerDrag(row: MarkerRow | null, moved: (from: WarpMarker, to: WarpMarker) => void): MarkerGrip {
  const [drag, setDrag] = useBound<MarkerDrag>((held) => liveMarkerDrag(held, row));
  const cancel = () => {
    setDrag(null);
  };
  const to = (e: Pointer) => drag && row && dragMarker(drag, row, e.clientX, stripOf(e), e.metaKey);
  const { take, handlers } = usePointerHold(drag !== null, {
    move: (e) => {
      setDrag(to(e));
    },
    drop: (e) => {
      cancel();
      // 離した位置と ⌘ で決める: 最後に動いた知らせのあとで、変わっているかもしれない。
      const last = to(e);
      if (last !== null && !sameMarker(last.from, last.to)) moved(last.from, last.to);
    },
    lost: cancel,
    cancel,
  });
  return {
    drag,
    grab: (e, marker) => {
      const next = row && grabMarker(row, marker, e.clientX);
      if (next !== null && take(e)) setDrag(next);
    },
    handlers,
  };
}
