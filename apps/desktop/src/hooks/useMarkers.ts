import type { RefObject } from "react";
import type { WarpMarker } from "../types";
import type { Action, Alone } from "../logic/action";
import { addMarker, moveMarker, removeMarker, sameMarker, typedBeat } from "../logic/warpCommands";
import {
  awaited,
  chosenMarker,
  freeFrame,
  liveMarker,
  moving,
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
  const picked = pickedMarker(choice, row);

  /** 自分の操作を送り、結果 `waiting` が届くのを待つ。通らなければ、もとの選択に戻す。 */
  const sendAwaiting = (alone: Alone["alone"], waiting: MarkerChoice, before: MarkerChoice | null) => {
    setChoice(waiting);
    run({
      alone,
      refused: () => {
        setChoice((held) => (held === waiting ? before : held));
      },
    });
  };
  /** 選んだマーカー `from` を `to` にする。これだけで Undo の 1 段。 */
  const change = (from: WarpMarker, to: WarpMarker) => {
    const seen = seenMarker(choice, row);
    if (row !== null && seen !== null) sendAwaiting(moveMarker(seen, to), moving(row, from, to), choice);
  };
  const { drag, grab, handlers } = useMarkerDrag(row, change);
  const seen = drag === null ? seenMarker(choice, row) : null;
  const addAt = (frame: number) => {
    if (row !== null) sendAwaiting(addMarker(row.at, frame), awaited(row, frame), null);
  };
  const leave = () => {
    setTyped(null);
  };
  const cancel = () => {
    leave();
    land(null);
  };
  const begin = () => {
    if (row !== null && picked !== null && drag === null) setTyped(chosenMarker(row, picked.marker));
  };
  const pick = (step: 1 | -1) => () => {
    if (drag === null) setChoice(neighbourMarker(choice, row, step));
  };
  const free = row && freeFrame(row, picked?.index ?? null);
  return {
    root,
    picked,
    drag,
    handlers,
    press: (e) => {
      if (row === null || drag !== null || e.button !== 0) return;
      const hit = pressStrip(row, e.clientX, stripOf(e), e.metaKey);
      if (hit === null) return;
      if ("frame" in hit) {
        addAt(hit.frame);
        return;
      }
      // 選び直しても、前に送った移動の答えを待っているかもしれない: 同じマーカーなら、そのまま。
      if (picked === null || !sameMarker(picked.marker, hit.marker)) setChoice(chosenMarker(row, hit.marker));
      grab(e, hit.marker);
    },
    add:
      free === null
        ? null
        : () => {
            addAt(free);
          },
    remove: () => {
      if (seen !== null) run({ alone: removeMarker(seen) });
    },
    typing: {
      open:
        typed !== null && picked !== null && sameMarker(picked.marker, { frame: typed.frame, beat: typed.beat ?? 0 }),
      begin,
      leave,
      cancel,
      commit: (text) => {
        cancel();
        const next = picked && typed && typedBeat(picked.marker, text);
        if (next) change(picked.marker, next);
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
