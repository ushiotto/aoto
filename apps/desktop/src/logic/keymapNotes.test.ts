import { expect, test } from "vitest";
import { NOTE_KEYS } from "./keymapNotes";

test("the keys of the notes work in the piano roll only, and only moving repeats", () => {
  expect(new Set(NOTE_KEYS.flatMap(({ areas }) => areas))).toEqual(new Set(["roll"]));
  expect(NOTE_KEYS.filter(({ repeat }) => !repeat).map(({ id }) => id)).toEqual([
    "note_delete",
    "note_cut",
    "note_copy",
    "note_paste",
    "note_duplicate",
    "note_quantize",
    "note_all",
  ]);
});
