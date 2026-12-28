// ノートのドラッグの、離したあと: 答えが来るまで、離した姿のまま描き、描いたとおりに押せる。通らなかったら、もとに戻る。
import { act, screen } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import { contentOf, notesOf } from "../logic/clips";
import type { Note, Request, View } from "../types";
import { answering, external, renderApp, serve } from "./appHarness";
import { chainApp, down, hold, move, settled, up } from "./chainHarness";
import { commandsSent as allSent } from "./clipHarness";
import { clip, note, project, track, view } from "./fixtures";
import { noteChanged } from "./noteWorld";

vi.mock(import("../api"));

const OWN = note({ id: 100, pitch: 50 });
const OTHER = note({ id: 101, pitch: 45, start: 3 });
const song = (notes: readonly Note[] = [OWN, OTHER]) =>
  project({ tracks: [track({ clips: [clip({ notes: [...notes] }), null] })] });
/** ほかの誰かが、ノートを `notes` にした。 */
const changed = (notes: readonly Note[], revision: number) => {
  act(() => {
    external({ project: song(notes), revision }, { op: "show" });
  });
};

const theNote = (at = 0) => screen.getAllByRole("button", { name: /拍目のノート。/u })[at] ?? document.body;
const theBar = () => screen.getAllByRole("slider")[0] ?? document.body;
const theEdge = () => theNote().querySelector(".note-edge") ?? document.body;
/** 描かれているノートの、場所・長さ・強さ。 */
const picture = () => [
  ...screen.getAllByRole("button", { name: /拍目のノート。/u }).map((one) => one.getAttribute("style")),
  ...screen.getAllByRole("slider").map((one) => one.getAttribute("aria-valuenow")),
];

/** 送ったもの。クリップを開くときの起動は、数えない。 */
const commandsSent = () => allSent().filter(({ type }) => type !== "clip_launch");

/** ノートの依頼を、中身に当てるアプリ役。 */
const app = (request: Request, current: View) => {
  const answer = chainApp(request, current);
  const content = contentOf(current.project, 50);
  const next = request.op === "dispatch" && content !== null ? noteChanged(notesOf(content), request.command) : null;
  return "kind" in answer || next === null ? answer : { ...answer, project: song(next.line) };
};

/** 4 拍が 320 px。 */
async function open() {
  serve(view({ project: song() }));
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
const pull = (grip: () => Element, by: number, y = 100) => {
  down(grip(), 100, y);
  move(grip(), 100 + by, y);
  const held = picture();
  up(grip(), 100 + by, y);
  return held;
};

test.each([
  ["moved", theNote, 40, 100],
  ["resized", theEdge, 40, 100],
  ["given a velocity", theBar, 0, 5],
])("a note that was %s stays as it was let go until the answer", async (_, grip, by, y) => {
  await open();
  const first = picture();
  const release = hold();
  const held = pull(grip, by, y);
  expect(held).not.toEqual(first);
  expect(picture()).toEqual(held);
  await release();
  expect(commandsSent()).toHaveLength(1);
});

test("what is drawn is what a press meets: a second drag goes on from where the first was let go", async () => {
  await open();
  const release = hold();
  pull(theNote, 40);
  const held = pull(theNote, 40);
  expect(picture()).toEqual(held);
  await release();
  expect(commandsSent()).toMatchObject([{ start: 1.5 }, { start: 2 }]);
});

test("a refused move goes back, and takes the next one of the same note with it, not that of another", async () => {
  await open();
  const [first] = picture();
  answering({ kind: "rejected", message: "no" });
  const refuse = hold();
  pull(theNote, 40);
  pull(theNote, 40);
  pull(() => theNote(1), -40);
  await refuse();
  expect(commandsSent()).toMatchObject([
    { note: { id: 100 }, start: 1.5 },
    { note: { id: 101 }, start: 2.5 },
  ]);
  expect(picture()[0]).toBe(first);
});

test("a change of another note by others leaves what was let go, one of the same note takes it off", async () => {
  await open();
  hold();
  const [held] = pull(theNote, 40);
  changed([OWN, { ...OTHER, pitch: 47 }], 1);
  expect(picture()[0]).toBe(held);
  changed([{ ...OWN, start: 0 }, OTHER], 2);
  expect(picture()[0]).toContain("left: 0%");
  // 前の姿に戻っても、続きにしない。
  changed([OWN, OTHER], 3);
  expect(picture()[0]).toContain("left: 25%");
});

test("a note drag ends when the grid is no longer as large as when the note was taken", async () => {
  await open();
  down(theNote(), 100, 100);
  move(theNote(), 140, 100);
  vi.spyOn(Element.prototype, "getBoundingClientRect").mockReturnValue(new DOMRect(0, 0, 640, 192));
  up(theNote(), 140, 100);
  await settled();
  expect(commandsSent()).toEqual([]);
});
