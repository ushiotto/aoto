// いくつものノートを選んで、まとめて直す: 囲み、Shift、ドラッグ、矢印、Delete、答えを待つあいだの絵。
import { fireEvent, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { expect, test, vi } from "vitest";
import { answering, requests } from "./appHarness";
import { down, hold, move, settled, up } from "./chainHarness";
import { note } from "./fixtures";
import { changed, commandsSent, open, picture, pull, theBar, theEdge, theNote } from "./noteHarness";
import { present } from "./present";

vi.mock(import("../api"));

// 表示範囲は 43〜66: いちばん下が A。
const A = note({ id: 100, pitch: 45, start: 0 });
const B = note({ id: 101, pitch: 47, start: 1 });
const C = note({ id: 102, pitch: 50, start: 3 });
const AT = { track: { id: 10 }, scene: { clip: 50 } };
const BOTH = [{ id: 100 }, { id: 101 }];

const roll = () => present(document.querySelector(".roll"));
const grid = () => present(document.querySelector(".roll-grid"));
const chosen = () =>
  screen.getAllByRole("button", { name: /拍目のノート。/u }).map((own) => own.getAttribute("aria-pressed") === "true");
const key = (name: string, more: object = {}) => fireEvent.keyDown(roll(), { key: name, ...more });
const tap = (target: Element, more: object = {}) => {
  down(target, 100, 100, more);
  up(target, 100, 100);
};
/** 囲む。欄は 320 × 192 px。 */
const frame = (from: [number, number], to: [number, number], more: object = {}) => {
  down(grid(), ...from, more);
  move(grid(), ...to);
};
const count = () => present(document.querySelector(".roll-bar output")).textContent;
/** 送った依頼の合言葉。 */
const gestures = () => requests().flatMap((request) => ("gesture" in request ? [request.gesture] : []));
/** A と B を選んだところ。 */
async function choosing() {
  await open([A, B, C]);
  tap(theNote(0));
  tap(theNote(1), { shiftKey: true });
  expect(chosen()).toEqual([true, true, false]);
}

test("a frame from an empty place chooses what it touches, Shift adds, Escape keeps what was chosen", async () => {
  await open([A, B, C]);
  frame([310, 20], [230, 180]);
  expect(document.querySelector(".note-frame")).not.toBeNull();
  expect(chosen()).toEqual([false, false, true]);
  up(grid(), 230, 180);
  expect(document.querySelector(".note-frame")).toBeNull();
  frame([110, 140], [0, 190], { shiftKey: true });
  up(grid(), 0, 190);
  expect(chosen()).toEqual([true, true, true]);
  frame([310, 20], [230, 180]);
  expect(chosen()).toEqual([false, false, true]);
  key("Escape");
  expect(chosen()).toEqual([true, true, true]);
  // もう 1 度の Escape は、選択を外す。
  key("Escape");
  expect(chosen()).toEqual([false, false, false]);
  await settled();
  expect(commandsSent()).toEqual([]);
});

test("a click on an empty place chooses nothing, and the end of a frame is not the second click of a pair", async () => {
  await choosing();
  frame([310, 20], [230, 180]);
  up(grid(), 230, 180);
  fireEvent.doubleClick(grid(), { clientX: 230, clientY: 180 });
  await settled();
  expect(commandsSent()).toEqual([]);
  down(grid(), 200, 20);
  up(grid(), 200, 20);
  expect(chosen()).toEqual([false, false, false]);
});

test("dragging one of the chosen notes moves them all with one command, drawn where they were let go until the answer", async () => {
  await choosing();
  const release = hold();
  const held = pull(theNote, 40);
  expect(picture()).toEqual(held);
  // 答えの前に、1 つだけをもう 1 度動かしても、どちらも離したところのまま。
  tap(grid());
  const again = pull(theNote, 20);
  expect(picture()).toEqual(again);
  await release();
  expect(commandsSent()).toEqual([
    { type: "notes_move", ...AT, notes: BOTH, beats: 0.5, pitch: 0 },
    { type: "note_move", ...AT, note: { id: 100 }, pitch: 45, start: 0.75 },
  ]);
  expect(picture()).toEqual(again);
});

test("a refused move of several puts them all back", async () => {
  await choosing();
  const home = picture();
  answering({ kind: "rejected", message: "no" });
  pull(theNote, 40);
  await settled();
  expect(commandsSent()).toHaveLength(1);
  expect(picture()).toEqual(home);
});

test("a drag of several ends when others change one of them, and the end of a drag removes nothing", async () => {
  await choosing();
  down(theNote(), 100, 100);
  move(theNote(), 140, 100);
  expect(document.querySelectorAll(".note.dragging")).toHaveLength(2);
  expect(document.querySelectorAll(".velocity.dragging")).toHaveLength(2);
  changed([A, { ...B, velocity: 1 }, C], 1);
  expect(document.querySelector(".note.dragging")).toBeNull();
  up(theNote(), 140, 100);
  await settled();
  expect(commandsSent()).toEqual([]);
  pull(theNote, 40);
  fireEvent.doubleClick(theNote());
  await settled();
  expect(commandsSent()).toMatchObject([{ type: "notes_move" }]);
});

test.each([
  ["edge", theEdge, { type: "notes_stretch", beats: 0.5 }, "note_set_length"],
  ["velocity bar", theBar, { type: "notes_velocity", by: -96 }, "note_set_velocity"],
] as const)(
  "the %s of a chosen note changes them all with one command, and stays drawn until the answer",
  async (_, grip, sent, alone) => {
    await choosing();
    const home = picture();
    const release = hold();
    // 強さの棒は、押したところの高さになる: 欄の下のほうなので、小さく。
    const held = pull(grip, 40, 33);
    expect(held).not.toEqual(home);
    expect(picture()).toEqual(held);
    await release();
    expect(commandsSent()).toEqual([{ ...sent, ...AT, notes: BOTH }]);
    expect([picture(), chosen()]).toEqual([held, [true, true, false]]);
    // 選んでいないものを掴むと、それ 1 つ。
    tap(theNote(2));
    pull(grip, 20, 10);
    await settled();
    expect(commandsSent().slice(1)).toMatchObject([{ type: alone, note: { id: 100 } }]);
    expect(chosen()).toEqual([true, false, false]);
  },
);

test("the arrows move the chosen notes in one gesture until the choice changes, and Delete removes them at once", async () => {
  await choosing();
  for (const name of ["ArrowRight", "ArrowRight", "ArrowUp"]) key(name);
  tap(theNote(0));
  tap(theNote(1), { shiftKey: true });
  key("ArrowUp", { shiftKey: true });
  await settled();
  key("Delete");
  await settled();
  expect(commandsSent()).toEqual([
    { type: "notes_move", ...AT, notes: BOTH, beats: 0.25, pitch: 0 },
    { type: "notes_move", ...AT, notes: BOTH, beats: 0.25, pitch: 0 },
    { type: "notes_move", ...AT, notes: BOTH, beats: 0, pitch: 1 },
    { type: "notes_move", ...AT, notes: BOTH, beats: 0, pitch: 12 },
    { type: "notes_remove", ...AT, notes: BOTH },
  ]);
  const keys = gestures();
  const [first, second, third, other] = keys;
  expect(first).toMatch(/^0a1:notes:50:/u);
  expect([second, third]).toEqual([first, first]);
  expect(other).not.toBe(first);
  expect(chosen()).toEqual([false]);
  expect(count()).toBe("");
});

test("⌘A chooses the notes out of view too and says how many; Enter on a note chooses it, with Shift adds it", async () => {
  await open([A, B, C, note({ id: 103, pitch: 90, start: 0 })]);
  key("a", { metaKey: true });
  expect(chosen()).toEqual([true, true, true]);
  expect(count()).toBe("4 個を選択");
  fireEvent.click(theNote(1), { detail: 0 });
  expect(chosen()).toEqual([false, true, false]);
  fireEvent.click(theNote(2), { detail: 0, shiftKey: true });
  expect(chosen()).toEqual([false, true, true]);
});

test("a key on a focused note that is not chosen acts on that note alone", async () => {
  await choosing();
  theNote(2).focus();
  fireEvent.keyDown(theNote(2), { key: "ArrowUp" });
  await settled();
  expect(commandsSent()).toEqual([{ type: "note_move", ...AT, note: { id: 102 }, pitch: 51, start: 3 }]);
});

test("a double click on a note removes that note alone, whatever else is chosen, and leaves the others chosen", async () => {
  await choosing();
  fireEvent.doubleClick(theNote(0));
  await settled();
  expect(commandsSent()).toEqual([{ type: "note_remove", ...AT, note: { id: 100 } }]);
  expect([chosen(), count()]).toEqual([[true, false], "1 個を選択"]);
});

test("Space on a focused note plays and stops, once however long it is held, and neither clicks the note nor changes the choice", async () => {
  await choosing();
  const [own, clicked] = [theNote(2), vi.fn<() => void>()];
  own.addEventListener("click", clicked);
  own.focus();
  // false: ブラウザに、ボタンを押させない。
  expect(fireEvent.keyDown(own, { key: " " })).toBe(false);
  expect(fireEvent.keyDown(own, { key: " ", repeat: true })).toBe(false);
  expect(fireEvent.keyUp(own, { key: " " })).toBe(false);
  await userEvent.keyboard(" ");
  await settled();
  expect(commandsSent()).toEqual([{ type: "transport_toggle" }, { type: "transport_toggle" }]);
  expect([chosen(), clicked.mock.calls]).toEqual([[true, true, false], []]);
  await userEvent.keyboard("{Enter}");
  expect(chosen()).toEqual([false, false, true]);
  // 欄のほかのボタンの上では、Space はそのボタンを押す。
  screen.getByRole("button", { name: "表示を 1 オクターブ上げる" }).focus();
  await userEvent.keyboard(" ");
  await settled();
  expect(commandsSent()).toHaveLength(2);
});
