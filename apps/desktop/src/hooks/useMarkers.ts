import type { RefObject } from "react";
import type { Action, Alone } from "../logic/action";
import { addMarker, removeMarker, sameMarker, typeBeat } from "../logic/warpCommands";
import {
  awaited,
  chosenMarker,
  freeFrame,
  liveMarker,
  moving,
  neighbourMarker,
  pickedMarker,
  pressStrip,
  type MarkerChoice,
  type MarkerRow,
} from "../logic/warpMarkers";
import { useBound } from "./useBound";
import { useKeyTarget } from "./useKeyTarget";
import { useLanding } from "./useLanding";
import type { Pointer } from "./usePointerHold";

export interface MarkerHand {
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
  const [typed, setTyped] = useBound<MarkerChoice>((held) => (liveMarker(held, row) === held ? held : null));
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
    if (row !== null && picked !== null) setTyped(chosenMarker(row, picked.marker));
  };
  const pick = (step: 1 | -1) => () => {
    setChoice(neighbourMarker(choice, row, step));
  };
  const free = row && freeFrame(row, picked?.index ?? null);
  return {
    root,
    picked,
    press: (e) => {
      const { left, width } = e.currentTarget.getBoundingClientRect();
      const hit = row && e.button === 0 ? pressStrip(row, e.clientX, { x: left, width }) : null;
      if (row === null || hit === null) return;
      if ("marker" in hit) setChoice(chosenMarker(row, hit.marker));
      else addAt(hit.frame);
    },
    add:
      free === null
        ? null
        : () => {
            addAt(free);
          },
    remove: () => {
      if (row !== null && picked !== null) run({ alone: removeMarker(row.at, picked.marker) });
    },
    typing: {
      open:
        typed !== null && picked !== null && sameMarker(picked.marker, { frame: typed.frame, beat: typed.beat ?? 0 }),
      begin,
      leave,
      cancel,
      commit: (text) => {
        cancel();
        const edit = row && picked && typed && typeBeat(row.at, picked.marker, text);
        if (edit && choice) sendAwaiting(edit.move, moving(choice, edit.next), choice);
      },
    },
    target: useKeyTarget({
      marker: () => row && picked && { at: row.at, marker: picked.marker },
      edit: begin,
      next: pick(1),
      previous: pick(-1),
    }),
  };
}
