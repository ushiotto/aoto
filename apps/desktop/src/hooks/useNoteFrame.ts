import { useRef } from "react";
import { framed, liveFrame, pullFrame, startFrame, type FrameArea, type NoteFrame } from "../logic/noteFrame";
import type { NoteChoice } from "../logic/noteChoice";
import type { Note } from "../types";
import type { NoteHand } from "./useNoteChoice";
import { boxOf, useLineDrag, type LineDrag, type Pointer } from "./useLineDrag";

export interface FrameHand {
  /** 描く囲み。していなければ null。 */
  frame: NoteFrame | null;
  /** 印を付けるノート。囲んでいるあいだは、離したら選ばれるもの。 */
  choice: NoteChoice | null;
  /** グリッドの `onPointerDown` に渡す。 */
  begin: (e: Pointer) => void;
  handlers: LineDrag<NoteFrame>["handlers"];
  /** 最後の押しが、囲みだったか (囲みの終わりを、ダブルクリックの 2 打目と取り違えない)。 */
  wasPulled: () => boolean;
}

/** 囲みは、アプリに何も送らない。 */
const NOTHING_SENT = {
  send: () => {
    // 囲みを離しても、選ぶだけ。
  },
};

/**
 * 空いたところからの囲み。離すと、触れたノートを選ぶ (Shift なら、足す)。動かさずに離すと、選択を外す。Escape・窓がうしろに回る・表示範囲か
 * クリップの長さが変わると、前の選択のまま終わる。
 */
export function useNoteFrame(area: FrameArea, notes: readonly Note[], { choice, choose }: NoteHand): FrameHand {
  const pulled = useRef(false);
  const { drag, grab, handlers } = useLineDrag<never, NoteFrame>({
    way: NOTHING_SENT,
    live: (held) => liveFrame(held, area),
    to: (held, e, box) => pullFrame(held, { x: e.clientX, y: e.clientY }, box),
    drop: (last) => {
      pulled.current = last.moved;
      if (last.moved) choose(framed(last, notes));
      else if (!last.adds) choose(null);
      return null;
    },
  });
  const frame = drag?.moved === true ? drag : null;
  return {
    frame,
    choice: frame === null ? choice : framed(frame, notes),
    begin: (e) => {
      if (e.button !== 0) return;
      const start = startFrame(area, { x: e.clientX, y: e.clientY }, boxOf(e), { choice, adds: e.shiftKey });
      if (grab(e, start)) pulled.current = false;
    },
    handlers,
    wasPulled: () => pulled.current,
  };
}
