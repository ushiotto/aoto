// ノートの取り違えの性質テストの画面: アプリ役のクリップの、グリッドと強さの欄。320 px が 4 拍。
import { vi } from "vitest";
import { NoteGrid } from "../components/NoteGrid";
import { VelocityLane } from "../components/VelocityLane";
import { useNoteDrag } from "../hooks/useNoteDrag";
import { contentOf, isNoteClip } from "../logic/clips";
import { NOTE_ATTRIBUTE } from "../logic/keyFocus";
import { addNote } from "../logic/rollDrag";
import type { Note } from "../types";
import type { DeskProps } from "./lineDesk";
import { present } from "./present";

const TARGET = { track: 10, clip: 50 };
const LOWEST = 36;

export function NoteDesk({ view, run, seen }: DeskProps<Note>) {
  const content = contentOf(view.project, TARGET.clip);
  const held = present(content !== null && isNoteClip(content) ? content : null);
  const noteDrag = useNoteDrag(held, TARGET, LOWEST, run);
  const { drag, shown } = noteDrag;
  seen({
    line: shown,
    picked: null,
    head: drag && shown.findIndex(({ id }) => id === drag.note),
    keys: () => [],
  });
  return (
    <>
      <NoteGrid
        clip={held}
        lowest={LOWEST}
        noteDrag={noteDrag}
        onAddNote={(cell) => {
          run(addNote(TARGET, cell));
        }}
      />
      <VelocityLane clip={held} noteDrag={noteDrag} />
    </>
  );
}

/** `item` を掴むところ: ノートか、その右端か、強さの棒。無ければ、グリッド。 */
export function notePlace(item: Note | null, turn: number): Element {
  vi.spyOn(Element.prototype, "getBoundingClientRect").mockReturnValue(new DOMRect(0, 0, 320, 192));
  const grid = present(document.querySelector(".roll-grid"));
  if (item === null) return grid;
  const note = present(grid.querySelector(`[${NOTE_ATTRIBUTE}="${item.id}"]`));
  if (turn === 0) return present(note.querySelector(".note-edge"));
  const at = Array.from(grid.querySelectorAll(".note")).indexOf(note);
  return turn === 1 ? present(document.querySelectorAll(".velocity")[at]) : note;
}
