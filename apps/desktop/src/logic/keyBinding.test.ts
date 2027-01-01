import { expect, test } from "vitest";
import type { KeyReport, KeyRow } from "../types";
import type { Press } from "./chord";
import { bound } from "./keyBinding";
import { shortcutOf, tooltipOf } from "./keyHelp";
import { OPERATIONS } from "./keymap";
import { resolveIn, type Focus } from "./keyPress";
import { keyRegister } from "./keyRegister";

const GRID: Focus = { area: "grid", field: null, note: null, local: [] };
const STATE = { view: null, selected: { track: 1, scene: 1 }, lifted: null };

/** アプリの答え。`own` は、替えたものだけ。 */
function report(own: Readonly<Record<string, string[]>>): KeyReport {
  const operations = keyRegister(OPERATIONS).map(({ id, label, keys, areas }): KeyRow => ({
    operation: id,
    label,
    keys: own[id] ?? keys,
    default: keys,
    areas: [...areas],
  }));
  return { path: "keys.json", operations };
}

const press = (key: string, held: Partial<Press> = {}): Press => ({
  key,
  metaKey: false,
  ctrlKey: false,
  altKey: false,
  shiftKey: false,
  isComposing: false,
  repeat: false,
  ...held,
});
const hit = (own: Readonly<Record<string, string[]>>, pressed: Press) =>
  resolveIn(bound(OPERATIONS, report(own)), pressed, GRID, STATE)?.id ?? null;

test("without a change, or before the keys were read, the table itself is used", () => {
  expect(bound(OPERATIONS, report({}))).toBe(OPERATIONS);
  expect(bound(OPERATIONS, null)).toBe(OPERATIONS);
});

test("the new key works and the old one does not", () => {
  const own = { save: ["cmd+b"] };
  expect(hit(own, press("b", { metaKey: true }))).toBe("save");
  expect(hit(own, press("s", { metaKey: true }))).toBeNull();
  expect(hit(own, press("S", { metaKey: true, shiftKey: true }))).toBe("save_as");
  expect(hit({ save: [] }, press("s", { metaKey: true }))).toBeNull();
});

test("a letter tells shift apart, and a sign does not", () => {
  expect(hit({ save: ["cmd+shift+b"] }, press("b", { metaKey: true }))).toBeNull();
  expect(hit({ save: ["cmd+shift+b"] }, press("B", { metaKey: true, shiftKey: true }))).toBe("save");
  for (const shiftKey of [false, true])
    expect(hit({ save: ["cmd+*"] }, press("*", { metaKey: true, shiftKey }))).toBe("save");
});

test("a sign is shown once, and an operation without keys says so", () => {
  const own = bound(OPERATIONS, report({ save: ["cmd+*"], undo: [] }));
  expect(tooltipOf("save", own)).toBe("保存 (⌘*)");
  expect(tooltipOf("undo", own)).toBe("取り消す");
  expect(shortcutOf("undo", own)).toBe("(キーなし)");
});

test("every form that the app writes can be pressed", () => {
  expect(hit({ save: ["alt+f2"] }, press("F2", { altKey: true }))).toBe("save");
  expect(
    hit({ save: ["cmd+alt+shift+pageup"] }, press("PageUp", { altKey: true, metaKey: true, shiftKey: true })),
  ).toBe("save");
  expect(hit({ save: ["cmd++"] }, press("+", { metaKey: true }))).toBe("save");
  expect(hit({ save: ["cmd+-"] }, press("-", { metaKey: true }))).toBe("save");
});

test("a key is not taken while a word is being composed", () => {
  expect(hit({ save: ["b"] }, press("b", { isComposing: true }))).toBeNull();
});
