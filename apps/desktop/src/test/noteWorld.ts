// ノートの取り違えの性質テスト (src/test/lineWalk.test.tsx) の、アプリ役。名札は、ノートの ID。
import { vi } from "vitest";
import { NOTE_ATTRIBUTE } from "../logic/keyFocus";
import { sameNote } from "../logic/rollDrag";
import type { Command, Note, Request } from "../types";
import { clip, note, project, track } from "./fixtures";
import { lineWorld, type Line } from "./lineWorld";
import { present } from "./present";

/** ノート `id` を変える・消す `command` を当てたあと。ノートの依頼でなければ null。 */
export function noteChanged<Own extends Note>(line: readonly Own[], command: Command) {
  if (!("note" in command && "scene" in command) || typeof command.note !== "object") return null;
  const { id } = command.note;
  if (command.type === "note_remove") return { id, line: line.filter((one) => one.id !== id) };
  const { type: _type, track: _track, scene: _scene, note: _note, ...change } = command;
  const at = line.findIndex((one) => one.id === id);
  const own = line[at];
  return own === undefined ? null : { id, line: line.with(at, { ...own, ...change }) };
}

/** 並びに Command を当てたあとと、指されたノートの名札。 */
function applied(line: Line<Note>, request: Request, name: number) {
  if (request.op !== "dispatch") return null;
  const { command } = request;
  if (command.type === "note_add") {
    const { pitch, start, length, velocity } = command;
    return { line: [...line, { id: name, name, pitch, start, length, velocity }], hit: null };
  }
  const changed = noteChanged(line, command);
  return changed && { line: changed.line, hit: changed.id };
}

export const noteWorld = () =>
  lineWorld<Note>({
    start: [0, 1, 2, 3].map((start) => note({ start, pitch: 48 + start })),
    song: (notes) => project({ tracks: [track({ clips: [clip({ notes }), null] })] }),
    bare: ({ id, pitch, start, length, velocity }) => ({ id, pitch, start, length, velocity }),
    same: sameNote,
    place: ({ id }) => id,
    mark: { of: ({ id }) => id, put: (own, id) => ({ ...own, id }) },
    altered: (own, roll) => ({ ...own, start: roll(16) / 4, velocity: 1 + roll(127) }),
    // 1 つは残す: 空では、掴むものが無い。
    isWhole: (line) => line.length > 0,
    applied,
  });

/** `item` を掴むところ: ノートか、その右端か、強さの棒。無ければ、グリッド。 */
export function notePlace(item: Note | null, turn: number): Element {
  vi.spyOn(Element.prototype, "getBoundingClientRect").mockReturnValue(new DOMRect(0, 0, 320, 192));
  const grid = present(document.querySelector(".roll-grid"));
  if (item === null) return grid;
  const own = present(grid.querySelector(`[${NOTE_ATTRIBUTE}="${item.id}"]`));
  if (turn === 0) return present(own.querySelector(".note-edge"));
  const at = Array.from(grid.querySelectorAll(".note")).indexOf(own);
  return turn === 1 ? present(document.querySelectorAll(".velocity")[at]) : own;
}
