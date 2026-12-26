import { useRef, useState } from "react";
import type { Action } from "../logic/action";
import { dragOver, dropClip, gripClip, isDragged, liveClipDrag, type ClipDrag, type Grip } from "../logic/clipMoves";
import { parseSlot, SLOT_ATTRIBUTE, type Slot } from "../logic/slots";
import type { Clip, Project } from "../types";
import { usePointerHold, type HoldHandlers, type Pointer } from "./usePointerHold";

export interface ClipDragging {
  /** ドラッグ中のクリップ。していなければ null。 */
  drag: ClipDrag | null;
  /** スロットの `onPointerDown` から呼ぶ。空のスロットなら、何も始まらない。 */
  begin: (e: Pointer, clip: Clip | null, at: Slot) => void;
  handlers: HoldHandlers;
  /** このクリックは、ドラッグを離したものか (`detail` が 0 なら、キーボードで押したもの)。1 度だけ答える。 */
  wasDragged: (detail: number) => boolean;
}

/** ポインターの下のスロット。掴んだ要素がポインターを握っているので、位置から探す。 */
const slotUnder = ({ clientX, clientY }: Pointer): Slot | null => {
  const slot = document.elementFromPoint(clientX, clientY)?.closest(`[${SLOT_ATTRIBUTE}]`);
  return parseSlot(slot?.getAttribute(SLOT_ATTRIBUTE));
};

/**
 * クリップを別のスロットへ運ぶドラッグ。少し動くまではクリックのまま (起動して開く)。離したときに 1 コマンドだけ送る: ふつうは移し、
 * Option を押していれば写す。置けないところで離す・Escape・ダイアログ・ポインターを失った・窓がうしろに回った・掴んだクリップか
 * 行き先のスロットが消えたときは、何も送らずに終わる。
 */
export function useClipDrag(project: Project, run: (action: Action) => void): ClipDragging {
  /** 押しただけで、まだ動かしていないクリップ。 */
  const grip = useRef<Grip | null>(null);
  const dragged = useRef(false);
  const [held, setHeld] = useState<ClipDrag | null>(null);
  const drag = liveClipDrag(held, project);
  if (held !== null && drag === null) setHeld(null);

  const cancel = () => {
    grip.current = null;
    setHeld(null);
  };
  const { take, handlers } = usePointerHold(drag !== null, {
    move: (e) => {
      const from = drag ?? grip.current;
      if (from === null || ("start" in from && !isDragged(from, { x: e.clientX, y: e.clientY }))) return;
      grip.current = null;
      dragged.current = true;
      setHeld(liveClipDrag(dragOver(from, slotUnder(e), e.altKey), project));
    },
    drop: (e) => {
      cancel();
      const command = drag === null ? null : dropClip(project, dragOver(drag, drag.over, e.altKey));
      if (command !== null) run(command);
    },
    lost: cancel,
    cancel,
  });

  return {
    drag,
    begin: (e, clip, at) => {
      dragged.current = false;
      const gripped = e.button === 0 ? gripClip(clip, at, { x: e.clientX, y: e.clientY }) : null;
      if (gripped !== null && take(e)) grip.current = gripped;
    },
    handlers,
    wasDragged: (detail) => {
      const was = dragged.current && detail > 0;
      dragged.current = false;
      return was;
    },
  };
}
