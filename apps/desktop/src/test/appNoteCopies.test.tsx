// ノートを写す・切り取る・貼る・複製する: 足されたものを選ぶ、続けて押す、答えを待つあいだ、CLI が割り込む。
import { fireEvent, screen } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import { answering } from "./appHarness";
import { down, hold, settled, up } from "./chainHarness";
import { note } from "./fixtures";
import { changed, commandsSent, open, theNote } from "./noteHarness";
import { present } from "./present";

vi.mock(import("../api"));

const A = note({ id: 100, pitch: 45, start: 0, length: 0.5 });
const B = note({ id: 101, pitch: 47, start: 0.5, length: 0.25 });
const AT = { track: { id: 10 }, scene: { clip: 50 } };
const ids = (...named: number[]) => named.map((id) => ({ id }));
const roll = () => present(document.querySelector(".roll"));
const press = (name: string, target: Element = roll()) => fireEvent.keyDown(target, { key: name, metaKey: true });
const arrow = () => fireEvent.keyDown(document.activeElement ?? document.body, { key: "ArrowRight" });
const chosen = () =>
  screen.getAllByRole("button", { name: /拍目のノート。/u }).map((own) => own.getAttribute("aria-pressed") === "true");
const tap = (target: Element, more: object = {}) => {
  down(target, 100, 100, more);
  up(target, 100, 100);
};
const copy = (beats: number, ...named: number[]) => ({
  type: "notes_copy",
  ...AT,
  notes: ids(...named),
  beats,
  pitch: 0,
});
const values = (...notes: { pitch: number; start: number; length: number; velocity: number }[]) =>
  notes.map(({ pitch, start, length, velocity }) => ({ pitch, start, length, velocity }));

const after = (by: number) => values({ ...A, start: A.start + by }, { ...B, start: B.start + by });

async function choosing() {
  await open([A, B]);
  tap(theNote(0));
  tap(theNote(1), { shiftKey: true });
}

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
