// クリップの欄の性質テスト (src/test/keptWorld.ts) の、アプリ役と、欄での操作。
import type { Action, IntentCommand } from "../logic/action";
import { contentOf } from "../logic/clips";
import type { Outcome } from "../logic/refusal";
import { addNote, clearNotes } from "../logic/rollDrag";
import type { ClipId, Note, NoteId, Project, Request, View } from "../types";
import { clip, note, project, track, view } from "./fixtures";

export const refusal = (kind: "stale" | "rejected"): Outcome => ({ ok: false, refusal: { kind, message: kind } });

export const IDS: readonly ClipId[] = [50, 51];
type Songs = ReadonlyMap<ClipId, readonly Note[]>;
type Dispatched = Extract<Request, { op: "dispatch" }>["command"];

/** 押したときに、欄に出ていたもの。 */
export interface Press {
  clip: ClipId;
  notes: ReadonlySet<NoteId>;
  /** 見ていた表示の revision。 */
  revision: number;
  kept: boolean;
}

export const notesOf = (from: Project, id: ClipId): readonly Note[] => {
  const content = contentOf(from, id);
  return content && "notes" in content ? content.notes : [];
};
export const noteOf = (command: Dispatched): NoteId | null =>
  "note" in command && typeof command.note === "object" ? command.note.id : null;
const targetOf = (id: ClipId) => ({ track: 10, clip: id });

/** アプリ。前提の違う依頼を断る。 */
export function keptApp() {
  let next = 100;
  const fresh = (pitch: number) => note({ id: (next += 1), pitch });
  let songs: Songs = new Map(IDS.map((id) => [id, [fresh(id)]]));
  const history: Songs[] = [];
  const at = { revision: 0 };
  const change = (id: ClipId, to: (notes: readonly Note[]) => readonly Note[]) => {
    history.push(songs);
    songs = new Map(songs).set(id, to(songs.get(id) ?? []));
    at.revision += 1;
  };
  const undo = () => {
    const last = history.pop();
    if (last === undefined) return false;
    songs = last;
    at.revision += 1;
    return true;
  };
  return {
    change,
    undo,
    fresh,
    notes: (id: ClipId) => songs.get(id) ?? [],
    revision: () => at.revision,
    view: (): View =>
      view({
        revision: at.revision,
        sequence: String(at.revision),
        project: project(
          { tracks: [track({ clips: IDS.map((id) => clip({ id, notes: [...(songs.get(id) ?? [])] })) })] },
          null,
        ),
      }),
    /** 通ったか。 */
    perform(command: Dispatched, id: ClipId): boolean {
      const own = noteOf(command);
      if (command.type === "undo") return undo();
      if (own !== null && !(songs.get(id) ?? []).some((one) => one.id === own)) return false;
      if (command.type === "notes_clear") change(id, () => []);
      else if (command.type === "note_remove") change(id, (notes) => notes.filter((one) => one.id !== own));
      else if (command.type === "note_add") change(id, (notes) => [...notes, fresh(command.pitch)]);
      else if (command.type === "note_move")
        change(id, (notes) => notes.map((one) => (one.id === own ? { ...one, pitch: command.pitch } : one)));
      else return false;
      return true;
    },
  };
}

export type Make = (id: ClipId, notes: readonly Note[]) => Action | null;
/** 欄に出ているもの (クリップ `id` の `notes`) への操作。 */
export const ACTIONS: readonly Make[] = [
  // 矢印: 送る直前の中身から、1 つ上げる。
  (id, notes) => {
    const [first] = notes;
    if (first === undefined) return null;
    return (from): IntentCommand | null => {
      const own = notesOf(from, id).find((one) => one.id === first.id);
      if (own === undefined) return null;
      const at = { track: { id: 10 }, scene: { clip: id }, note: { id: own.id } };
      return { type: "note_move", ...at, pitch: own.pitch + 1, start: own.start };
    };
  },
  (id, notes) => {
    const last = notes.at(-1);
    return last ? { type: "note_remove", track: { id: 10 }, scene: { clip: id }, note: { id: last.id } } : null;
  },
  (id) => clearNotes(targetOf(id)),
  (id) => addNote(targetOf(id), { pitch: 60, start: 1 }),
  () => ({ type: "undo" }),
];
