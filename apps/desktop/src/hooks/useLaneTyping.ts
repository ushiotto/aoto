import type { RefObject } from "react";
import type { Action } from "../logic/action";
import type { Lane } from "../logic/lane";
import { liveTyping, typingAt, typeValue, type Typing } from "../logic/laneCommands";
import type { PointSpan } from "../logic/lanePoints";
import { useBound } from "./useBound";
import { useLanding } from "./useLanding";

export interface LaneTyping {
  /** 欄に付ける: 打ち終えたら、フォーカスを絵に戻す。 */
  root: RefObject<HTMLElement | null>;
  open: boolean;
  /** 選んだ点 `span` の値を、打ち込みはじめる。 */
  begin: (span: PointSpan | null) => void;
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
    open: typing !== null,
    begin: (span) => {
      setTyping(typingAt(lane, span));
    },
    leave,
    cancel,
    commit: (typed) => {
      cancel();
      const command = typing && typeValue(lane, typing.index, typed);
      if (command !== null) run({ alone: command });
    },
  };
}
