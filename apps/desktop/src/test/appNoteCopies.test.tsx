// ノートを複製する: 足されたものを選ぶ、続けて押す、答えを待つあいだ、CLI が割り込む。
import { fireEvent, screen } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import { answering, requests } from "./appHarness";
import { down, hold, settled, up } from "./chainHarness";
import { note } from "./fixtures";
import { A, AT, B, choosing, chosen, ids, press, roll, tap } from "./noteCopyHarness";
import { changed, commandsSent, theNote } from "./noteHarness";

vi.mock(import("../api"));

const arrow = () => fireEvent.keyDown(document.activeElement ?? document.body, { key: "ArrowRight" });
const copy = (beats: number, ...named: number[]) => ({
  type: "notes_copy",
  ...AT,
  notes: ids(...named),
  beats,
  pitch: 0,
});

test("a second ⌘D waits for the first and copies the copies; the last copies are chosen", async () => {
  await choosing();
  const release = hold();
  press("d");
  press("d");
  await settled();
  expect(commandsSent()).toEqual([copy(1, 100, 101)]);
  expect(chosen()).toEqual([true, true]);
  await release();
  expect(commandsSent()).toEqual([copy(1, 100, 101), copy(1, 102, 103)]);
  expect(chosen()).toEqual([false, false, false, false, true, true]);
});

test("an arrow pressed before the answer to ⌘D moves the copies, not the notes copied from", async () => {
  await choosing();
  theNote(0).focus();
  const release = hold();
  press("d", theNote(0));
  arrow();
  await settled();
  await release();
  expect(commandsSent()).toEqual([
    copy(1, 100, 101),
    { type: "notes_move", ...AT, notes: ids(102, 103), beats: 0.25, pitch: 0 },
  ]);
});

test("notes the CLI adds right after ⌘D, seen before its answer, are not chosen", async () => {
  await choosing();
  const release = hold();
  press("d");
  await settled();
  const copies = [
    { ...A, id: 102, start: 1 },
    { ...B, id: 103, start: 1.5 },
  ];
  changed([A, B, ...copies, note({ id: 104, pitch: 60, start: 2 })], 9);
  expect(chosen()).toEqual([true, true, false, false, false]);
  await release();
  expect(chosen()).toEqual([false, false, true, true, false]);
});

test("a refused ⌘D leaves the choice as it was", async () => {
  await choosing();
  answering({ kind: "rejected", message: "no room" });
  press("d");
  await settled();
  expect(commandsSent()).toHaveLength(1);
  expect(chosen()).toEqual([true, true]);
});

test("when others were first, neither of two ⌘D is carried out and the choice stays", async () => {
  await choosing();
  const release = hold();
  answering({ kind: "stale", message: "revision is 9" });
  press("d");
  press("d");
  await release();
  expect(commandsSent()).toHaveLength(1);
  expect(chosen()).toEqual([true, true]);
});

test("a choice made while ⌘D waits is not replaced by the copies", async () => {
  await choosing();
  const release = hold();
  press("d");
  await settled();
  tap(theNote(1));
  await release();
  expect(chosen()).toEqual([false, true, false, false]);
});

test("each copy is an undo step of its own", async () => {
  await choosing();
  press("d");
  press("d");
  press("c");
  press("v");
  press("v");
  await settled();
  expect(commandsSent()).toHaveLength(4);
  expect(requests().filter((request) => "gesture" in request)).toEqual([]);
});

test("the answer to ⌘D takes no focus from where the user went meanwhile", async () => {
  await choosing();
  const release = hold();
  press("d");
  expect(document.activeElement).toBe(roll());
  const elsewhere = screen.getByRole("button", { name: "Undo" });
  elsewhere.focus();
  await release();
  expect(document.activeElement).toBe(elsewhere);
  expect(chosen()).toEqual([false, false, true, true]);
});

test("grabbing the old notes before the answer keeps them chosen", async () => {
  await choosing();
  const release = hold();
  press("d");
  await settled();
  down(theNote(0), 100, 100);
  await release();
  expect(chosen()).toEqual([true, true, false, false]);
  up(theNote(0), 100, 100);
});
