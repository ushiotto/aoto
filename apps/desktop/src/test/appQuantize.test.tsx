// ノートを格子にそろえる欄と ⌘U。値はこの窓が覚えていて、クリップを替えても残る。
import { act, fireEvent, screen } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import { external } from "./appHarness";
import { hold, settled } from "./chainHarness";
import { clip, note, project, track } from "./fixtures";
import { AT, chosen, ids, press, roll, tap } from "./noteCopyHarness";
import { commandsSent, open, theNote } from "./noteHarness";

vi.mock(import("../api"));

const A = note({ id: 100, pitch: 45, start: 0.1 });
const B = note({ id: 101, pitch: 47, start: 1.1 });
const button = (name: string) => screen.getByRole("button", { name });
const click = (name: string) => fireEvent.click(button(name));
const grid = () => screen.getByRole("combobox", { name: /そろえる格子/u });
const sent = (named: number[], values: object) => ({
  type: "notes_quantize",
  ...AT,
  notes: ids(...named),
  grid: "1/16",
  amount: 1,
  ends: false,
  ...values,
});

test("the panel quantises the chosen notes with its values, ⌘U repeats them, and nothing is sent by choosing values", async () => {
  await open([A, B]);
  click("ノートをそろえる");
  expect(button("そろえる").hasAttribute("disabled")).toBe(true);
  tap(theNote(0));
  tap(theNote(1), { shiftKey: true });
  fireEvent.change(grid(), { target: { value: "1/8t" } });
  click("そろえる量を下げる");
  click("終わりも");
  await settled();
  expect(commandsSent()).toEqual([]);
  click("そろえる");
  await settled();
  const values = { grid: "1/8t", amount: 0.9, ends: true };
  expect(commandsSent()).toEqual([sent([100, 101], values)]);
  click("ノートをそろえる");
  expect(screen.queryByRole("combobox", { name: /そろえる格子/u })).toBeNull();
  press("u");
  await settled();
  expect(commandsSent()).toEqual([sent([100, 101], values), sent([100, 101], values)]);
});

test("⌘U works without the panel, on a focused note that is not chosen, and Escape closes the panel before the choice", async () => {
  await open([A, B]);
  tap(theNote(0));
  press("u", theNote(1));
  await settled();
  expect(commandsSent()).toEqual([sent([101], {})]);
  click("ノートをそろえる");
  grid().focus();
  fireEvent.keyDown(grid(), { key: "Escape" });
  expect(document.activeElement).toBe(button("ノートをそろえる"));
  expect(theNote(0).getAttribute("aria-pressed")).toBe("true");
});

test("notes already on the grid, or an amount of 0, send nothing and say nothing went wrong", async () => {
  await open([note({ ...A, start: 0.25 }), B]);
  tap(theNote(0));
  press("u");
  click("ノートをそろえる");
  for (let times = 0; times < 10; times += 1) click("そろえる量を下げる");
  tap(theNote(1));
  click("そろえる");
  await settled();
  expect(commandsSent()).toEqual([]);
  expect(screen.queryByRole("alert")).toBeNull();
});

test("the values stay when another clip is opened", async () => {
  await open([A, B]);
  click("ノートをそろえる");
  fireEvent.change(grid(), { target: { value: "1/4" } });
  const there = clip({ id: 51, name: "Clip 2", notes: [note({ id: 200, pitch: 45, start: 0.1 })] });
  act(() => {
    external(
      { project: project({ tracks: [track({ clips: [clip({ notes: [A, B] }), there] })] }), revision: 9 },
      { op: "show" },
    );
  });
  fireEvent.click(screen.getByRole("button", { name: /Clip 2$/u }));
  await settled();
  tap(theNote(0));
  press("u", roll());
  await settled();
  expect(commandsSent().at(-1)).toMatchObject({ scene: { clip: 51 }, grid: "1/4" });
});

test("the button pressed before the answer to ⌘D quantises the copies, not the old notes", async () => {
  await open([A, B]);
  click("ノートをそろえる");
  tap(theNote(0));
  const release = hold();
  press("d");
  click("そろえる");
  await release();
  expect(commandsSent()).toHaveLength(2);
  expect(commandsSent()[1]).toMatchObject({ type: "notes_quantize" });
  expect(commandsSent()[1]).not.toMatchObject({ notes: ids(100) });
});

test("while a paste is awaited, the button takes the pasted notes, and ⌘U on a note that is not chosen takes that one", async () => {
  await open([A, B]);
  click("ノートをそろえる");
  tap(theNote(0));
  press("c");
  const release = hold();
  press("v");
  click("そろえる");
  press("u", theNote(1));
  await release();
  expect(commandsSent().map(({ type }) => type)).toEqual(["notes_add", "notes_quantize", "notes_quantize"]);
  expect(chosen()).toEqual([false, false, true]);
  const pasted = commandsSent()[1];
  expect(pasted).not.toMatchObject({ notes: ids(100) });
  expect(pasted).not.toMatchObject({ notes: ids(101) });
  expect(commandsSent()[2]).toEqual(sent([101], {}));
});
