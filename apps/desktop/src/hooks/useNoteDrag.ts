import { useState, type PointerEvent } from "react";
import { dragCommand, startDrag, updateDrag, type Drag, type DragKind } from "../logic/rollDrag";
import type { ClipAt } from "../logic/session";
import type { Clip, Command, Note } from "../types";

type Pointer = PointerEvent<HTMLElement>;

export interface NoteDrag {
  /** ドラッグ中のノート。していなければ null。 */
  drag: Drag | null;
  /** ノート (またはその右端・強さの棒) の `onPointerDown` に渡す。 */
  begin: (kind: DragKind, index: number, note: Note) => (e: Pointer) => void;
  /** ドラッグを始められる要素すべてに広げて渡す。 */
  handlers: {
    onPointerMove: (e: Pointer) => void;
    onPointerUp: (e: Pointer) => void;
    onPointerCancel: () => void;
  };
}

/** ピアノロールのノートのドラッグ。動かしている間は画面だけを変え、離したときに 1 コマンドだけ送る。 */
export function useNoteDrag(clip: Clip, at: ClipAt, lowest: number, run: (command: Command) => void): NoteDrag {
  const [drag, setDrag] = useState<Drag | null>(null);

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

  const begin = (kind: DragKind, index: number, note: Note) => (e: Pointer) => {
    if (e.button !== 0) return;
    e.stopPropagation();
    e.currentTarget.setPointerCapture(e.pointerId);
    const start = startDrag(kind, index, note, { x: e.clientX, y: e.clientY });
    // 強さの欄は押した瞬間にその高さへ動く。
    setDrag(kind === "velocity" ? follow(start, e) : start);
  };

  // 右端のイベントは外側のノートにも伝わるので、二重に処理しないよう止める。
  const onPointerMove = (e: Pointer) => {
    e.stopPropagation();
    if (drag) setDrag(follow(drag, e));
  };

  const onPointerUp = (e: Pointer) => {
    e.stopPropagation();
    if (!drag) return;
    setDrag(null);
    const command = dragCommand(drag, at);
    if (command) run(command);
  };

  const onPointerCancel = () => {
    setDrag(null);
  };

  return { drag, begin, handlers: { onPointerMove, onPointerUp, onPointerCancel } };
}
