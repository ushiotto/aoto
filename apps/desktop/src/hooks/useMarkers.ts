import type { RefObject } from "react";
import type { Action } from "../logic/action";
import { grabMarker } from "../logic/markerDrag";
import { removeMarker, setBeat, typedBeat } from "../logic/warpCommands";
import {
  adding,
  awaited,
  chosenMarker,
  followedTo,
  freeFrame,
  liveMarker,
  neighbourMarker,
  pickedMarker,
  pressStrip,
  seenMarker,
  type MarkerChoice,
  type MarkerRow,
} from "../logic/warpMarkers";
import { useBound } from "./useBound";
import { useKeyTarget } from "./useKeyTarget";
import { useLanding } from "./useLanding";
import { boxOf, type Pointer } from "./useLineDrag";
import { useMarkerDrag } from "./useMarkerDrag";

export interface MarkerHand extends Pick<ReturnType<typeof useMarkerDrag>, "drag" | "handlers"> {
  /** 帯に描くもの。離したマーカーは、答えが来るまで、離したところにある。 */
  row: MarkerRow | null;
  /** 帯に付ける: 打ち終えたら、フォーカスを帯に戻す。 */
  root: RefObject<HTMLDivElement | null>;
  /** 選んでいるマーカーと、その番号 (0 始まり)。 */
  picked: ReturnType<typeof pickedMarker>;
  press: (e: Pointer) => void;
  /** 選んだマーカーと次のあいだに足す。隙間がなければ null。 */
  add: (() => void) | null;
  remove: () => void;
  /** 離したドラッグを、送らなかった: 前の操作を待つあいだに、マーカーか音が変わっていた。次に帯を触るまで。 */
  dropped: boolean;
  /** 選んだマーカーの拍を打ち込んでいるところ。 */
  typing: { open: boolean; begin: () => void; leave: () => void; cancel: () => void; commit: (typed: string) => void };
  /** マーカーを選ぶキーを引き受ける属性。 */
  target: ReturnType<typeof useKeyTarget>;
}

/**
 * 帯の、選んでいるマーカーと、拍の打ちかけ。そのマーカーが消えた・替わった、クリップか音が替わったら、そこで捨てる。
 *
 * どれが選んだマーカーかは、アプリの並び `row` で決める。描くのも押すのも、答えを待つドラッグを重ねた `shown`: マーカーは隣を越えないので、
 * 番号は、どちらでも同じ。
 */
export function useMarkers(row: MarkerRow | null, run: (action: Action) => void): MarkerHand {
  const { root, land } = useLanding<HTMLDivElement, null>((strip) => strip);
  const [choice, setChoice] = useBound<MarkerChoice>((held) => liveMarker(held, row));
  const [typed, setTyped] = useBound<MarkerChoice>((held) => liveMarker(held, row));
  const [dropped, setDropped] = useBound<number>((clip) => (clip === row?.at.clip ? clip : null));
  const { drag, grab, handlers, shown, drawn, follow } = useMarkerDrag(row, choice?.trail, run, ({ at }) => {
    setDropped(at.clip);
  });
  const picked = pickedMarker(choice, row, shown?.markers);
  const choose = (next: MarkerChoice | null) => {
    if (next !== null && next !== choice) follow(followedTo(next, row));
    setChoice(next);
  };
  const seen = drag === null ? seenMarker(choice, row) : null;
  /** 足して、通ったら、それを選ぶ。 */
  const addAt = (frame: number) => {
    // ダブルクリックの 2 度めは、同じところに足す: 1 度めが、もう向かっている。
    if (row === null || (choice?.beat === null && choice.frame === frame)) return;
    const waiting = awaited(row.at, frame);
    setChoice(waiting);
    run(
      adding(row.at, frame, (next) => {
        setChoice((held) => (held === waiting ? next : held));
      }),
    );
  };
  const leave = () => {
    setTyped(null);
  };
  const cancel = () => {
    leave();
    land(null);
  };
  const begin = () => {
    if (row !== null && picked !== null && drag === null) setTyped(choice);
  };
  const pick = (step: 1 | -1) => () => {
    if (drag !== null) return;
    setDropped(null);
    choose(neighbourMarker(choice, row, step));
  };
  const free = shown && freeFrame(shown, picked?.index ?? null);
  return {
    row: drawn,
    root,
    picked,
    drag,
    handlers,
    press: (e) => {
      if (row === null || shown === null || drag !== null || e.button !== 0) return;
      setDropped(null);
      const hit = pressStrip(shown, e.clientX, boxOf(e), e.metaKey);
      if (hit === null) return;
      if ("frame" in hit) {
        addAt(hit.frame);
        return;
      }
      // 選び直しても、前に送った移動の答えを待っているかもしれない: 同じマーカーなら、そのまま。
      const next = grabMarker(shown, hit.marker, e.clientX);
      const own = next && row.markers[next.index];
      if (!next || !own) return;
      if (picked?.index !== next.index) choose(chosenMarker(row.at, own));
      grab(e, next);
    },
    add:
      free === null
        ? null
        : () => {
            addAt(free);
          },
    remove: () => {
      if (seen !== null) run(removeMarker(seen));
    },
    dropped: dropped !== null,
    typing: {
      open: typed !== null && picked !== null && pickedMarker(typed, row)?.index === picked.index,
      begin,
      leave,
      cancel,
      commit: (text) => {
        cancel();
        const beat = picked && typed && typedBeat(picked.marker, text);
        if (seen !== null && beat !== null) run(setBeat(seen, beat));
      },
    },
    target: useKeyTarget({
      marker: () => seen,
      edit: begin,
      next: pick(1),
      previous: pick(-1),
    }),
  };
}
