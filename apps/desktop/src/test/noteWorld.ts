// ノートの取り違えの性質テスト (src/test/lineWalk.test.tsx) の、アプリ役。名札は、ノートの ID。
import { NOTES } from "../logic/rollDrag";
import type { Command, Note, Request } from "../types";
import { clip, note, project, track } from "./fixtures";
import { lineWorld, type Line } from "./lineWorld";

/** ノート `id` を変える・消す `command` を当てたあと。ノートの依頼でなければ null。 */
export function noteChanged<Own extends Note>(line: readonly Own[], command: Command) {
  if (!("note" in command) || typeof command.note !== "object") return null;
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
    same: NOTES.same,
    place: ({ id }) => id,
    mark: { of: ({ id }) => id, put: (own, id) => ({ ...own, id }) },
    altered: (own, roll) => ({ ...own, start: roll(16) / 4, velocity: 1 + roll(127) }),
    // 1 つは残す: 空では、掴むものが無い。
    isWhole: (line) => line.length > 0,
    applied,
  });
