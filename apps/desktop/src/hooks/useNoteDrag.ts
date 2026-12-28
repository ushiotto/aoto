import { useRef } from "react";
import { chosenIn, isChosen } from "../logic/noteChoice";
import {
  dragCommand,
  dropNotes,
  liveDrag,
  NOTES,
  removeCommand,
  shownNotes,
  startDrag,
  updateDrag,
  withOption,
  type ClipTarget,
  type Drag,
  type DragKind,
} from "../logic/rollDrag";
import type { NoteClip } from "../logic/clips";
import type { Note, NoteId } from "../types";
import type { Action } from "../logic/action";
import { boxOf, useLineDrag, type LineDrag, type Pointer } from "./useLineDrag";
import type { NoteHand } from "./useNoteChoice";
import { useNoteCopying, type NoteCopy } from "./useNoteCopying";
import { useOnWay } from "./useOnWay";

/** 掴んだノート (またはその右端・強さの棒) のある欄。ノートは動くので、欄で測る。 */
const gridOf = (e: Pointer): DOMRect =>
  e.currentTarget.closest(".roll-grid, .roll-velocity")?.getBoundingClientRect() ?? boxOf(e);

export interface NoteDrag {
  /** ドラッグ中のノート。していなければ null。 */
  drag: Drag | null;
  /** 描くノート。動かしているものは途中の姿、離して答えを待っているものは、離した姿。 */
  shown: readonly Note[];
  /** 写しの絵: Option を押して動かしているところか、離して答えを待っているところ。まだノートではない。 */
  copies: readonly NoteCopy[];
  /** ノート (またはその右端・強さの棒) の `onPointerDown` に渡す。ノートは ID で指す。 */
  begin: (kind: DragKind, note: NoteId) => (e: Pointer) => void;
  /** ドラッグを始められる要素すべてに広げて渡す。 */
  handlers: LineDrag<Drag>["handlers"];
  /** ノートのダブルクリック: そのノートだけを消す。ドラッグの終わりは、2 打目と取り違えない。 */
  remove: (note: NoteId) => void;
}

/**
 * ピアノロールのノートのドラッグ。動かしている間は画面だけを変え、離したときに 1 コマンドだけ送り、答えが来るまで、離した姿を描く。
 *
 * 選んでいるノート (か、その右端・強さの棒) を掴むと、選んでいるものすべてが、同じだけ変わる。選んでいないものを掴むと、選択はそれ 1 つになる。
 * Option を押しているあいだは、もとのノートは動かず、離したところに写しを足す (途中で押しても・放しても、そこで替わる)。
 * Shift を押してノートを押すと、選択に足す・外すだけで、何も掴まない。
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
  hand: NoteHand,
  run: (action: Action) => void,
): NoteDrag {
  const { choice, only, toggle, grasp } = hand;
  const dragged = useRef(false);
  const way = useOnWay<readonly Note[]>(`${clip.id}`, clip.notes, NOTES, run);
  const notes = way.line;
  const copying = useNoteCopying(clip.id, hand);
  const follow = (held: Drag, e: Pointer, { top, width }: DOMRect): Drag =>
    withOption(
      updateDrag(held, { x: e.clientX, y: e.clientY }, { top, width, clipBeats: clip.length_beats, lowest }),
      e.altKey,
    );
  const { drag, grab, handlers } = useLineDrag<readonly Note[], Drag>({
    way,
    area: gridOf,
    live: (held) => liveDrag(held, notes),
    to: follow,
    option: withOption,
    drop: (last) => {
      dragged.current = last.moved;
      if (!last.moved) only(last.note);
      const command = dragCommand(last, target);
      if (command !== null && last.copying) {
        run(copying.drop(last, dropNotes(last, target, command)));
        return null;
      }
      return command && { to: last.to, action: dropNotes(last, target, command) };
    },
  });

  const begin = (kind: DragKind, id: NoteId) => (e: Pointer) => {
    const note = notes.find((candidate) => candidate.id === id);
    if (e.button !== 0 || !note) return;
    // 右端は、ノートの中にある: 押したことが外側に伝わると、ノートを動かすドラッグになる。
    e.stopPropagation();
    if (kind !== "velocity" && e.shiftKey) {
      toggle(id);
      return;
    }
    const isGroup = isChosen(choice, id);
    const start = startDrag(kind, note, { x: e.clientX, y: e.clientY }, isGroup ? chosenIn(notes, choice) : []);
    // 強さの欄は押した瞬間にその高さへ動く。
    if (!grab(e, kind === "velocity" ? follow(start, e, gridOf(e)) : start)) return;
    dragged.current = false;
    if (isGroup) grasp();
    else only(id);
  };

  const remove = (id: NoteId) => {
    const note = notes.find((candidate) => candidate.id === id);
    if (note && !dragged.current) run(removeCommand(target, [note]));
  };

  return { drag, shown: shownNotes(notes, drag), copies: copying.copies(drag), begin, handlers, remove };
}
