import { expect, test } from "vitest";
import { NOTE_KEYS } from "./keymapNotes";

/** その場所だけのキー。 */
const only = (area: string) => NOTE_KEYS.filter(({ areas }) => areas.join(",") === area).map(({ id }) => id);

test("the keys of the notes work in the piano roll and its strengths only, and only moving and the strength repeat", () => {
  expect(new Set(NOTE_KEYS.flatMap(({ areas }) => areas))).toEqual(new Set(["roll", "velocity"]));
  // 矢印は、ノートの上なら動かし、強さの棒の上なら強さを変える。
  expect(only("roll")).toEqual(["note_nudge", "note_octave"]);
  expect(only("velocity")).toEqual(["note_louder", "note_louder_ten"]);
  expect(NOTE_KEYS.filter(({ repeat }) => !repeat).map(({ id }) => id)).toEqual([
    "note_delete",
    "note_cut",
    "note_copy",
    "note_paste",
    "note_duplicate",
    "note_quantize",
    "note_double",
    "note_halve",
    "note_reverse",
    "note_invert",
    "note_all",
  ]);
});
