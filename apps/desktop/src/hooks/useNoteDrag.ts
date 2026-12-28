import {
  dragCommand,
  dropNote,
  liveDrag,
  NOTES,
  shownNotes,
  startDrag,
  updateDrag,
  type ClipTarget,
  type Drag,
  type DragKind,
} from "../logic/rollDrag";
import type { NoteClip } from "../logic/clips";
import type { Note, NoteId } from "../types";
import type { Action } from "../logic/action";
import { boxOf, useLineDrag, type Pointer } from "./useLineDrag";
import { useOnWay } from "./useOnWay";
import type { HoldHandlers } from "./usePointerHold";

/** 掴んだノート (またはその右端・強さの棒) のある欄。ノートは動くので、欄で測る。 */
const gridOf = (e: Pointer): DOMRect =>
  e.currentTarget.closest(".roll-grid, .roll-velocity")?.getBoundingClientRect() ?? boxOf(e);

export interface NoteDrag {
  /** ドラッグ中のノート。していなければ null。 */
  drag: Drag | null;
  /** 描くノート。動かしているものは途中の姿、離して答えを待っているものは、離した姿。 */
  shown: readonly Note[];
  /** ノート (またはその右端・強さの棒) の `onPointerDown` に渡す。ノートは ID で指す。 */
  begin: (kind: DragKind, note: NoteId) => (e: Pointer) => void;
  /** ドラッグを始められる要素すべてに広げて渡す。 */
  handlers: HoldHandlers;
}

/**
 * ピアノロールのノートのドラッグ。動かしている間は画面だけを変え、離したときに 1 コマンドだけ送り、答えが来るまで、離した姿を描く。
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
  const way = useOnWay(`${clip.id}`, clip.notes, NOTES, run);
  const notes = way.line;
  const follow = (held: Drag, e: Pointer, { top, width }: DOMRect): Drag =>
    updateDrag(held, { x: e.clientX, y: e.clientY }, { top, width, clipBeats: clip.length_beats, lowest });
  const { drag, grab, handlers } = useLineDrag<Note, Drag>({
    way,
    area: gridOf,
    live: (held) => liveDrag(held, notes),
    to: follow,
    drop: (last) => {
      const command = dragCommand(last, target);
      if (command === null) return null;
      if (command.type !== "note_remove") return { to: last.to, action: dropNote(last, target, command) };
      run(command);
      return null;
    },
  });

  const begin = (kind: DragKind, id: NoteId) => (e: Pointer) => {
    const note = notes.find((candidate) => candidate.id === id);
    if (e.button !== 0 || !note) return;
    // 右端は、ノートの中にある: 押したことが外側に伝わると、ノートを動かすドラッグになる。
    e.stopPropagation();
    const start = startDrag(kind, note, { x: e.clientX, y: e.clientY });
    // 強さの欄は押した瞬間にその高さへ動く。
    grab(e, kind === "velocity" ? follow(start, e, gridOf(e)) : start);
  };

  return { drag, shown: shownNotes(notes, drag), begin, handlers };
}
