// 見つけた音のキーは、一覧と探す欄だけに届き、欄の外と、ほかの文字の欄では、もとの意味のまま。
import { expect, test } from "vitest";
import { view } from "../test/fixtures";
import { registryProblems } from "./keyGuard";
import { resolve } from "../test/defaultKeys";
import { BROWSER, BROWSER_KEYS } from "./keymapBrowser";
import type { Area, Field } from "./keyPress";
import type { LocalOp } from "./localOp";

const STATE = { view: view(), selected: { track: 10, scene: 1 }, lifted: null };
const PLAIN = { metaKey: false, shiftKey: false, altKey: false, ctrlKey: false, isComposing: false, repeat: false };
const LIST: readonly LocalOp[] = ["commit", "next", "previous", "next_page", "previous_page"];

interface At {
  area?: Area;
  field?: Field;
  local?: readonly LocalOp[];
}
const pressed = (key: string, { area = "browser", field = null, local = LIST }: At = {}, more: object = {}) =>
  resolve({ ...PLAIN, key, ...more }, { area, field, note: null, local }, STATE);

test("the arrows and the page keys move the choice, also while a key is held", () => {
  const moves = { ArrowDown: "next", ArrowUp: "previous", PageDown: "next_page", PageUp: "previous_page" };
  for (const [key, op] of Object.entries(moves)) {
    expect(pressed(key, {}, { repeat: true })?.effect).toEqual({ kind: "ui", op: { type: "local", op } });
  }
  expect(pressed("ArrowDown", { area: "grid" })?.id).toBe("slot_select_down");
});

test("enter places the sound once, and space stays play and stop", () => {
  expect(pressed("Enter")?.effect).toEqual({ kind: "ui", op: { type: "local", op: "commit" } });
  expect(pressed("Enter", {}, { repeat: true })?.effect).toBeNull();
  expect(pressed(" ")?.id).toBe("play_stop");
});

test("from the search field, down and enter go to the list, and every other key is typing", () => {
  const field = { field: "text", local: ["next", "commit"] } as const;
  expect(pressed("ArrowDown", field)?.id).toBe("sound_next");
  expect(pressed("Enter", field)?.effect).toEqual({ kind: "ui", op: { type: "local", op: "commit" } });
  for (const key of ["ArrowUp", "PageDown", " ", "a"]) expect(pressed(key, field)).toBeNull();
  expect(pressed("ArrowDown", field, { shiftKey: true })).toBeNull();
  expect(pressed("ArrowDown", field, { isComposing: true })).toBeNull();
  expect(pressed("ArrowDown", { field: "text", local: ["commit"] })).toBeNull();
});

test("the rows of the table are in order", () => {
  expect(registryProblems([...BROWSER_KEYS, ...BROWSER])).toEqual([]);
});

test("down stays with a select, and with shift it stays with the text", () => {
  expect(pressed("ArrowDown", { field: "text" })?.id).toBe("sound_next");
  expect(pressed("ArrowDown", { field: "select" })).toBeNull();
  expect(pressed("ArrowDown", { field: "text" }, { shiftKey: true })).toBeNull();
});
