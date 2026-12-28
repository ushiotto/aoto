// ピアノロールの、アプリごと描くテストの土台: ノートの依頼を中身に当てるアプリ役と、掴んで離す手。4 拍が 320 px。
import { act, screen } from "@testing-library/react";
import { vi } from "vitest";
import { contentOf, notesOf } from "../logic/clips";
import type { Command, NewNote, Note, NotesRef, Request, View } from "../types";
import { answering, external, renderApp, serve } from "./appHarness";
import { chainApp, down, move, up } from "./chainHarness";
import { commandsSent as allSent } from "./clipHarness";
import { clip, note, project, track, view } from "./fixtures";
import { noteChanged } from "./noteWorld";

export const OWN = note({ id: 100, pitch: 50 });
export const OTHER = note({ id: 101, pitch: 45, start: 3 });
export const song = (notes: readonly Note[] = [OWN, OTHER]) =>
  project({ tracks: [track({ clips: [clip({ notes: [...notes] }), null] })] });
/** ほかの誰かが、ノートを `notes` にした。 */
export const changed = (notes: readonly Note[], revision: number) => {
  act(() => {
    external({ project: song(notes), revision }, { op: "show" });
  });
};

export const theNote = (at = 0) => screen.getAllByRole("button", { name: /拍目のノート。/u })[at] ?? document.body;
export const theBar = () => screen.getAllByRole("slider")[0] ?? document.body;
export const theEdge = () => theNote().querySelector(".note-edge") ?? document.body;
/** 描かれているノートの、場所・長さ・強さ。 */
export const picture = () => [
  ...screen.getAllByRole("button", { name: /拍目のノート。/u }).map((one) => one.getAttribute("style")),
  ...screen.getAllByRole("slider").map((one) => one.getAttribute("aria-valuenow")),
];

/** 送ったもの。クリップを開くときの起動は、数えない。 */
export const commandsSent = () => allSent().filter(({ type }) => type !== "clip_launch");

const isNamed = (refs: NotesRef, id: number) =>
  refs === "all" || refs.some((one) => typeof one === "object" && one.id === id);
/** ノートの依頼を当てたあと。ノートの依頼でなければ null。 */
function changedBy(notes: readonly Note[], command: Command): readonly Note[] | null {
  if (command.type === "notes_remove") return notes.filter(({ id }) => !isNamed(command.notes, id));
  const add = (more: readonly NewNote[]) => {
    const last = Math.max(0, ...notes.map(({ id }) => id));
    return [
      ...notes,
      ...more.map(({ pitch, start, length, velocity }, at) => ({ id: last + 1 + at, pitch, start, length, velocity })),
    ];
  };
  if (command.type === "notes_add") return add(command.notes);
  if (command.type === "notes_copy")
    return add(
      notes
        .filter(({ id }) => isNamed(command.notes, id))
        .map(({ pitch, start, length, velocity }) => ({
          pitch: pitch + command.pitch,
          start: start + command.beats,
          length,
          velocity,
        })),
    );
  const all = (change: (own: Note) => Note) => notes.map((own) => (isNamed(named, own.id) ? change(own) : own));
  const named = "notes" in command ? command.notes : [];
  if (command.type === "notes_stretch") return all((own) => ({ ...own, length: own.length + command.beats }));
  if (command.type === "notes_velocity") return all((own) => ({ ...own, velocity: own.velocity + command.by }));
  if (command.type !== "notes_move") return noteChanged(notes, command)?.line ?? null;
  return all((own) => ({ ...own, start: own.start + command.beats, pitch: own.pitch + command.pitch }));
}
/** ノートの依頼を、中身に当てるアプリ役。 */
const app = (request: Request, current: View) => {
  const answer = chainApp(request, current);
  const content = contentOf(current.project, 50);
  const next = request.op === "dispatch" && content !== null ? changedBy(notesOf(content), request.command) : null;
  return "kind" in answer || next === null ? answer : { ...answer, project: song(next) };
};

/** 4 拍が 320 px。 */
export async function open(notes: readonly Note[] = [OWN, OTHER]) {
  serve(view({ project: song(notes) }));
  answering(app);
  const user = await renderApp();
  await user.click(screen.getByRole("button", { name: "Bass シーン1 Clip 1" }));
  await screen.findAllByRole("button", { name: /拍目のノート。/u });
  // ノートの場所は、動かすと変わる。測るのは、欄で。
  vi.spyOn(Element.prototype, "getBoundingClientRect").mockImplementation(function box(this: Element) {
    const left = Number(this.getAttribute("style")?.match(/left: ([\d.]+)%/u)?.[1] ?? "0");
    return this.matches(".roll-grid, .roll-velocity") ? new DOMRect(0, 0, 320, 192) : new DOMRect(left * 3.2, 0, 20, 8);
  });
}
/** 掴んで、横に `by` 動かして離す。返すのは、離す直前の絵。 */
export const pull = (grip: () => Element, by: number, y = 100) => {
  down(grip(), 100, y);
  move(grip(), 100 + by, y);
  const held = picture();
  up(grip(), 100 + by, y);
  return held;
};
