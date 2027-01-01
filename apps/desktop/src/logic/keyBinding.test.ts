import { expect, test } from "vitest";
import type { KeyReport, KeyRow } from "../types";
import type { Chord, Press } from "./chord";
import { bound } from "./keyBinding";
import { shortcutOf, tooltipOf } from "./keyHelp";
import { OPERATIONS } from "./keymap";
import { resolveIn, type Focus, type Operation } from "./keyPress";
import { view } from "../test/fixtures";
import { LOCAL_OPS, type Area } from "./localOp";
import { fixedBy, keyRegister } from "./keyRegister";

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

// キーを替えても、することは同じ: 矢印の向きのように、押したキーから決まる操作は、替えられない行 (fixed) になっていなければならない。
const isChangeable = (row: Operation) => row.chords.length > 0 && fixedBy(row) === null;
const CHANGEABLE = OPERATIONS.filter((row) => isChangeable(row));
const placeOf = (area: Area): Focus => ({ ...GRID, area: area === "global" ? "grid" : area, local: LOCAL_OPS });
const pressOf = ({ key, meta, shift, alt }: Chord) =>
  press(key, { metaKey: meta === true, shiftKey: shift === true, altKey: alt === true });
const THERE = { ...STATE, view: view(), selected: { track: 10, scene: 1 } };

test("84 operations can change their key", () => {
  expect(CHANGEABLE).toHaveLength(84);
});

test.each(CHANGEABLE.map(({ id, areas, chords }) => ({ id, areas, chords })))(
  "$id does on a new key exactly what it does on its own, everywhere it works",
  ({ id, areas, chords }) => {
    const moved = bound(OPERATIONS, report({ [id]: ["f9"] }));
    for (const focus of areas.map((area) => placeOf(area))) {
      const now = resolveIn(moved, press("F9"), focus, THERE);
      expect(now?.id).toBe(id);
      for (const chord of chords)
        expect(JSON.stringify(now)).toBe(JSON.stringify(resolveIn(OPERATIONS, pressOf(chord), focus, THERE)));
    }
  },
);
