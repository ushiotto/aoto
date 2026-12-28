// ノートのドラッグの、離したあと: 答えが来るまで、離した姿のまま描き、描いたとおりに押せる。通らなかったら、もとに戻る。
import { expect, test, vi } from "vitest";
import { answering } from "./appHarness";
import { down, hold, move, settled, up } from "./chainHarness";
import { changed, commandsSent, open, OTHER, OWN, picture, pull, theBar, theEdge, theNote } from "./noteHarness";

vi.mock(import("../api"));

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
