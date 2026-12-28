// ノートを写す・切り取る・貼る: 続けて貼る、別のクリップ、断られたあと、答えを待つあいだ。
import { act, fireEvent, screen } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import { answering, external } from "./appHarness";
import { hold, settled } from "./chainHarness";
import { clip, project, track } from "./fixtures";
import { A, AT, after, B, choosing, chosen, ids, press, roll, tap, values } from "./noteCopyHarness";
import { changed, commandsSent, open, theNote } from "./noteHarness";
import { present } from "./present";
import type { Note } from "../types";

vi.mock(import("../api"));

test("⌘C and ⌘V put the copies right after, again and again, and choose them; nothing is sent by ⌘C", async () => {
  await choosing();
  press("c");
  await settled();
  expect(commandsSent()).toEqual([]);
  press("v");
  press("v");
  await settled();
  expect(commandsSent()).toEqual([
    { type: "notes_add", ...AT, notes: after(1) },
    { type: "notes_add", ...AT, notes: after(2) },
  ]);
  expect(chosen()).toEqual([false, false, false, false, true, true]);
});

test("⌘X removes in one command, and ⌘V puts them back where they were, even before the answer", async () => {
  await choosing();
  const release = hold();
  press("x");
  press("v");
  await settled();
  await release();
  expect(commandsSent()).toEqual([
    { type: "notes_remove", ...AT, notes: ids(100, 101) },
    { type: "notes_add", ...AT, notes: values(A, B) },
  ]);
  expect(chosen()).toEqual([true, true]);
});

test("⌘C on a focused note that is not chosen copies that one", async () => {
  await open([A, B]);
  tap(theNote(0));
  press("c", theNote(1));
  press("v");
  await settled();
  expect(commandsSent()).toEqual([{ type: "notes_add", ...AT, notes: values({ ...B, start: 1.5 }) }]);
});

test("copies go to the same beats of another clip", async () => {
  await choosing();
  press("c");
  const there = clip({ id: 51, name: "Clip 2", notes: [] });
  const both = project({
    tracks: [track({ clips: [clip({ notes: [A, B] }), there] })],
  });
  act(() => {
    external({ project: both, revision: 9 }, { op: "show" });
  });
  fireEvent.click(screen.getByRole("button", { name: /Clip 2$/u }));
  await settled();
  press("v");
  await settled();
  expect(commandsSent().at(-1)).toEqual({
    type: "notes_add",
    track: { id: 10 },
    scene: { clip: 51 },
    notes: values(A, B),
  });
});

test("a refused ⌘X leaves the notes, and what is pasted then goes after them, not onto them", async () => {
  await choosing();
  answering({ kind: "rejected", message: "no" });
  press("x");
  await settled();
  press("v");
  await settled();
  expect(commandsSent().map(({ type }) => type)).toEqual(["notes_remove", "notes_add"]);
  expect(commandsSent()[1]).toMatchObject({ notes: after(1) });
});

test("a refused ⌘V does not count: the next one goes to the same place", async () => {
  await choosing();
  press("c");
  answering({ kind: "rejected", message: "no" });
  press("v");
  await settled();
  press("v");
  await settled();
  expect(commandsSent()).toMatchObject([{ notes: after(1) }, { notes: after(1) }]);
});

test("⌘X and ⌘V pressed while another request waits take the notes as they are when they are removed", async () => {
  await choosing();
  const release = hold();
  fireEvent.keyDown(roll(), { key: "ArrowRight" });
  press("x");
  press("v");
  await release();
  await settled();
  expect(commandsSent().map(({ type }) => type)).toEqual(["notes_move", "notes_remove", "notes_add"]);
  expect(commandsSent()[2]).toMatchObject({ notes: after(0.25) });
});

const undo = async (left: readonly Note[], revision: number) => {
  changed(left, revision);
  await settled();
};
/** 貼った依頼ごとの、始まり。 */
const pastedAt = () =>
  commandsSent().flatMap((one) => (one.type === "notes_add" ? [one.notes.map(({ start }) => start)] : []));

test("after an undone paste the next one lands at the same beats, and behind the paste that is left", async () => {
  await choosing();
  press("c");
  press("v");
  await settled();
  await undo([A, B], 20);
  press("v");
  await settled();
  press("v");
  await settled();
  const [first, second] = after(1);
  await undo([A, B, { ...present(first), id: 102 }, { ...present(second), id: 103 }], 40);
  press("v");
  await settled();
  expect(pastedAt()).toEqual([
    [1, 1.5],
    [1, 1.5],
    [2, 2.5],
    [2, 2.5],
  ]);
});

test("after an undone cut the paste goes behind the notes that are back", async () => {
  await choosing();
  press("x");
  await settled();
  await undo([A, B], 20);
  press("v");
  await settled();
  expect(pastedAt()).toEqual([[1, 1.5]]);
});
