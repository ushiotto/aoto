// 文字を打つ欄・選択欄の中で効く操作は、ここに並べたものだけ (src/logic/keymap.ts の `typing`)。
import { expect, test } from "vitest";
import { view } from "../test/fixtures";
import { resolve } from "../test/defaultKeys";
import { OPERATIONS } from "./keymap";
import type { Chord, Area, Field } from "./keyPress";

const STATE = { view: view(), selected: { track: 10, scene: 1 }, lifted: null };

/** その欄にフォーカスを置いて `chord` を押すと、当たる操作。 */
function idOf(chord: Chord, area: Area, field: Field): string | undefined {
  const { key, meta = false, shift = false, alt = false } = chord;
  const press = {
    key,
    metaKey: meta,
    shiftKey: shift,
    altKey: alt,
    ctrlKey: false,
    isComposing: false,
    repeat: false,
  };
  return resolve(press, { area, field, note: 100, local: ["commit"] }, STATE)?.id;
}
/** 表の行のうち、効く場所のどこかで、その欄の中から届くもの。 */
const reachable = (field: Field) =>
  OPERATIONS.filter(({ id, chords, areas }) =>
    areas.some((area) => chords.some((chord) => idOf(chord, area, field) === id)),
  ).map(({ id }) => id);

const ALWAYS = ["new", "open", "save", "save_as", "close", "preferences", "shortcuts", "export_open", "cancel"];

test.each([
  ["text", [...ALWAYS, "confirm", "focus_next", "focus_previous"]],
  ["select", [...ALWAYS, "focus_next", "focus_previous"]],
] as const)("while a %s field has the focus, only the listed operations work", (field, listed) => {
  expect(reachable(field)).toEqual(listed);
});

test("outside a field, every operation with a key works", () => {
  expect(reachable(null)).toEqual(OPERATIONS.filter(({ chords }) => chords.length > 0).map(({ id }) => id));
});
