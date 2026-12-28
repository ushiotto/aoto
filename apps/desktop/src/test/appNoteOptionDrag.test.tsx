// Option を押したドラッグ: もとのノートは動かず、離したところに写しができる。4 拍が 320 px。
import { fireEvent } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import { answering } from "./appHarness";
import { down, hold, move, settled, up } from "./chainHarness";
import { note } from "./fixtures";
import { A, AT, B, choosing, chosen, ids, roll } from "./noteCopyHarness";
import { changed, commandsSent, open, picture, theEdge, theNote } from "./noteHarness";

vi.mock(import("../api"));

const COPY = { altKey: true };
const ghosts = () => Array.from(document.querySelectorAll(".note.copying"), (one) => one.getAttribute("style"));
const moving = () => document.querySelectorAll(".note.dragging, .velocity.dragging").length;
/** 掴んで、80 px (1 拍) 右の、2 行 (2 半音) 上まで動かす。 */
const pullCopy = (more: object = COPY) => {
  down(theNote(), 100, 100);
  move(theNote(), 180, 84, more);
};
const copy = { type: "notes_copy", ...AT, notes: ids(100, 101), beats: 1, pitch: 2 };

test("dragging with Option copies all the chosen notes in one command, and the copies become chosen", async () => {
  await choosing();
  const home = picture();
  pullCopy();
  expect(picture()).toEqual(home);
  expect(moving()).toBe(0);
  expect(ghosts()).toHaveLength(2);
  const drawn = ghosts();
  const release = hold();
  up(theNote(), 180, 84, COPY);
  await settled();
  // 答えを待つあいだも、離したところに描く。まだノートではない。
  expect(ghosts()).toEqual(drawn);
  expect(chosen()).toEqual([true, true]);
  await release();
  expect(commandsSent()).toEqual([copy]);
  expect(ghosts()).toEqual([]);
  expect(chosen()).toEqual([false, false, true, true]);
});

test("Option pressed or let go during the drag switches between copying and moving, even with the pointer still", async () => {
  await choosing();
  pullCopy({});
  expect([ghosts().length, moving()]).toEqual([0, 4]);
  fireEvent.keyDown(roll(), { key: "Alt", altKey: true });
  expect([ghosts().length, moving()]).toEqual([2, 0]);
  fireEvent.keyUp(roll(), { key: "Alt" });
  expect([ghosts().length, moving()]).toEqual([0, 4]);
  up(theNote(), 180, 84);
  await settled();
  expect(commandsSent()).toEqual([{ ...copy, type: "notes_move" }]);
});

test("a copy that was not moved, or was given up, sends nothing", async () => {
  await choosing();
  down(theNote(), 100, 100, COPY);
  up(theNote(), 100, 100, COPY);
  down(theNote(), 100, 100, COPY);
  move(theNote(), 101, 100, COPY);
  expect(ghosts()).toEqual([]);
  move(theNote(), 180, 84, COPY);
  move(theNote(), 101, 100, COPY);
  up(theNote(), 101, 100, COPY);
  pullCopy();
  fireEvent.keyDown(roll(), { key: "Escape" });
  up(theNote(), 180, 84, COPY);
  await settled();
  expect(ghosts()).toEqual([]);
  expect(commandsSent()).toEqual([]);
});

test("Option does not change what the right end does, and one note alone is copied too", async () => {
  await open([A, B]);
  down(theEdge(), 100, 100);
  move(theEdge(), 120, 100, COPY);
  expect(ghosts()).toEqual([]);
  up(theEdge(), 120, 100, COPY);
  await settled();
  pullCopy();
  up(theNote(), 180, 84, COPY);
  await settled();
  expect(commandsSent().map(({ type }) => type)).toEqual(["note_set_length", "notes_copy"]);
  expect(commandsSent()[1]).toMatchObject({ notes: ids(100) });
});

test("a refused copy disappears and the old notes stay chosen", async () => {
  await choosing();
  answering({ kind: "rejected", message: "no" });
  pullCopy();
  up(theNote(), 180, 84, COPY);
  await settled();
  expect(ghosts()).toEqual([]);
  expect(chosen()).toEqual([true, true]);
});

test("a second copy dragged before the answer to the first is drawn beside it; a changed note ends the drag", async () => {
  await choosing();
  const release = hold();
  pullCopy();
  up(theNote(), 180, 84, COPY);
  pullCopy();
  expect(ghosts()).toHaveLength(4);
  up(theNote(), 180, 84, COPY);
  expect(ghosts()).toHaveLength(4);
  await release();
  expect(ghosts()).toEqual([]);
  expect(commandsSent()).toEqual([copy, copy]);
  pullCopy();
  changed([note({ ...A, start: 2 }), B], 30);
  expect(ghosts()).toEqual([]);
  up(theNote(), 180, 84, COPY);
  await settled();
  expect(commandsSent()).toHaveLength(2);
});

test("the answer to the first copy takes away only its own picture", async () => {
  await choosing();
  const first = hold();
  pullCopy();
  up(theNote(), 180, 84, COPY);
  await settled();
  const second = hold();
  pullCopy();
  up(theNote(), 180, 84, COPY);
  await first();
  expect(ghosts()).toHaveLength(2);
  await second();
  expect(ghosts()).toEqual([]);
});
