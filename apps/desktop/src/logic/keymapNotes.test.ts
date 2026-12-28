import { expect, test } from "vitest";
import { NOTE_KEYS } from "./keymapNotes";

test("the keys of the notes work in the piano roll only, and removing does not repeat", () => {
  expect(new Set(NOTE_KEYS.flatMap(({ areas }) => areas))).toEqual(new Set(["roll"]));
  expect(NOTE_KEYS.filter(({ repeat }) => !repeat).map(({ id }) => id)).toEqual(["note_delete", "note_all"]);
});
