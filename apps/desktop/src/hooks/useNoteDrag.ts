import { useState } from "react";
import {
  dragCommand,
  liveDrag,
  startDrag,
  updateDrag,
  type ClipTarget,
  type Drag,
  type DragKind,
} from "../logic/rollDrag";
import type { NoteClip } from "../logic/clips";
import type { NoteId } from "../types";
import type { Action } from "../logic/action";
import { usePointerHold, type HoldHandlers, type Pointer } from "./usePointerHold";

export interface NoteDrag {
  /** ドラッグ中のノート。していなければ null。 */
  drag: Drag | null;
  /** ノート (またはその右端・強さの棒) の `onPointerDown` に渡す。ノートは ID で指す。 */
  begin: (kind: DragKind, note: NoteId) => (e: Pointer) => void;
  /** ドラッグを始められる要素すべてに広げて渡す。 */
  handlers: HoldHandlers;
}

/**
 * ピアノロールのノートのドラッグ。動かしている間は画面だけを変え、離したときに 1 コマンドだけ送る。
 *
 * つかんでいるのはノートの ID。ドラッグの途中でそのノートがなくなったら・動かされたら (CLI が消した・移した、Undo された)、
 * ドラッグはそこで終わる: 何も送らず、ポインターを放し、つかんでいた状態を捨てる。
 *
 * 離す以外の終わり方 (Escape、ダイアログ、ポインターを失った、窓がうしろに回った) では、確定せずに終わり、元の位置へ戻す。
 */
export function useNoteDrag(
  clip: NoteClip,
  target: ClipTarget,
  lowest: number,
  run: (action: Action) => void,
): NoteDrag {
  const [held, setHeld] = useState<Drag | null>(null);
  const drag = liveDrag(held, clip.notes);
  // つかんでいたノートがなくなった・動かされた。つかんでいた状態を捨てる (同じノートが Undo で戻ってきても、続きにしない)。
  if (held !== null && drag === null) setHeld(null);

  const follow = (d: Drag, e: Pointer): Drag => {
    // ノートの右端 (ノートの中にある) からでも、外側の欄を基準にする。
    const area = e.currentTarget.closest(".roll-grid, .roll-velocity");
    if (!area) return d;
    const box = area.getBoundingClientRect();
    return updateDrag(
      d,
      { x: e.clientX, y: e.clientY },
      { top: box.top, width: box.width, clipBeats: clip.length_beats, lowest },
    );
  };

  const cancel = () => {
    setHeld(null);
  };
  const { take, handlers } = usePointerHold(drag !== null, {
    move: (e) => {
      if (drag !== null) setHeld(follow(drag, e));
    },
    drop: () => {
      setHeld(null);
      const command = drag === null ? null : dragCommand(drag, target);
      if (command !== null) run(command);
    },
    lost: cancel,
    cancel,
  });

  const begin = (kind: DragKind, id: NoteId) => (e: Pointer) => {
    const note = clip.notes.find((candidate) => candidate.id === id);
    if (e.button !== 0 || !note) return;
    // 右端は、ノートの中にある: 押したことが外側に伝わると、ノートを動かすドラッグになる。
    e.stopPropagation();
    if (!take(e)) return;
    const start = startDrag(kind, note, { x: e.clientX, y: e.clientY });
    // 強さの欄は押した瞬間にその高さへ動く。
    setHeld(kind === "velocity" ? follow(start, e) : start);
  };

  return { drag, begin, handlers };
}
