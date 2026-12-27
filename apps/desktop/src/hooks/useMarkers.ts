import type { RefObject } from "react";
import type { Action, Intent } from "../logic/action";
import { sameMarker } from "../logic/markerTrail";
import { addMarker, followed, markersNow, removeMarker, setBeat, typedBeat } from "../logic/warpCommands";
import {
  awaited,
  chosenMarker,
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
import { stripOf, useMarkerDrag, type MarkerGrip } from "./useMarkerDrag";
import type { Pointer } from "./usePointerHold";

export interface MarkerHand extends Pick<MarkerGrip, "drag" | "handlers"> {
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

/** 帯の、選んでいるマーカーと、拍の打ちかけ。そのマーカーが消えた・替わった、クリップか音が替わったら、そこで捨てる。 */
export function useMarkers(row: MarkerRow | null, run: (action: Action) => void): MarkerHand {
  const { root, land } = useLanding<HTMLDivElement, null>((strip) => strip);
  const [choice, setChoice] = useBound<MarkerChoice>((held) => liveMarker(held, row));
  const [typed, setTyped] = useBound<MarkerChoice>((held) => liveMarker(held, row));
  const [dropped, setDropped] = useBound<number>((clip) => (clip === row?.at.clip ? clip : null));
  const picked = pickedMarker(choice, row);

  /** 離したドラッグを送る。これだけで Undo の 1 段。 */
  const move = (alone: Intent) => {
    if (row === null || choice === null) return;
    const ends = followed({ at: row.at, trail: choice.trail });
    run({
      alone,
      ...ends,
      refused: (sent) => {
        ends.refused?.(sent);
        if (!sent) setDropped(row.at.clip);
      },
    });
  };
  const { drag, grab, handlers } = useMarkerDrag(row, move);
  const seen = drag === null ? seenMarker(choice, row) : null;
  /** 足して、通ったら、それを選ぶ。 */
  const addAt = (frame: number) => {
    // ダブルクリックの 2 度めは、同じところに足す: 1 度めが、もう向かっている。
    if (row === null || (choice?.beat === null && choice.frame === frame)) return;
    const { at } = row;
    const waiting = awaited(at, frame);
    const arrive = (next: MarkerChoice | null) => {
      setChoice((held) => (held === waiting ? next : held));
    };
    setChoice(waiting);
    run({
      alone: addMarker(at, frame),
      passed: ({ project }) => {
        const added = markersNow(project, at)?.find((marker) => marker.frame === frame);
        arrive(added ? chosenMarker(at, added) : null);
      },
      refused: () => {
        arrive(null);
      },
    });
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
    setChoice(neighbourMarker(choice, row, step));
  };
  const free = row && freeFrame(row, picked?.index ?? null);
  return {
    root,
    picked,
    drag,
    handlers,
    press: (e) => {
      if (row === null || drag !== null || e.button !== 0) return;
      setDropped(null);
      const hit = pressStrip(row, e.clientX, stripOf(e), e.metaKey);
      if (hit === null) return;
      if ("frame" in hit) {
        addAt(hit.frame);
        return;
      }
      // 選び直しても、前に送った移動の答えを待っているかもしれない: 同じマーカーなら、そのまま。
      if (picked === null || !sameMarker(picked.marker, hit.marker)) setChoice(chosenMarker(row.at, hit.marker));
      grab(e, hit.marker);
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
      open:
        typed !== null && picked !== null && sameMarker(picked.marker, { frame: typed.frame, beat: typed.beat ?? 0 }),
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
