import type { Action } from "../logic/action";
import { dragOf, dragOver, dropClip, gripClip, liveHold, type ClipDrag, type Hold } from "../logic/clipMoves";
import type { Slot } from "../logic/slots";
import type { ClipSummary, Project } from "../types";
import type { Pointer } from "./usePointerHold";
import { useSlotDrag, type SlotDrag } from "./useSlotDrag";

export interface ClipDragging extends Pick<SlotDrag<Hold>, "handlers" | "wasDragged"> {
  /** ドラッグ中のクリップ。していなければ null。 */
  drag: ClipDrag | null;
  /** スロットの `onPointerDown` から呼ぶ。空のスロットなら、何も始まらない。 */
  begin: (e: Pointer, clip: ClipSummary | null, at: Slot) => void;
}

/**
 * クリップを別のスロットへ運ぶドラッグ (src/hooks/useSlotDrag.ts)。離したときに 1 コマンドだけ送る: ふつうは移し、Option を押していれば写す。
 * 置けないところで離す・見せていたのと違うところで離す・掴んだクリップか行き先のスロットが消えたときは、何も送らない (起動もしない)。
 */
export function useClipDrag(project: Project, run: (action: Action) => void): ClipDragging {
  const { hold, begin, handlers, wasDragged } = useSlotDrag<Hold>({
    live: (held) => liveHold(held, project),
    over: dragOver,
    isDragging: (held) => dragOf(held) !== null,
    drop: (held, seen) => {
      const drag = dragOf(held);
      const command = drag && dropClip(project, drag, seen);
      if (command !== null) run(command);
    },
  });
  return {
    drag: dragOf(hold),
    begin: (e, clip, at) => {
      begin(e, (point) => gripClip(clip, at, point));
    },
    handlers,
    wasDragged,
  };
}
