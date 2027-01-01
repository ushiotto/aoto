import type { RefObject } from "react";
import type { Action } from "../logic/action";
import type { Lane } from "../logic/lane";
import { bendTypingAt, typeBend } from "../logic/laneBendCommands";
import { liveTyping, typingAt, typeValue, type Typing } from "../logic/laneCommands";
import type { PickedPoints } from "../logic/lanePicked";
import { useBound } from "./useBound";
import { useLanding } from "./useLanding";

export interface LaneTyping {
  /** 欄に付ける: 打ち終えたら、フォーカスを絵に戻す。 */
  root: RefObject<HTMLElement | null>;
  /** 何を打ち込んでいるか。閉じていれば null。 */
  open: Typing["what"] | null;
  /** 選んだ点の値を、打ち込みはじめる。 */
  begin: (picked: PickedPoints | null) => void;
  /** 選んだ点から先の曲がりを、打ち込みはじめる。 */
  beginBend: (picked: PickedPoints | null) => void;
  /** 何も送らずに閉じる。フォーカスは、移った先のまま。 */
  leave: () => void;
  cancel: () => void;
  commit: (typed: string) => void;
}

/** エンベロープの点の値の打ちかけ。その点が動いた・消えた・別のものになったら、そこで捨てる。 */
export function useLaneTyping(lane: Lane, run: (action: Action) => void): LaneTyping {
  const { root, land } = useLanding<HTMLElement, null>((section) => section.querySelector("[role=listbox]"));
  const [typing, setTyping] = useBound<Typing>((held) => liveTyping(held, lane));
  const leave = () => {
    setTyping(null);
  };
  const cancel = () => {
    leave();
    land(null);
  };
  return {
    root,
    open: typing?.what ?? null,
    begin: (picked) => {
      setTyping(typingAt(picked));
    },
    beginBend: (picked) => {
      setTyping(bendTypingAt(picked));
    },
    leave,
    cancel,
    commit: (typed) => {
      cancel();
      if (typing !== null) run((typing.what === "bend" ? typeBend : typeValue)(typing.picked, typed));
    },
  };
}
